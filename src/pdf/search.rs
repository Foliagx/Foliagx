use super::{SearchHit, TextSpan};

pub(crate) fn find(spans_by_page: &[Vec<TextSpan>], query: &str) -> Vec<SearchHit> {
    let needle: Vec<char> = query.chars().flat_map(char::to_lowercase).collect();
    if needle.is_empty() {
        return Vec::new();
    }

    let mut hits = Vec::new();
    for (page, spans) in spans_by_page.iter().enumerate() {
        let mut folded: Vec<char> = Vec::new();
        let mut origins: Vec<usize> = Vec::new();
        let mut ranges = Vec::with_capacity(spans.len());
        let mut char_count = 0;
        for span in spans {
            let start = char_count;
            for ch in span.text.chars() {
                for lower in ch.to_lowercase() {
                    folded.push(lower);
                    origins.push(char_count);
                }
                char_count += 1;
            }
            ranges.push((start, char_count));
        }

        let mut pos = 0;
        while pos + needle.len() <= folded.len() {
            if folded[pos..pos + needle.len()] != needle[..] {
                pos += 1;
                continue;
            }

            let start_char = origins[pos];
            let end = pos + needle.len();
            let end_char = origins.get(end).copied().unwrap_or(char_count);
            let mut rects = Vec::new();
            for (span, &(start, stop)) in spans.iter().zip(&ranges) {
                let from = start_char.max(start);
                let to = end_char.min(stop);
                if from >= to {
                    continue;
                }
                let length = (stop - start) as f32;
                let x0 = span.x + span.width * ((from - start) as f32 / length).clamp(0.0, 1.0);
                let x1 = span.x + span.width * ((to - start) as f32 / length).clamp(0.0, 1.0);
                rects.push((x0, span.y, (x1 - x0).max(0.0), span.height));
            }

            hits.push(SearchHit {
                page,
                start_char,
                end_char,
                rects,
            });
            pos += needle.len();
        }
    }
    hits
}
