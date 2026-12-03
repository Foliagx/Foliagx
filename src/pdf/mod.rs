mod fonts;
mod outline;
mod search;
mod text;

#[cfg(test)]
mod tests;

use std::panic::AssertUnwindSafe;
use std::path::Path;
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, OnceLock};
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

struct RenderRequest {
    index: usize,
    scale: f32,
    family: Option<String>,
    font: Option<fonts::FontData>,
    reply: SyncSender<Result<RenderedPage, String>>,
}

pub struct PdfDocument {
    renderer: mpsc::Sender<RenderRequest>,
    extract_doc: Option<pdf_extract::Document>,
    pages: Vec<PageGeometry>,
    empty_page: PageGeometry,
    outlines: Vec<OutlineItem>,
    text_cache: Vec<OnceLock<Vec<TextSpan>>>,
    encrypted: bool,
}

const _: fn() = || {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<PdfDocument>();
};

impl PdfDocument {
    pub fn open(path: impl AsRef<Path>, password: Option<&str>) -> Result<Self, OpenError> {
        let bytes = std::fs::read(path)?;
        let container = match lopdf::Document::load_mem(&bytes) {
            Ok(document) => document,
            Err(err) => {
                // Some encrypted files fail to load before their trailer can be read.
                if bytes.windows(8).any(|window| window == b"/Encrypt") {
                    return Err(if password.is_none() {
                        OpenError::PasswordRequired
                    } else {
                        OpenError::Decryption(format!("could not read encrypted PDF: {err}"))
                    });
                }
                return Err(OpenError::InvalidPdf(err.to_string()));
            }
        };
        let encrypted = container.is_encrypted();

        let data = if encrypted {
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
            decrypted
        } else {
            bytes
        };

        let (renderer, initialized) = spawn_renderer(data.clone());
        let pages = initialized
            .recv()
            .map_err(|_| OpenError::InvalidPdf("render thread failed to start".into()))?
            .map_err(|err| match err {
                LoadPdfError::Decryption(err) => {
                    OpenError::Decryption(format!("hayro could not read decrypted PDF: {err:?}"))
                }
                err => OpenError::InvalidPdf(format!("could not parse PDF: {err:?}")),
            })?;

        let extract_doc =
            std::panic::catch_unwind(AssertUnwindSafe(|| pdf_extract::Document::load_mem(&data)))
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
            extract_doc,
            pages,
            empty_page: PageGeometry {
                index: 0,
                width: 0.0,
                height: 0.0,
            },
            outlines,
            text_cache,
            encrypted,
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

    pub fn render_page(&self, index: usize, scale: f32) -> Result<RenderedPage, String> {
        let (family, font) = fonts::settings_font();
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        let request = RenderRequest {
            index,
            scale,
            family,
            font,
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
    data: Vec<u8>,
) -> (
    mpsc::Sender<RenderRequest>,
    mpsc::Receiver<Result<Vec<PageGeometry>, LoadPdfError>>,
) {
    let (request_tx, request_rx) = mpsc::channel::<RenderRequest>();
    let (init_tx, init_rx) = mpsc::sync_channel(1);
    thread::Builder::new()
        .name("swiftleaf-render".into())
        .spawn(move || run_renderer(data, request_rx, init_tx))
        .expect("spawn pdf render thread");
    (request_tx, init_rx)
}

fn run_renderer(
    data: Vec<u8>,
    requests: mpsc::Receiver<RenderRequest>,
    init_tx: SyncSender<Result<Vec<PageGeometry>, LoadPdfError>>,
) {
    let pdf = match Pdf::new(data) {
        Ok(pdf) => pdf,
        Err(err) => {
            let _ = init_tx.send(Err(err));
            return;
        }
    };
    let pages: Vec<PageGeometry> = pdf
        .pages()
        .iter()
        .enumerate()
        .map(|(index, page)| {
            let (width, height) = page.render_dimensions();
            PageGeometry {
                index,
                width,
                height,
            }
        })
        .collect();
    let _ = init_tx.send(Ok(pages));

    let mut cache = RenderCache::new();
    let mut family: Option<String> = None;
    while let Ok(request) = requests.recv() {
        if request.family != family {
            family = request.family.clone();
            cache = RenderCache::new();
        }
        let result = render_page_with(&pdf, &cache, request.index, request.scale, request.font);
        let _ = request.reply.send(result);
    }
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
