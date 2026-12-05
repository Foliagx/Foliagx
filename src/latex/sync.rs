use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SourceLocation {
    pub file: PathBuf,
    pub line: usize,
    pub column: usize,
    pub page: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PdfLocation {
    pub page: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewState {
    pub page: usize,
    pub zoom: f32,
    pub scroll_y: f32,
    pub rotation: usize,
}

pub fn normalize_text(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_lowercase()
}

pub fn forward_search(page_texts: &[String], source_line: &str) -> Option<PdfLocation> {
    let needle = normalize_text(source_line);
    if needle.len() < 4 {
        return None;
    }
    page_texts
        .iter()
        .enumerate()
        .find(|(_, text)| normalize_text(text).contains(&needle))
        .map(|(page, _)| PdfLocation { page })
}

pub fn inverse_search(
    sources: &[(PathBuf, String)],
    page_text: &str,
    page: usize,
) -> Option<SourceLocation> {
    let haystack = normalize_text(page_text);
    if haystack.len() < 4 {
        return None;
    }
    let mut best: Option<(usize, usize, SourceLocation)> = None;
    for (file, text) in sources {
        for (index, line) in text.lines().enumerate() {
            let needle = normalize_text(line);
            if needle.len() < 4 || !haystack.contains(&needle) {
                continue;
            }
            let location = SourceLocation {
                file: file.clone(),
                line: index + 1,
                column: line
                    .chars()
                    .take_while(|character| character.is_whitespace())
                    .count(),
                page,
            };
            if best
                .as_ref()
                .is_none_or(|(length, _, _)| needle.len() > *length)
            {
                best = Some((needle.len(), page, location));
            }
        }
    }
    best.map(|(_, _, location)| location)
}

pub fn preserve_view_state(state: ViewState, new_page_count: usize) -> ViewState {
    if new_page_count == 0 {
        return state;
    }
    ViewState {
        page: state.page.min(new_page_count - 1),
        ..state
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Artifact {
    pub path: PathBuf,
    pub modified: SystemTime,
}

impl Artifact {
    pub fn from_path(path: &Path) -> std::io::Result<Self> {
        Ok(Self {
            path: path.to_path_buf(),
            modified: std::fs::metadata(path)?.modified()?,
        })
    }

    pub fn changed_since(&self, previous: Option<&Self>) -> bool {
        previous.is_none_or(|old| self.path != old.path || self.modified > old.modified)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forward_search_matches_normalized_text() {
        let pages = vec!["Title".to_string(), "A  unique\nphrase".to_string()];
        assert_eq!(
            forward_search(&pages, "unique phrase"),
            Some(PdfLocation { page: 1 })
        );
        assert_eq!(forward_search(&pages, "a"), None);
    }

    #[test]
    fn inverse_search_prefers_longest_line() {
        let sources = vec![(
            PathBuf::from("doc/main.tex"),
            "short\nA unique phrase in source\n".to_string(),
        )];
        let location = inverse_search(&sources, "A unique phrase in source rendered", 3).unwrap();
        assert_eq!(location.file, PathBuf::from("doc/main.tex"));
        assert_eq!(location.line, 2);
        assert_eq!(location.page, 3);
    }

    #[test]
    fn reload_clamps_page_and_keeps_view() {
        let state = ViewState {
            page: 8,
            zoom: 1.4,
            scroll_y: 320.0,
            rotation: 1,
        };
        assert_eq!(
            preserve_view_state(state, 4),
            ViewState { page: 3, ..state }
        );
    }
}
