#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TokenKind {
    Command,
    Environment,
    Comment,
    Math,
    Brace,
    Text,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SyntaxToken {
    pub kind: TokenKind,
    pub start: usize,
    pub end: usize,
    pub line: usize,
}

pub fn tokenize(text: &str) -> Vec<SyntaxToken> {
    let bytes = text.as_bytes();
    let mut tokens = Vec::new();
    let mut index = 0;
    let mut line = 0;
    let mut math = false;

    while index < bytes.len() {
        match bytes[index] {
            b'\n' => {
                line += 1;
                index += 1;
            }
            b'%' => {
                let start = index;
                while index < bytes.len() && bytes[index] != b'\n' {
                    index += 1;
                }
                tokens.push(SyntaxToken {
                    kind: TokenKind::Comment,
                    start,
                    end: index,
                    line,
                });
            }
            b'\\' => {
                let start = index;
                index += 1;
                if index < bytes.len() && bytes[index].is_ascii_alphabetic() {
                    while index < bytes.len() && bytes[index].is_ascii_alphabetic() {
                        index += 1;
                    }
                    let command = &text[start + 1..index];
                    if matches!(command, "begin" | "end") {
                        let mut probe = index;
                        while probe < bytes.len() && bytes[probe].is_ascii_whitespace() {
                            probe += 1;
                        }
                        if probe < bytes.len() && bytes[probe] == b'{' {
                            probe += 1;
                            while probe < bytes.len() && bytes[probe] != b'}' {
                                probe += 1;
                            }
                            if probe < bytes.len() {
                                index = probe + 1;
                                tokens.push(SyntaxToken {
                                    kind: TokenKind::Environment,
                                    start,
                                    end: index,
                                    line,
                                });
                                continue;
                            }
                        }
                    }
                    tokens.push(SyntaxToken {
                        kind: TokenKind::Command,
                        start,
                        end: index,
                        line,
                    });
                } else if index < bytes.len() {
                    index += 1;
                    tokens.push(SyntaxToken {
                        kind: TokenKind::Text,
                        start,
                        end: index,
                        line,
                    });
                } else {
                    tokens.push(SyntaxToken {
                        kind: TokenKind::Text,
                        start,
                        end: index,
                        line,
                    });
                }
            }
            b'$' => {
                let start = index;
                let pair = bytes.get(index + 1) == Some(&b'$');
                index += if pair { 2 } else { 1 };
                math = pair || !math;
                tokens.push(SyntaxToken {
                    kind: TokenKind::Math,
                    start,
                    end: index,
                    line,
                });
            }
            b'{' | b'}' => {
                let start = index;
                index += 1;
                tokens.push(SyntaxToken {
                    kind: TokenKind::Brace,
                    start,
                    end: index,
                    line,
                });
            }
            _ => {
                let start = index;
                while index < bytes.len()
                    && !matches!(bytes[index], b'\n' | b'%' | b'\\' | b'$' | b'{' | b'}')
                {
                    index += 1;
                }
                tokens.push(SyntaxToken {
                    kind: TokenKind::Text,
                    start,
                    end: index,
                    line,
                });
            }
        }
    }
    tokens
}

pub fn matching_bracket(text: &str, offset: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let bracket = *bytes.get(offset)?;
    if !matches!(bracket, b'{' | b'}' | b'(' | b')' | b'[' | b']') {
        return None;
    }
    let (open, close) = match bracket {
        b'{' | b'}' => (b'{', b'}'),
        b'(' | b')' => (b'(', b')'),
        _ => (b'[', b']'),
    };
    if bracket == open {
        let mut depth = 0;
        let mut index = offset;
        while index < bytes.len() {
            match bytes[index] {
                b'\\' => {
                    index += 2;
                    continue;
                }
                b'%' => {
                    while index < bytes.len() && bytes[index] != b'\n' {
                        index += 1;
                    }
                }
                byte if byte == open => depth += 1,
                byte if byte == close => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(index);
                    }
                }
                _ => {}
            }
            index += 1;
        }
    } else {
        let mut depth = 0;
        let mut index = offset;
        loop {
            match bytes[index] {
                b'\\' => {
                    if index == 0 {
                        break;
                    }
                    index -= 1;
                    continue;
                }
                byte if byte == close => depth += 1,
                byte if byte == open => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(index);
                    }
                }
                _ => {}
            }
            if index == 0 {
                break;
            }
            index -= 1;
        }
    }
    None
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FoldRange {
    pub start_line: usize,
    pub end_line: usize,
    pub label: String,
}

pub fn fold_ranges(text: &str) -> Vec<FoldRange> {
    let mut stack: Vec<(usize, String)> = Vec::new();
    let mut folds = Vec::new();
    for token in tokenize(text) {
        if token.kind != TokenKind::Environment {
            continue;
        }
        let raw = &text[token.start..token.end];
        let is_begin = raw.starts_with("\\begin");
        let name = raw
            .split_once('{')
            .and_then(|(_, rest)| rest.split_once('}'))
            .map_or("", |(name, _)| name)
            .to_string();
        if is_begin {
            stack.push((token.line, name));
        } else if let Some((start_line, label)) = stack.pop() {
            if label == name {
                folds.push(FoldRange {
                    start_line,
                    end_line: token.line,
                    label,
                });
            } else {
                stack.push((start_line, label));
            }
        }
    }
    folds
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokenizes_commands_comments_math_and_environments() {
        let tokens = tokenize("\\begin{itemize}\n% note\n$x$\n\\alpha {b}");
        assert_eq!(tokens[0].kind, TokenKind::Environment);
        assert_eq!(tokens[1].kind, TokenKind::Comment);
        assert_eq!(tokens[2].kind, TokenKind::Math);
        assert_eq!(tokens[5].kind, TokenKind::Command);
        assert!(tokens.iter().any(|token| token.kind == TokenKind::Brace));
    }

    #[test]
    fn matches_nested_brackets() {
        let text = "\\frac{a{b}}{c}";
        assert_eq!(matching_bracket(text, 5), Some(10));
        assert_eq!(matching_bracket(text, 10), Some(5));
    }

    #[test]
    fn folds_matched_environments() {
        let text = "\\begin{figure}\nx\n\\begin{center}\ny\n\\end{center}\n\\end{figure}";
        assert_eq!(
            fold_ranges(text),
            vec![
                FoldRange {
                    start_line: 2,
                    end_line: 4,
                    label: "center".into()
                },
                FoldRange {
                    start_line: 0,
                    end_line: 5,
                    label: "figure".into()
                },
            ]
        );
    }
}
