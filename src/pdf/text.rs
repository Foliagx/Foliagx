use pdf_extract::{Document, MediaBox, OutputDev, OutputError, Transform};

use super::TextSpan;

const LINE_TOLERANCE: f32 = 2.0;

fn is_cjk(ch: char) -> bool {
    matches!(
        ch as u32,
        0x3040..=0x30ff | 0x3400..=0x4dbf | 0x4e00..=0x9fff | 0xac00..=0xd7af | 0xf900..=0xfaff
    )
}

pub(crate) fn extract_page(doc: &Document, page: usize) -> Vec<TextSpan> {
    let mut dev = SpanDev::new(page);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        pdf_extract::output_doc_page(doc, &mut dev, (page + 1) as u32)
    }));
    match result {
        Ok(Ok(())) => dev.finish(),
        Ok(Err(err)) => {
            tracing::debug!("text extraction failed on page {page}: {err}");
            Vec::new()
        }
        Err(_) => {
            tracing::debug!("text extraction panicked on page {page}");
            Vec::new()
        }
    }
}

struct SpanDev {
    page: usize,
    left: f64,
    top: f64,
    page_width: f32,
    page_height: f32,
    current: Option<TextSpan>,
    spans: Vec<TextSpan>,
}

impl SpanDev {
    fn new(page: usize) -> Self {
        Self {
            page,
            left: 0.0,
            top: 0.0,
            page_width: f32::MAX,
            page_height: f32::MAX,
            current: None,
            spans: Vec::new(),
        }
    }

    fn flush(&mut self) {
        if let Some(span) = self.current.take()
            && !span.text.is_empty()
        {
            self.spans.push(span);
        }
    }

    fn finish(mut self) -> Vec<TextSpan> {
        self.flush();
        // pdf_extract ends a "line" per text-showing operation, so words from
        // one visual line usually arrive as separate spans. Restore the word
        // spaces that live only in the glyph positions.
        let mut previous: Option<(f32, f32, f32, char)> = None;
        for span in &mut self.spans {
            if let Some((y, end, height, last)) = previous {
                let first = span.text.chars().next().unwrap_or_default();
                let gap = span.x - end;
                if (span.y - y).abs() <= LINE_TOLERANCE
                    && (span.height - height).abs() <= 1.0
                    && gap > height * 0.2
                    && !last.is_whitespace()
                    && !first.is_whitespace()
                    && !is_cjk(last)
                    && !is_cjk(first)
                {
                    span.text.insert(0, ' ');
                }
            }
            let last = span.text.chars().next_back().unwrap_or_default();
            previous = Some((span.y, span.x + span.width, span.height, last));
        }
        self.spans
    }
}

impl OutputDev for SpanDev {
    fn begin_page(
        &mut self,
        _page_num: u32,
        media_box: &MediaBox,
        _art_box: Option<(f64, f64, f64, f64)>,
    ) -> Result<(), OutputError> {
        self.left = media_box.llx;
        self.top = media_box.ury;
        self.page_width = (media_box.urx - media_box.llx).max(0.0) as f32;
        self.page_height = (media_box.ury - media_box.lly).max(0.0) as f32;
        Ok(())
    }

    fn end_page(&mut self) -> Result<(), OutputError> {
        self.flush();
        Ok(())
    }

    fn output_character(
        &mut self,
        trm: &Transform,
        width: f64,
        spacing: f64,
        font_size: f64,
        char: &str,
    ) -> Result<(), OutputError> {
        if char.is_empty() || !font_size.is_finite() || font_size <= 0.0 {
            return Ok(());
        }

        // The text matrix already contains the font size; only the unit vectors' lengths
        // are needed to turn PDF text-space metrics into page-space pixels.
        let scale_x = (trm.m11 * trm.m11 + trm.m12 * trm.m12).sqrt();
        let scale_y = (trm.m21 * trm.m21 + trm.m22 * trm.m22).sqrt();
        if !scale_x.is_finite() || !scale_y.is_finite() || scale_x <= 0.0 || scale_y <= 0.0 {
            return Ok(());
        }

        let height = (font_size * scale_y) as f32;
        let advance = ((width * font_size + spacing).abs() * scale_x) as f32;
        let x = (trm.m31 - self.left) as f32;
        let y = (self.top - trm.m32 - font_size * scale_y) as f32;
        if !x.is_finite() || !y.is_finite() || !height.is_finite() || !advance.is_finite() {
            return Ok(());
        }

        let x = x.clamp(0.0, self.page_width);
        let y = y.clamp(0.0, self.page_height);
        let advance = advance.max(0.5);

        let merge = self.current.as_ref().is_some_and(|span| {
            let gap = x - (span.x + span.width);
            (span.y - y).abs() <= LINE_TOLERANCE
                && gap >= -2.0
                && gap <= 3.0 * span.font_size.max(1.0)
                && (span.font_size - height).abs() <= 1.0
        });

        if merge {
            let span = self.current.as_mut().expect("merge implies a current span");
            let gap = x - (span.x + span.width);
            let next = char.chars().next().unwrap_or_default();
            let previous_word = span.text.chars().next_back().unwrap_or_default();
            if gap > height * 0.2
                && !next.is_whitespace()
                && !is_cjk(next)
                && !is_cjk(previous_word)
                && !previous_word.is_whitespace()
            {
                span.text.push(' ');
                span.width += gap;
            }
            span.text.push_str(char);
            span.width = span.width.max(x + advance - span.x);
            let bottom = (y + height).max(span.y + span.height);
            span.y = span.y.min(y);
            span.height = bottom - span.y;
        } else {
            self.flush();
            self.current = Some(TextSpan {
                page: self.page,
                text: char.to_owned(),
                x,
                y,
                width: advance,
                height,
                font_size: height,
            });
        }
        Ok(())
    }

    fn begin_word(&mut self) -> Result<(), OutputError> {
        Ok(())
    }

    fn end_word(&mut self) -> Result<(), OutputError> {
        Ok(())
    }

    fn end_line(&mut self) -> Result<(), OutputError> {
        self.flush();
        Ok(())
    }
}
