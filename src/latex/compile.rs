use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CompileError {
    pub file: String,
    pub line: usize,
    pub message: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CompileResult {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
    pub pdf: Option<PathBuf>,
    pub errors: Vec<CompileError>,
}

pub fn compile(engine: &str, source: &Path, output_dir: &Path) -> std::io::Result<CompileResult> {
    let output = Command::new(engine)
        .arg("-interaction=nonstopmode")
        .arg("-halt-on-error")
        .arg("-file-line-error")
        .arg("-synctex=1")
        .arg(format!("-output-directory={}", output_dir.display()))
        .arg(source)
        .output()?;
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    let log_path = output_dir.join(format!(
        "{}.log",
        source.file_stem().unwrap_or_default().to_string_lossy()
    ));
    let log = std::fs::read_to_string(&log_path).unwrap_or_default();
    let name = format!(
        "{}.tex",
        source.file_stem().unwrap_or_default().to_string_lossy()
    );
    let pdf_path = output_dir.join(format!(
        "{}.pdf",
        source.file_stem().unwrap_or_default().to_string_lossy()
    ));
    Ok(CompileResult {
        success: output.status.success(),
        stdout,
        stderr,
        pdf: if pdf_path.is_file() {
            Some(pdf_path)
        } else {
            None
        },
        errors: parse_log(&log, &name),
    })
}

pub fn parse_log(log: &str, fallback_file: &str) -> Vec<CompileError> {
    let mut errors = Vec::new();
    let lines: Vec<&str> = log.lines().collect();
    for (index, line) in lines.iter().enumerate() {
        if let Some(error) = parse_file_line_error(line, fallback_file) {
            errors.push(error);
            continue;
        }
        if line.starts_with('!') && line.len() > 1 {
            let message = line[1..].trim().to_string();
            let line_number = lines
                .iter()
                .skip(index + 1)
                .take(8)
                .find_map(|next| {
                    next.strip_prefix("l.")
                        .and_then(|rest| rest.split_whitespace().next())
                })
                .and_then(|value| value.parse().ok())
                .unwrap_or(0);
            errors.push(CompileError {
                file: fallback_file.to_string(),
                line: line_number,
                message,
            });
        }
    }
    errors
}

fn parse_file_line_error(line: &str, fallback_file: &str) -> Option<CompileError> {
    let rest = line.strip_prefix("./").unwrap_or(line);
    let (file, rest) = rest.split_once(':')?;
    let (number, message) = rest.split_once(':')?;
    let line_number = number.parse().ok()?;
    Some(CompileError {
        file: if file.is_empty() {
            fallback_file.to_string()
        } else {
            file.to_string()
        },
        line: line_number,
        message: message.trim().to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_file_line_errors() {
        let log = "main.tex:12: Undefined control sequence.\n./chapter.tex:3: Missing $ inserted.";
        let errors = parse_log(log, "fallback.tex");
        assert_eq!(errors.len(), 2);
        assert_eq!(errors[0].file, "main.tex");
        assert_eq!(errors[0].line, 12);
        assert_eq!(errors[1].file, "chapter.tex");
        assert_eq!(errors[1].line, 3);
    }

    #[test]
    fn parses_bang_errors_with_line_hint() {
        let log = "! Undefined control sequence.\nl.42 \\foo\n";
        let errors = parse_log(log, "main.tex");
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].line, 42);
        assert_eq!(errors[0].message, "Undefined control sequence.");
    }

    #[test]
    fn ignores_regular_log_output() {
        assert!(parse_log("Output written on main.pdf (1 page).\n", "main.tex").is_empty());
    }
}
