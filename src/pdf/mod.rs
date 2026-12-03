mod fonts;
mod outline;
mod search;
mod text;

#[cfg(test)]
mod tests;

use std::panic::AssertUnwindSafe;
use std::path::Path;
use std::sync::{Arc, OnceLock};

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_interpret::font::FontQuery;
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

pub struct PdfDocument {
    pdf: Pdf,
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

        let pdf = Pdf::new(data.clone()).map_err(|err| match err {
            hayro::hayro_syntax::LoadPdfError::Decryption(err) => {
                OpenError::Decryption(format!("hayro could not read decrypted PDF: {err:?}"))
            }
            err => OpenError::InvalidPdf(format!("could not parse PDF: {err:?}")),
        })?;
        let page_count = pdf.pages().len();
        let pages = pdf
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

        let extract_doc =
            std::panic::catch_unwind(AssertUnwindSafe(|| pdf_extract::Document::load_mem(&data)))
                .ok()
                .and_then(Result::ok);
        let outlines = extract_doc
            .as_ref()
            .map(|doc| outline::parse(doc, page_count))
            .unwrap_or_default();

        Ok(Self {
            pdf,
            extract_doc,
            pages,
            empty_page: PageGeometry {
                index: 0,
                width: 0.0,
                height: 0.0,
            },
            outlines,
            text_cache: (0..page_count).map(|_| OnceLock::new()).collect(),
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
        if !scale.is_finite() || scale <= 0.0 {
            return Err(format!("invalid render scale: {scale}"));
        }
        let page = self
            .pdf
            .pages()
            .get(index)
            .ok_or_else(|| format!("page index {index} out of range"))?;
        let (width, height) = page.render_dimensions();
        let limit = u16::MAX as f32 / width.max(height).max(1.0);
        let scale = scale.min(limit);

        let interpreter = {
            let default_resolver = InterpreterSettings::default().font_resolver;
            let user_font = fonts::settings_font();
            InterpreterSettings {
                font_resolver: Arc::new(move |query: &FontQuery| {
                    if let (FontQuery::Fallback(_), Some(font)) = (query, &user_font) {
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
                &RenderCache::new(),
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
