pub mod annotations;
mod appearance;
mod fonts;
pub mod metadata;
mod outline;
pub mod save;
mod scan;
mod search;
mod text;

#[cfg(test)]
mod tests;

use std::io::Read;
use std::panic::AssertUnwindSafe;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::thread;

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_interpret::font::FontQuery;
use hayro::hayro_interpret::util::TransformExt;
use hayro::hayro_syntax::LoadPdfError;
use hayro::hayro_syntax::Pdf;
use hayro::kurbo::Affine;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::vello_cpu::{PixmapMut, RasterizerSettings, RenderContext, Resources, TargetInit};
use hayro::{RenderCache, RenderSettings, render_into};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageGeometry {
    pub index: usize,
    pub width: f32,
    pub height: f32,
    pub media: annotations::PdfRect,
    pub crop: annotations::PdfRect,
    pub rotate: u16,
}

impl PageGeometry {
    pub fn space(&self) -> annotations::PageSpace {
        annotations::PageSpace::from_boxes(self.media, self.crop, self.rotate)
    }
}

#[derive(Clone, Debug)]
pub struct OutlineItem {
    pub title: String,
    pub page: usize,
    /// External URL target (`/A << /S /URI >>`), if any.
    pub url: Option<String>,
    pub bold: bool,
    pub italic: bool,
    pub children: Vec<OutlineItem>,
}

#[derive(Clone, Debug)]
pub struct TextSpan {
    pub page: usize,
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub font_size: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RenderedPage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

struct RenderScratch {
    context: RenderContext,
    resources: Resources,
}

impl RenderScratch {
    fn new() -> Self {
        Self {
            context: RenderContext::new(0, 0),
            resources: Resources::default(),
        }
    }

    fn reset_resources(&mut self) {
        self.resources = Resources::default();
    }
}

#[derive(Clone, Debug)]
pub struct SearchHit {
    pub page: usize,
    pub start_char: usize,
    pub end_char: usize,
    pub rects: Vec<(f32, f32, f32, f32)>,
}

#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    #[error("could not read PDF file: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid PDF file: {0}")]
    InvalidPdf(String),
    #[error("this PDF is password protected")]
    PasswordRequired,
    #[error("invalid password")]
    InvalidPassword,
    #[error("could not decrypt PDF: {0}")]
    Decryption(String),
}

type RenderInit = Result<Vec<PageGeometry>, LoadPdfError>;

struct PdfBytes(Vec<u8>);

impl AsRef<[u8]> for PdfBytes {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

struct RenderRequest {
    index: usize,
    scale: f32,
    family: Option<String>,
    font: Option<fonts::FontData>,
    cancellable: bool,
    reply: SyncSender<Result<Option<RenderedPage>, String>>,
}

pub struct PdfDocument {
    renderer: mpsc::Sender<RenderRequest>,
    source: Arc<PdfBytes>,
    focus: Arc<AtomicUsize>,
    extract_doc: Arc<OnceLock<Option<pdf_extract::Document>>>,
    text_started: Arc<AtomicBool>,
    pages: Vec<PageGeometry>,
    empty_page: PageGeometry,
    outlines: Arc<Mutex<Vec<OutlineItem>>>,
    outline_ready: Arc<AtomicBool>,
    text_cache: Vec<OnceLock<Vec<TextSpan>>>,
    encrypted: bool,
    annotations: Mutex<annotations::AnnotationStore>,
    metadata: Arc<Mutex<metadata::Metadata>>,
    metadata_started: Arc<AtomicBool>,
    metadata_loaded: Arc<AtomicBool>,
    metadata_dirty: Arc<AtomicBool>,
}

/// Requests further than this many pages from the view focus are dropped
/// instead of rendered. Must stay well above the UI prefetch radius — with a
/// tight radius every prefetched page was discarded and only re-rendered
/// once the user actually scrolled to it, which made paging feel seconds
/// slow.
const CANCEL_RADIUS: usize = 16;
const CACHE_RESET_INTERVAL: usize = 64;

const _: fn() = || {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<PdfDocument>();
    assert_send_sync::<Pdf>();
    assert_send_sync::<pdf_extract::Document>();
};

fn load_extract_doc(bytes: &[u8]) -> Option<pdf_extract::Document> {
    std::panic::catch_unwind(AssertUnwindSafe(|| pdf_extract::Document::load_mem(bytes)))
        .ok()
        .and_then(Result::ok)
}

/// Read the whole file while reporting 0-20% progress. `fs::read` is a single
/// blocking call, so a chunked loop is the only way to keep the open bar alive
/// during the read of a large document.
fn read_with_progress(path: &Path, progress: &AtomicU8) -> std::io::Result<Vec<u8>> {
    let mut file = std::fs::File::open(path)?;
    let total = file.metadata()?.len();
    let mut bytes = Vec::with_capacity(total as usize);
    let mut chunk = vec![0u8; 8 * 1024 * 1024];
    loop {
        let read = file.read(&mut chunk)?;
        if read == 0 {
            break;
        }
        bytes.extend_from_slice(&chunk[..read]);
        let percent = (bytes.len() as u64 * 20)
            .checked_div(total)
            .map_or(0, |percent| percent.min(20) as u8);
        progress.store(percent, Ordering::Relaxed);
    }
    Ok(bytes)
}

impl PdfDocument {
    pub fn open(path: impl AsRef<Path>, password: Option<&str>) -> Result<Self, OpenError> {
        Self::open_with_progress(path, password, &AtomicU8::new(0))
    }

    /// Like [`Self::open`], reporting coarse progress (0-100) while the file
    /// is read, scanned and parsed so the UI can show a determinate bar.
    pub fn open_with_progress(
        path: impl AsRef<Path>,
        password: Option<&str>,
        progress: &AtomicU8,
    ) -> Result<Self, OpenError> {
        progress.store(0, Ordering::Relaxed);
        let bytes = read_with_progress(path.as_ref(), progress)?;
        progress.store(20, Ordering::Relaxed);
        // A byte scan for an /Encrypt marker decides whether lopdf is needed at
        // all; unencrypted files skip the extra full parse of large documents.
        // A false negative (marker hidden in compressed streams) is recovered by
        // mapping hayro's decryption error back to the password prompt below.
        // The annotation scan runs concurrently: both are full-buffer searches
        // and were the bulk of opening time for hundred-megabyte files.
        let (encrypted_marker, unencrypted_owned) = {
            let [encrypted, owned] = scan::find_needles(
                &bytes,
                [&b"/Encrypt"[..], annotations::OWNED_MARKER],
                progress,
                20,
                30,
            );
            (encrypted, owned)
        };
        progress.store(50, Ordering::Relaxed);
        let (data, encrypted, has_owned) = if encrypted_marker {
            let password = password.ok_or(OpenError::PasswordRequired)?;
            // lopdf only parses and decrypts the document body when the password is
            // supplied at load time. A post-load `decrypt()` on a password-less load
            // operates on an object map holding just the encryption dictionary and
            // would save an empty PDF, so reload with `LoadOptions::with_password`.
            let mut document = lopdf::Document::load_mem_with_options(
                &bytes,
                lopdf::LoadOptions::with_password(password),
            )
            .map_err(|err| match err {
                lopdf::Error::InvalidPassword => OpenError::InvalidPassword,
                err => OpenError::Decryption(format!(
                    "decryption failed (unsupported filter or AES-256 revision 6?): {err}"
                )),
            })?;
            let mut decrypted = Vec::with_capacity(bytes.len());
            document.save_to(&mut decrypted).map_err(|e| {
                OpenError::Decryption(format!("could not write decrypted PDF: {e}"))
            })?;
            let owned = annotations::has_owned_annotations(&decrypted);
            progress.store(70, Ordering::Relaxed);
            (decrypted, true, owned)
        } else {
            (bytes, false, unencrypted_owned)
        };

        let (data, owned_annotations) = if has_owned {
            annotations::load_owned(&data).map_err(|err| {
                OpenError::InvalidPdf(format!("could not read annotations: {err}"))
            })?
        } else {
            (data, Vec::new())
        };
        progress.store(80, Ordering::Relaxed);
        let data = Arc::new(PdfBytes(data));
        let (renderer, initialized, focus) = spawn_renderer(data.clone());
        let pages = initialized
            .recv()
            .map_err(|_| OpenError::InvalidPdf("render thread failed to start".into()))?
            .map_err(|err| match err {
                LoadPdfError::Decryption(err) => {
                    if password.is_none() {
                        OpenError::PasswordRequired
                    } else {
                        OpenError::Decryption(format!(
                            "hayro could not read decrypted PDF: {err:?}"
                        ))
                    }
                }
                err => OpenError::InvalidPdf(format!("could not parse PDF: {err:?}")),
            })?;
        progress.store(95, Ordering::Relaxed);

        let text_cache: Vec<OnceLock<Vec<TextSpan>>> =
            (0..pages.len()).map(|_| OnceLock::new()).collect();
        let extract_doc = Arc::new(OnceLock::new());
        let text_started = Arc::new(AtomicBool::new(false));
        let outlines = Arc::new(Mutex::new(Vec::new()));
        let outline_ready = Arc::new(AtomicBool::new(false));
        let metadata = Arc::new(Mutex::new(metadata::Metadata::default()));
        let metadata_started = Arc::new(AtomicBool::new(false));
        let metadata_loaded = Arc::new(AtomicBool::new(false));
        let metadata_dirty = Arc::new(AtomicBool::new(false));

        let document = Self {
            renderer,
            source: data,
            focus,
            extract_doc,
            text_started,
            pages,
            empty_page: PageGeometry {
                index: 0,
                width: 0.0,
                height: 0.0,
                media: annotations::PdfRect::default(),
                crop: annotations::PdfRect::default(),
                rotate: 0,
            },
            outlines,
            outline_ready,
            text_cache,
            encrypted,
            annotations: Mutex::new(annotations::AnnotationStore::from_annotations(
                owned_annotations,
            )),
            metadata,
            metadata_started,
            metadata_loaded,
            metadata_dirty,
        };
        // Kick off the text-layer parse right away in the background so
        // selection and search never wait on a UI-thread extraction later.
        document.ensure_text();
        progress.store(100, Ordering::Relaxed);
        Ok(document)
    }

    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    pub fn page(&self, index: usize) -> &PageGeometry {
        self.pages.get(index).unwrap_or(&self.empty_page)
    }

    fn ensure_text(&self) {
        if self.text_started.swap(true, Ordering::Relaxed) {
            return;
        }
        let source = self.source.clone();
        let extract = self.extract_doc.clone();
        let outlines = self.outlines.clone();
        let ready = self.outline_ready.clone();
        let pages = self.pages.len();
        thread::Builder::new()
            .name("Foliagx-text-layer".into())
            .spawn(move || {
                // Always initialize the text layer here, even when the
                // outline parses successfully; `text_layer_ready` depends on
                // it and text selection would otherwise never unlock.
                let doc = extract.get_or_init(|| load_extract_doc(&source.0));
                let mut parsed = outline::parse_bytes(&source.0, pages);
                if parsed.is_empty() {
                    // Fall back to pdf_extract's TOC for files lopdf cannot
                    // walk (or that expose no outline tree).
                    parsed = doc
                        .as_ref()
                        .map(|doc| outline::parse_extract(doc, pages))
                        .unwrap_or_default();
                }
                if let Ok(mut guard) = outlines.lock() {
                    *guard = parsed;
                }
                ready.store(true, Ordering::Release);
            })
            .expect("spawn text layer thread");
    }

    fn extract_doc(&self) -> Option<&pdf_extract::Document> {
        self.ensure_text();
        self.extract_doc
            .get_or_init(|| load_extract_doc(&self.source.0))
            .as_ref()
    }

    pub fn outline_snapshot(&self) -> Vec<OutlineItem> {
        self.ensure_text();
        self.outlines.lock().expect("outline lock").clone()
    }

    pub fn outline_ready(&self) -> bool {
        self.outline_ready.load(Ordering::Acquire)
    }

    pub fn is_encrypted(&self) -> bool {
        self.encrypted
    }

    pub fn annotations(&self) -> &Mutex<annotations::AnnotationStore> {
        &self.annotations
    }

    pub fn metadata(&self) -> MutexGuard<'_, metadata::Metadata> {
        if !self.metadata_started.swap(true, Ordering::Relaxed) {
            let source = self.source.clone();
            let store = self.metadata.clone();
            let loaded = self.metadata_loaded.clone();
            let dirty = self.metadata_dirty.clone();
            thread::Builder::new()
                .name("Foliagx-metadata".into())
                .spawn(move || {
                    let parsed = metadata::read(&source.0);
                    if dirty.load(Ordering::Relaxed) || loaded.load(Ordering::Acquire) {
                        return;
                    }
                    if let Ok(mut guard) = store.lock() {
                        *guard = parsed;
                        loaded.store(true, Ordering::Release);
                    }
                })
                .expect("spawn metadata thread");
        }
        let mut metadata = self.metadata.lock().expect("metadata lock");
        if !self.metadata_loaded.load(Ordering::Acquire) {
            let parsed = metadata::read(&self.source.0);
            if !self.metadata_dirty.load(Ordering::Relaxed) {
                *metadata = parsed;
            }
            self.metadata_loaded.store(true, Ordering::Release);
        }
        metadata
    }

    pub fn mark_metadata_dirty(&self) {
        self.metadata_dirty.store(true, Ordering::Relaxed);
    }

    pub fn mark_metadata_clean(&self) {
        self.metadata_dirty.store(false, Ordering::Relaxed);
    }

    pub fn metadata_is_dirty(&self) -> bool {
        self.metadata_dirty.load(Ordering::Relaxed)
    }

    pub fn source_bytes(&self) -> &[u8] {
        &self.source.0
    }

    pub fn save_with_annotations(&self) -> Result<Vec<u8>, String> {
        let store = self
            .annotations
            .lock()
            .map_err(|_| "annotation store poisoned".to_string())?;
        let bytes = save::write_annotations(&self.source.0, &store)?;
        drop(store);
        if !self.metadata_dirty.load(Ordering::Relaxed) {
            return Ok(bytes);
        }
        let metadata = self.metadata();
        metadata::write(&bytes, &metadata)
    }

    pub fn set_view_focus(&self, page: usize) {
        self.focus.store(page, Ordering::Relaxed);
    }

    pub fn render_page(&self, index: usize, scale: f32) -> Result<RenderedPage, String> {
        self.request_page(index, scale, false)
            .map(|page| page.expect("uncancellable renders always return a page"))
    }

    pub fn render_page_cancellable(
        &self,
        index: usize,
        scale: f32,
    ) -> Result<Option<RenderedPage>, String> {
        self.request_page(index, scale, true)
    }

    fn request_page(
        &self,
        index: usize,
        scale: f32,
        cancellable: bool,
    ) -> Result<Option<RenderedPage>, String> {
        let (family, font) = fonts::settings_font();
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        let request = RenderRequest {
            index,
            scale,
            family,
            font,
            cancellable,
            reply: reply_tx,
        };
        self.renderer
            .send(request)
            .map_err(|_| "render thread unavailable".to_string())?;
        reply_rx
            .recv()
            .map_err(|_| "render thread unavailable".to_string())?
    }

    pub fn text_spans(&self, index: usize) -> &[TextSpan] {
        let Some(lock) = self.text_cache.get(index) else {
            return &[];
        };
        lock.get_or_init(|| {
            self.extract_doc()
                .map(|doc| text::extract_page(doc, index))
                .unwrap_or_default()
        })
    }

    /// Whether the whole-document text layer has finished parsing in the
    /// background. While false, `text_spans` would block its caller until
    /// parsing completes, so UI threads must use [`Self::try_text_spans`].
    pub fn text_layer_ready(&self) -> bool {
        self.extract_doc.get().is_some()
    }

    /// Like [`Self::text_spans`], but returns `None` instead of blocking
    /// while the text layer is still being parsed in the background. Safe
    /// to call from a UI thread.
    pub fn try_text_spans(&self, index: usize) -> Option<&[TextSpan]> {
        if !self.text_layer_ready() {
            return None;
        }
        Some(self.text_spans(index))
    }

    pub fn search(&self, query: &str) -> Vec<SearchHit> {
        if query.is_empty() {
            return Vec::new();
        }
        let spans: Vec<Vec<TextSpan>> = (0..self.pages.len())
            .map(|index| self.text_spans(index).to_vec())
            .collect();
        search::find(&spans, query)
    }
}

fn spawn_renderer(
    data: Arc<PdfBytes>,
) -> (
    mpsc::Sender<RenderRequest>,
    mpsc::Receiver<RenderInit>,
    Arc<AtomicUsize>,
) {
    let (request_tx, request_rx) = mpsc::channel::<RenderRequest>();
    let (init_tx, init_rx) = mpsc::sync_channel(1);
    let focus = Arc::new(AtomicUsize::new(0));

    let pdf = match Pdf::new(data) {
        Ok(pdf) => Arc::new(pdf),
        Err(err) => {
            let _ = init_tx.send(Err(err));
            drop(init_tx);
            drop(request_rx);
            return (request_tx, init_rx, focus);
        }
    };
    let pages: Vec<PageGeometry> = pdf
        .pages()
        .iter()
        .enumerate()
        .map(|(index, page)| {
            let (width, height) = page.render_dimensions();
            let media = page.media_box();
            let crop = page.intersected_crop_box();
            PageGeometry {
                index,
                width,
                height,
                media: annotations::PdfRect::new(
                    media.x0 as f32,
                    media.y0 as f32,
                    (media.x1 - media.x0) as f32,
                    (media.y1 - media.y0) as f32,
                ),
                crop: annotations::PdfRect::new(
                    crop.x0 as f32,
                    crop.y0 as f32,
                    (crop.x1 - crop.x0) as f32,
                    (crop.y1 - crop.y0) as f32,
                ),
                rotate: match page.rotation() {
                    hayro::hayro_syntax::page::Rotation::Horizontal => 90,
                    hayro::hayro_syntax::page::Rotation::Flipped => 180,
                    hayro::hayro_syntax::page::Rotation::FlippedHorizontal => 270,
                    hayro::hayro_syntax::page::Rotation::None => 0,
                },
            }
        })
        .collect();
    let _ = init_tx.send(Ok(pages));
    drop(init_tx);

    let requests = Arc::new(Mutex::new(request_rx));
    let workers = thread::available_parallelism()
        .map(|count| count.get())
        .unwrap_or(2)
        .clamp(2, 8);
    for worker in 0..workers {
        let pdf = pdf.clone();
        let requests = requests.clone();
        let renderer_focus = focus.clone();
        thread::Builder::new()
            .name(format!("Foliagx-render-{worker}"))
            .spawn(move || run_renderer(pdf, requests, renderer_focus))
            .expect("spawn pdf render thread");
    }
    (request_tx, init_rx, focus)
}

fn run_renderer(
    pdf: Arc<Pdf>,
    requests: Arc<Mutex<mpsc::Receiver<RenderRequest>>>,
    focus: Arc<AtomicUsize>,
) {
    let mut cache = RenderCache::new();
    let mut scratch = RenderScratch::new();
    let mut family: Option<String> = None;
    let mut rendered = 0usize;
    loop {
        let request = {
            let receiver = requests.lock().expect("render queue lock");
            match receiver.recv() {
                Ok(request) => request,
                Err(_) => break,
            }
        };
        let focus_page = focus.load(Ordering::Relaxed);
        if request.cancellable && request.index.abs_diff(focus_page) > CANCEL_RADIUS {
            let _ = request.reply.send(Ok(None));
            continue;
        }
        if request.family != family {
            family = request.family.clone();
            cache = RenderCache::new();
            scratch.reset_resources();
            rendered = 0;
        }
        if rendered >= CACHE_RESET_INTERVAL {
            cache = RenderCache::new();
            scratch.reset_resources();
            rendered = 0;
        }
        rendered += 1;
        let result = render_page_with(
            &pdf,
            &cache,
            &mut scratch,
            request.index,
            request.scale,
            request.font,
        );
        let _ = request.reply.send(result.map(Some));
    }
}

/// Drop the cached fallback font so the next render re-reads the setting.
pub fn invalidate_font_cache() {
    fonts::invalidate_settings_font();
}

/// Render a page straight from PDF bytes, keeping native annotations visible.
pub fn render_bytes_with_annotations(
    bytes: Vec<u8>,
    index: usize,
    scale: f32,
    family: Option<&str>,
) -> Result<RenderedPage, String> {
    let pdf = Pdf::new(bytes).map_err(|err| format!("could not read PDF: {err:?}"))?;
    let cache = RenderCache::new();
    let mut scratch = RenderScratch::new();
    let font = family.and_then(fonts::font_for_family);
    render_page_with(&pdf, &cache, &mut scratch, index, scale, font)
}

fn render_page_with<'a>(
    pdf: &'a Pdf,
    cache: &RenderCache<'a>,
    scratch: &mut RenderScratch,
    index: usize,
    scale: f32,
    font: Option<fonts::FontData>,
) -> Result<RenderedPage, String> {
    if !scale.is_finite() || scale <= 0.0 {
        return Err(format!("invalid render scale: {scale}"));
    }
    let Some(page) = pdf.pages().get(index) else {
        return Err(format!("page index {index} out of range"));
    };
    let (width, height) = page.render_dimensions();
    let limit = u16::MAX as f32 / width.max(height).max(1.0);
    let scale = scale.min(limit);
    let pixel_width = (width * scale) as u16;
    let pixel_height = (height * scale) as u16;

    let interpreter = {
        let default_resolver = InterpreterSettings::default().font_resolver;
        InterpreterSettings {
            font_resolver: Arc::new(move |query: &FontQuery| {
                if let (FontQuery::Fallback(_), Some(font)) = (query, &font) {
                    return Some((font.clone(), 0));
                }
                default_resolver(query)
            }),
            ..InterpreterSettings::default()
        }
    };

    let pixels = std::panic::catch_unwind(AssertUnwindSafe(|| {
        scratch.context.reset_and_resize(pixel_width, pixel_height);
        let transform = Affine::scale_non_uniform(scale as f64, scale as f64)
            * page.initial_transform(true).to_kurbo();
        render_into(
            page,
            cache,
            &interpreter,
            &RenderSettings::default(),
            &mut scratch.context,
            transform,
        );
        scratch.context.flush();

        let mut pixels = vec![0u8; pixel_width as usize * pixel_height as usize * 4];
        let target = PixmapMut::new(pixel_width, pixel_height, &mut pixels)
            .expect("render buffer has a valid size");
        scratch.context.render_with(
            target,
            &mut scratch.resources,
            RasterizerSettings {
                target_init: TargetInit::Clear(WHITE),
                ..Default::default()
            },
        );
        pixels
    }))
    .map_err(|_| format!("rendering page {index} failed"))?;

    Ok(RenderedPage {
        width: u32::from(pixel_width),
        height: u32::from(pixel_height),
        pixels,
    })
}
