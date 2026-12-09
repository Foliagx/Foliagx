use std::collections::HashMap;

use gpui::{Pixels, Point, ScrollHandle};
use swiftleaf::pdf::PdfDocument;
use swiftleaf::pdf::annotations::PdfRect;

/// The left-button tool used when no annotation tool is active.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Default)]
pub enum CursorTool {
    /// Drag to select text (PDF.js default).
    #[default]
    Text,
    /// Drag to pan the document.
    Hand,
}

/// Active hand-tool pan.
#[derive(Clone)]
pub struct HandDrag {
    pub start: Point<Pixels>,
    pub offset: Point<Pixels>,
    pub handle: ScrollHandle,
}

/// Active text selection plus the runs it was built from.
pub struct TextSelectionState {
    pub anchor: Caret,
    pub focus: Caret,
    pub runs: Vec<Run>,
}

/// One selectable run of text, in reading order.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub page: usize,
    /// CropBox-space rectangle (intrinsic/user rotation not applied).
    pub rect: PdfRect,
    pub text: String,
}

/// A caret position: a character offset inside a run.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct Caret {
    pub run: usize,
    pub offset: usize,
}

/// Build the selectable runs for the given pages, in reading order
/// (page ascending, then top-to-bottom, left-to-right).
///
/// Uses `try_text_spans`, so a still-parsing text layer yields no runs
/// instead of blocking the UI thread.
pub fn build_runs(document: &PdfDocument, pages: &[usize]) -> Vec<Run> {
    let mut runs = Vec::new();
    for &page in pages {
        let Some(spans) = document.try_text_spans(page) else {
            continue;
        };
        if spans.is_empty() {
            continue;
        }
        let space = document.page(page).space();
        let mut ordered: Vec<&swiftleaf::pdf::TextSpan> = spans.iter().collect();
        ordered.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
        for span in ordered {
            if span.text.is_empty() {
                continue;
            }
            let rect = space.from_media(PdfRect::new(span.x, span.y, span.width, span.height));
            runs.push(Run {
                page,
                rect,
                text: span.text.clone(),
            });
        }
    }
    runs
}

/// Hit-test a CropBox-space point against the runs of one page.
pub fn caret_at(runs: &[Run], page: usize, x: f32, y: f32) -> Option<Caret> {
    let mut best: Option<(u32, u32, usize)> = None;
    for (index, run) in runs.iter().enumerate() {
        if run.page != page {
            continue;
        }
        let vertical = if y < run.rect.y {
            run.rect.y - y
        } else if y > run.rect.bottom() {
            y - run.rect.bottom()
        } else {
            0.0
        };
        let horizontal = if x < run.rect.x {
            run.rect.x - x
        } else if x > run.rect.right() {
            x - run.rect.right()
        } else {
            0.0
        };
        let key = (vertical as u32, horizontal as u32, index);
        if best.is_none_or(|current| key < current) {
            best = Some(key);
        }
    }
    let (_, _, index) = best?;
    let run = &runs[index];
    let chars = run.text.chars().count();
    let offset = if chars == 0 || run.rect.w <= 0.0 {
        0
    } else {
        let ratio = ((x - run.rect.x) / run.rect.w).clamp(0.0, 1.0);
        (ratio * chars as f32).round() as usize
    };
    Some(Caret {
        run: index,
        offset: offset.min(chars),
    })
}

/// Compute highlight rectangles and the selected text for the range
/// between two carets (order-independent).
pub fn highlight(runs: &[Run], a: Caret, b: Caret) -> (HashMap<usize, Vec<PdfRect>>, String) {
    let (start, end) = if a <= b { (a, b) } else { (b, a) };
    let mut rects: HashMap<usize, Vec<PdfRect>> = HashMap::new();
    let mut text = String::new();
    let mut previous: Option<&Run> = None;

    for index in start.run..=end.run {
        let Some(run) = runs.get(index) else {
            break;
        };
        let chars = run.text.chars().count();
        if chars == 0 {
            continue;
        }
        let from = if index == start.run {
            start.offset.min(chars)
        } else {
            0
        };
        let to = if index == end.run {
            end.offset.min(chars)
        } else {
            chars
        };
        if to <= from {
            continue;
        }
        let x0 = run.rect.x + run.rect.w * (from as f32 / chars as f32);
        let x1 = run.rect.x + run.rect.w * (to as f32 / chars as f32);
        rects.entry(run.page).or_default().push(PdfRect::new(
            x0,
            run.rect.y,
            (x1 - x0).max(0.0),
            run.rect.h,
        ));

        if let Some(previous) = previous {
            let same_line = previous.page == run.page
                && (previous.rect.y - run.rect.y).abs() <= previous.rect.h.max(run.rect.h) * 0.6;
            text.push(if same_line { ' ' } else { '\n' });
        }
        text.extend(run.text.chars().skip(from).take(to - from));
        previous = Some(run);
    }

    (rects, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(page: usize, x: f32, y: f32, w: f32, h: f32, text: &str) -> Run {
        Run {
            page,
            rect: PdfRect::new(x, y, w, h),
            text: text.to_string(),
        }
    }

    #[test]
    fn caret_uses_character_proportion() {
        let runs = vec![run(0, 10.0, 10.0, 100.0, 12.0, "hello")];
        assert_eq!(
            caret_at(&runs, 0, 10.0, 15.0),
            Some(Caret { run: 0, offset: 0 })
        );
        assert_eq!(
            caret_at(&runs, 0, 60.0, 15.0),
            Some(Caret { run: 0, offset: 3 })
        );
        assert_eq!(
            caret_at(&runs, 0, 200.0, 15.0),
            Some(Caret { run: 0, offset: 5 })
        );
    }

    #[test]
    fn highlight_within_one_run() {
        let runs = vec![run(0, 0.0, 0.0, 100.0, 10.0, "hello")];
        let (rects, text) = highlight(
            &runs,
            Caret { run: 0, offset: 1 },
            Caret { run: 0, offset: 4 },
        );
        assert_eq!(text, "ell");
        assert_eq!(rects[&0], vec![PdfRect::new(20.0, 0.0, 60.0, 10.0)]);
    }

    #[test]
    fn highlight_spans_lines_and_pages() {
        let runs = vec![
            run(0, 0.0, 0.0, 50.0, 10.0, "ab"),
            run(0, 0.0, 12.0, 50.0, 10.0, "cd"),
            run(1, 0.0, 0.0, 50.0, 10.0, "ef"),
        ];
        let (rects, text) = highlight(
            &runs,
            Caret { run: 0, offset: 1 },
            Caret { run: 2, offset: 1 },
        );
        assert_eq!(text, "b\ncd\ne");
        assert_eq!(rects[&0].len(), 2);
        assert_eq!(rects[&1].len(), 1);
    }

    #[test]
    fn reverse_selection_is_normalized() {
        let runs = vec![run(0, 0.0, 0.0, 100.0, 10.0, "hello")];
        let forward = highlight(
            &runs,
            Caret { run: 0, offset: 1 },
            Caret { run: 0, offset: 4 },
        );
        let backward = highlight(
            &runs,
            Caret { run: 0, offset: 4 },
            Caret { run: 0, offset: 1 },
        );
        assert_eq!(forward, backward);
    }

    #[test]
    fn empty_selection_yields_nothing() {
        let runs = vec![run(0, 0.0, 0.0, 100.0, 10.0, "hello")];
        let (rects, text) = highlight(
            &runs,
            Caret { run: 0, offset: 2 },
            Caret { run: 0, offset: 2 },
        );
        assert!(rects.is_empty());
        assert!(text.is_empty());
    }
}
