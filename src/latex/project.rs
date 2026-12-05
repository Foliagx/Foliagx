use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectGraph {
    pub root: PathBuf,
    pub files: Vec<PathBuf>,
    pub edges: Vec<(PathBuf, PathBuf)>,
    pub missing: Vec<PathBuf>,
    pub cycles: Vec<PathBuf>,
}

pub fn discover(root: &Path) -> std::io::Result<ProjectGraph> {
    let root = normalize(root);
    let mut graph = ProjectGraph {
        root: root.clone(),
        files: Vec::new(),
        edges: Vec::new(),
        missing: Vec::new(),
        cycles: Vec::new(),
    };
    let mut visited = HashSet::new();
    let mut active = Vec::new();
    visit(&root, &mut graph, &mut visited, &mut active)?;
    graph.files.sort();
    graph.edges.sort();
    Ok(graph)
}

fn visit(
    path: &Path,
    graph: &mut ProjectGraph,
    visited: &mut HashSet<PathBuf>,
    active: &mut Vec<PathBuf>,
) -> std::io::Result<()> {
    if !visited.insert(path.to_path_buf()) {
        return Ok(());
    }
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            if !graph.missing.contains(&path.to_path_buf()) {
                graph.missing.push(path.to_path_buf());
            }
            return Ok(());
        }
        Err(err) => return Err(err),
    };
    graph.files.push(path.to_path_buf());
    active.push(path.to_path_buf());
    for include in includes(&text) {
        let child = normalize(&resolve(path, &include));
        if child == path || active.contains(&child) {
            if !graph.cycles.contains(&child) {
                graph.cycles.push(child);
            }
            continue;
        }
        if !graph
            .edges
            .iter()
            .any(|(from, to)| from == path && *to == child)
        {
            graph.edges.push((path.to_path_buf(), child.clone()));
        }
        if !visited.contains(&child) {
            visit(&child, graph, visited, active)?;
        }
    }
    active.pop();
    Ok(())
}

pub fn includes(text: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let mut result = Vec::new();
    let mut index = 0;
    while index + 7 <= bytes.len() {
        if &bytes[index..index + 6] == b"\\input"
            || &bytes[index..index + 8.min(bytes.len() - index)] == b"\\include"
        {
            let mut probe = index + 1;
            while probe < bytes.len() && bytes[probe].is_ascii_alphabetic() {
                probe += 1;
            }
            while probe < bytes.len() && bytes[probe].is_ascii_whitespace() {
                probe += 1;
            }
            if probe < bytes.len() && bytes[probe] == b'{' {
                probe += 1;
                let start = probe;
                while probe < bytes.len() && bytes[probe] != b'}' {
                    probe += 1;
                }
                if probe < bytes.len() {
                    let name = text[start..probe].trim().to_string();
                    if !name.is_empty() {
                        result.push(name);
                    }
                    index = probe + 1;
                    continue;
                }
            }
        }
        index += 1;
    }
    result
}

fn resolve(parent: &Path, include: &str) -> PathBuf {
    let path = Path::new(include);
    let path = if path.extension().is_none() {
        path.with_extension("tex")
    } else {
        path.to_path_buf()
    };
    if path.is_absolute() {
        normalize(&path)
    } else {
        normalize(&parent.parent().unwrap_or(Path::new(".")).join(path))
    }
}

fn normalize(path: &Path) -> PathBuf {
    let mut result = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::ParentDir => {
                result.pop();
            }
            std::path::Component::CurDir => {}
            other => result.push(other.as_os_str()),
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_input_and_include() {
        assert_eq!(
            includes("\\input{a}\n\\include{b.tex}\n\\input missing"),
            vec!["a".to_string(), "b.tex".to_string()]
        );
    }

    #[test]
    fn resolves_relative_paths() {
        let root = Path::new("doc/main.tex");
        assert_eq!(resolve(root, "chapter"), PathBuf::from("doc/chapter.tex"));
        assert_eq!(
            resolve(root, "../shared/preamble.tex"),
            PathBuf::from("shared/preamble.tex")
        );
    }

    #[test]
    fn discovers_graph_and_cycles() {
        let root = std::env::temp_dir().join(format!("swiftleaf-tex-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("main.tex"), "\\input{one}\n\\input{missing}").unwrap();
        std::fs::write(root.join("one.tex"), "\\include{main}").unwrap();
        let graph = discover(&root.join("main.tex")).unwrap();
        assert_eq!(graph.files.len(), 2);
        assert_eq!(graph.edges.len(), 2);
        assert_eq!(graph.missing.len(), 1);
        assert!(!graph.cycles.is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }
}
