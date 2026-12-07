pub mod annotations;
mod appearance;
mod fonts;
pub mod metadata;
mod outline;
pub mod save;
mod search;
mod text;

#[cfg(test)]
mod tests;

use std::panic::AssertUnwindSafe;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::thread;

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_interpret::font::FontQuery;
use hayro::hayro_syntax::LoadPdfError;
use hayro::hayro_syntax::Pdf;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings};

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
    extract_doc: Option<pdf_extract::Document>,
    pages: Vec<PageGeometry>,
    empty_page: PageGeometry,
    outlines: Vec<OutlineItem>,
    text_cache: Vec<OnceLock<Vec<TextSpan>>>,
    encrypted: bool,
    annotations: Mutex<annotations::AnnotationStore>,
    metadata: Mutex<metadata::Metadata>,
    metadata_loaded: AtomicBool,
    metadata_dirty: AtomicBool,
}

const RENDER_RADIUS: usize = 3;
const CACHE_RESET_INTERVAL: usize = 64;

const _: fn() = || {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<PdfDocument>();
};

impl PdfDocument {
    pub fn open(path: impl AsRef<Path>, password: Option<&str>) -> Result<Self, OpenError> {
        let bytes = std::fs::read(path)?;
        // A byte scan for an /Encrypt marker decides whether lopdf is needed at
        // all; unencrypted files skip the extra full parse of large documents.
        // A false negative (marker hidden in compressed streams) is recovered by
        // mapping hayro's decryption error back to the password prompt below.
        let (data, encrypted) = if bytes.windows(8).any(|window| window == b"/Encrypt") {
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
            (decrypted, true)
        } else {
            (bytes, false)
        };

        let (data, owned_annotations) = if annotations::has_owned_annotations(&data) {
            annotations::load_owned(&data).map_err(|err| {
                OpenError::InvalidPdf(format!("could not read annotations: {err}"))
            })?
        } else {
            (data, Vec::new())
        };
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

        let extract_doc = std::panic::catch_unwind(AssertUnwindSafe(|| {
            pdf_extract::Document::load_mem(data.0.as_slice())
        }))
        .ok()
        .and_then(Result::ok);
        let outlines = extract_doc
            .as_ref()
            .map(|doc| outline::parse(doc, pages.len()))
            .unwrap_or_default();
        let text_cache: Vec<OnceLock<Vec<TextSpan>>> =
            (0..pages.len()).map(|_| OnceLock::new()).collect();

        Ok(Self {
            renderer,
            source: data,
            focus,
            extract_doc,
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
            text_cache,
            encrypted,
            annotations: Mutex::new(annotations::AnnotationStore::from_annotations(
                owned_annotations,
            )),
            metadata: Mutex::new(metadata::Metadata::default()),
            metadata_loaded: AtomicBool::new(false),
            metadata_dirty: AtomicBool::new(false),
        })
    }

    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    pub fn page(&self, index: usize) -> &PageGeometry {
        self.pages.get(index).unwrap_or(&self.empty_page)
    }

    pub fn outline(&self) -> &[OutlineItem] {
        &self.outlines
    }

    pub fn is_encrypted(&self) -> bool {
        self.encrypted
    }

    pub fn annotations(&self) -> &Mutex<annotations::AnnotationStore> {
        &self.annotations
    }

    pub fn metadata(&self) -> MutexGuard<'_, metadata::Metadata> {
        let mut metadata = self.metadata.lock().expect("metadata lock");
        if !self.metadata_loaded.swap(true, Ordering::Relaxed) {
            *metadata = metadata::read(&self.source.0);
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
            self.extract_doc
                .as_ref()
                .map(|doc| text::extract_page(doc, index))
                .unwrap_or_default()
        })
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
    let requests = Arc::new(Mutex::new(request_rx));
    let (init_tx, init_rx) = mpsc::sync_channel(1);
    let focus = Arc::new(AtomicUsize::new(0));
    let workers = thread::available_parallelism()
        .map(|count| count.get())
        .unwrap_or(2)
        .clamp(2, 8);
    for worker in 0..workers {
        let data = data.clone();
        let requests = requests.clone();
        let renderer_focus = focus.clone();
        let init_tx = (worker == 0).then(|| init_tx.clone());
        thread::Builder::new()
            .name(format!("swiftleaf-render-{worker}"))
            .spawn(move || run_renderer(data, requests, init_tx, renderer_focus))
            .expect("spawn pdf render thread");
    }
    drop(init_tx);
    (request_tx, init_rx, focus)
}

fn run_renderer(
    data: Arc<PdfBytes>,
    requests: Arc<Mutex<mpsc::Receiver<RenderRequest>>>,
    init_tx: Option<SyncSender<RenderInit>>,
    focus: Arc<AtomicUsize>,
) {
    let pdf = match Pdf::new(data) {
        Ok(pdf) => pdf,
        Err(err) => {
            if let Some(init_tx) = init_tx {
                let _ = init_tx.send(Err(err));
            }
            return;
        }
    };
    if let Some(init_tx) = init_tx {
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
    }

    let mut cache = RenderCache::new();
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
        if request.cancellable && request.index.abs_diff(focus_page) > RENDER_RADIUS {
            let _ = request.reply.send(Ok(None));
            continue;
        }
        if request.family != family {
            family = request.family.clone();
            cache = RenderCache::new();
            rendered = 0;
        }
        if rendered >= CACHE_RESET_INTERVAL {
            cache = RenderCache::new();
            rendered = 0;
        }
        rendered += 1;
        let result = render_page_with(&pdf, &cache, request.index, request.scale, request.font);
        let _ = request.reply.send(result.map(Some));
    }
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
    let font = family.and_then(fonts::font_for_family);
    render_page_with(&pdf, &cache, index, scale, font)
}

fn render_page_with<'a>(
    pdf: &'a Pdf,
    cache: &RenderCache<'a>,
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

    let pixmap = std::panic::catch_unwind(AssertUnwindSafe(|| {
        hayro::render(
            page,
            cache,
            &interpreter,
            &RenderSettings::default(),
            &PixmapSettings {
                x_scale: scale,
                y_scale: scale,
                bg_color: WHITE,
            },
        )
    }))
    .map_err(|_| format!("rendering page {index} failed"))?;

    Ok(RenderedPage {
        width: u32::from(pixmap.width()),
        height: u32::from(pixmap.height()),
        pixels: pixmap.data_as_u8_slice().to_vec(),
    })
}
