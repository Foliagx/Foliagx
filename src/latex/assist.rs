use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Completion {
    pub label: String,
    pub snippet: String,
    pub detail: String,
}

const COMMANDS: [(&str, &str, &str); 8] = [
    ("section", "\\section{}", "Section heading"),
    ("subsection", "\\subsection{}", "Subsection heading"),
    ("textbf", "\\textbf{}", "Bold text"),
    ("emph", "\\emph{}", "Emphasised text"),
    ("frac", "\\frac{}{}", "Fraction"),
    ("begin", "\\begin{}\n\\end{}", "Environment"),
    ("cite", "\\cite{}", "Citation"),
    ("label", "\\label{}", "Cross-reference label"),
];

pub fn command_completions(prefix: &str) -> Vec<Completion> {
    let needle = prefix.trim_start_matches('\\').to_lowercase();
    COMMANDS
        .iter()
        .filter(|(name, _, _)| name.starts_with(&needle))
        .map(|(name, snippet, detail)| Completion {
            label: format!("\\{name}"),
            snippet: (*snippet).to_string(),
            detail: (*detail).to_string(),
        })
        .collect()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Symbol {
    pub latex: &'static str,
    pub label: &'static str,
}

const SYMBOLS: [Symbol; 10] = [
    Symbol {
        latex: "\\alpha",
        label: "alpha",
    },
    Symbol {
        latex: "\\beta",
        label: "beta",
    },
    Symbol {
        latex: "\\gamma",
        label: "gamma",
    },
    Symbol {
        latex: "\\delta",
        label: "delta",
    },
    Symbol {
        latex: "\\epsilon",
        label: "epsilon",
    },
    Symbol {
        latex: "\\infty",
        label: "infinity",
    },
    Symbol {
        latex: "\\sum",
        label: "sum",
    },
    Symbol {
        latex: "\\int",
        label: "integral",
    },
    Symbol {
        latex: "\\leq",
        label: "less or equal",
    },
    Symbol {
        latex: "\\geq",
        label: "greater or equal",
    },
];

pub fn symbols(query: &str) -> Vec<Symbol> {
    let needle = query.trim().to_lowercase();
    SYMBOLS
        .iter()
        .copied()
        .filter(|symbol| symbol.label.contains(&needle) || symbol.latex.contains(&needle))
        .collect()
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BibEntry {
    pub key: String,
    pub title: String,
    pub author: String,
    pub year: String,
}

impl BibEntry {
    pub fn preview(&self) -> String {
        let mut preview = self.title.clone();
        if !self.author.is_empty() {
            preview.push_str(" — ");
            preview.push_str(&self.author);
        }
        if !self.year.is_empty() {
            preview.push_str(" (");
            preview.push_str(&self.year);
            preview.push(')');
        }
        preview
    }
}

pub fn parse_bib(text: &str) -> Vec<BibEntry> {
    let mut entries = Vec::new();
    let bytes = text.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        let Some(relative) = text[index..].find('@') else {
            break;
        };
        index += relative + 1;
        let kind_end = text[index..]
            .find(|c: char| c.is_whitespace() || c == '{')
            .unwrap_or(text.len() - index);
        index += kind_end;
        while index < bytes.len() && bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        if index >= bytes.len() || bytes[index] != b'{' {
            continue;
        }
        index += 1;
        let body_start = index;
        let mut depth = 1;
        while index < bytes.len() && depth > 0 {
            match bytes[index] {
                b'{' => depth += 1,
                b'}' => depth -= 1,
                _ => {}
            }
            index += 1;
        }
        if depth != 0 {
            break;
        }
        let body = &text[body_start..index - 1];
        let Some(comma) = body.find(',') else {
            continue;
        };
        let key = body[..comma].trim().to_string();
        let fields = &body[comma + 1..];
        entries.push(BibEntry {
            key,
            title: field(fields, "title"),
            author: field(fields, "author"),
            year: field(fields, "year"),
        });
    }
    entries
}

fn field(body: &str, name: &str) -> String {
    let lowered = body.to_lowercase();
    let Some(position) = lowered.find(name) else {
        return String::new();
    };
    let rest = &body[position + name.len()..];
    let Some(equals) = rest.find('=') else {
        return String::new();
    };
    let rest = &rest[equals + 1..];
    let Some(open) = rest.find('{') else {
        return String::new();
    };
    let rest = &rest[open + 1..];
    let Some(close) = rest.find('}') else {
        return String::new();
    };
    rest[..close].trim().to_string()
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StructureNode {
    pub title: String,
    pub line: usize,
    pub level: usize,
    pub file: PathBuf,
    pub children: Vec<StructureNode>,
}

pub fn structure(text: &str, file: &Path) -> Vec<StructureNode> {
    let mut roots: Vec<StructureNode> = Vec::new();
    let mut stack: Vec<StructureNode> = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim_start().trim_start_matches('\\');
        let level = if trimmed.starts_with("chapter") {
            0
        } else if trimmed.starts_with("section") {
            1
        } else if trimmed.starts_with("subsection") {
            2
        } else if trimmed.starts_with("subsubsection") {
            3
        } else {
            continue;
        };
        let after = trimmed
            .split_once('{')
            .and_then(|(_, rest)| rest.split_once('}'));
        let title = after.map_or_else(|| trimmed.to_string(), |(title, _)| title.to_string());
        let node = StructureNode {
            title,
            line: index + 1,
            level,
            file: file.to_path_buf(),
            children: Vec::new(),
        };
        while stack.last().is_some_and(|parent| parent.level >= level) {
            let finished = stack.pop().unwrap();
            if let Some(parent) = stack.last_mut() {
                parent.children.push(finished);
            } else {
                roots.push(finished);
            }
        }
        stack.push(node);
    }
    while let Some(node) = stack.pop() {
        if let Some(parent) = stack.last_mut() {
            parent.children.push(node);
        } else {
            roots.push(node);
        }
    }
    roots
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completes_commands_by_prefix() {
        let completions = command_completions("\\sec");
        assert_eq!(completions.len(), 1);
        assert_eq!(completions[0].snippet, "\\section{}");
    }

    #[test]
    fn filters_math_symbols() {
        assert!(
            symbols("alpha")
                .iter()
                .any(|symbol| symbol.latex == "\\alpha")
        );
        assert!(symbols("zzz").is_empty());
    }

    #[test]
    fn parses_bib_entries() {
        let text = "@article{key2024, title={A Study}, author={A. Author}, year={2024}}";
        let entries = parse_bib(text);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].key, "key2024");
        assert_eq!(entries[0].preview(), "A Study — A. Author (2024)");
    }

    #[test]
    fn builds_structure_tree() {
        let text = "\\chapter{One}\n\\section{A}\n\\subsection{B}\n\\section{C}";
        let tree = structure(text, &PathBuf::from("main.tex"));
        assert_eq!(tree.len(), 1);
        assert_eq!(tree[0].title, "One");
        assert_eq!(tree[0].children.len(), 2);
        assert_eq!(tree[0].children[0].children[0].title, "B");
    }
}
