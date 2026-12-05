use std::path::{Component, Path, PathBuf};

use serde::Deserialize;
use thiserror::Error;

pub const API_VERSION: u32 = 1;
const CAPABILITIES: [&str; 2] = ["commands", "panels"];

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PluginCommand {
    pub id: String,
    pub title: String,
    pub keymap: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PluginPanel {
    pub id: String,
    pub title: String,
    pub category: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PluginManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub api_version: u32,
    #[serde(default)]
    pub entry: Option<String>,
    #[serde(default)]
    pub capabilities: Vec<String>,
    #[serde(default)]
    pub commands: Vec<PluginCommand>,
    #[serde(default)]
    pub panels: Vec<PluginPanel>,
}

impl PluginManifest {
    pub fn parse(text: &str) -> Result<Self, PluginError> {
        let manifest: Self = serde_json::from_str(text)
            .map_err(|err| PluginError::new("manifest", err.to_string()))?;
        manifest.validate()?;
        Ok(manifest)
    }

    pub fn validate(&self) -> Result<(), PluginError> {
        macro_rules! fail {
            ($($arg:tt)*) => {
                return Err(PluginError::new(&self.id, format!($($arg)*)))
            };
        }
        if !valid_id(&self.id) {
            fail!("id must use letters, digits, '-' or '_'");
        }
        if self.name.trim().is_empty() || self.version.trim().is_empty() {
            fail!("name and version must not be empty");
        }
        if self.api_version != API_VERSION {
            fail!(
                "unsupported api_version {}; expected {}",
                self.api_version,
                API_VERSION
            );
        }
        if let Some(entry) = &self.entry
            && !safe_relative_path(entry)
        {
            fail!("entry must be a relative path without '..'");
        }
        let mut seen = Vec::new();
        for capability in &self.capabilities {
            if !CAPABILITIES.contains(&capability.as_str()) {
                fail!("unknown capability {capability}");
            }
            if seen.contains(capability) {
                fail!("duplicate capability {capability}");
            }
            seen.push(capability.clone());
        }
        if !self.commands.is_empty() && !seen.iter().any(|capability| capability == "commands") {
            fail!("commands require the 'commands' capability");
        }
        if !self.panels.is_empty() && !seen.iter().any(|capability| capability == "panels") {
            fail!("panels require the 'panels' capability");
        }
        let mut ids = Vec::new();
        for command in &self.commands {
            if !valid_id(&command.id)
                || command.title.trim().is_empty()
                || command.keymap.trim().is_empty()
            {
                fail!("command id, title and keymap must be valid");
            }
            if ids.contains(&command.id) {
                fail!("duplicate command id {}", command.id);
            }
            ids.push(command.id.clone());
        }
        for panel in &self.panels {
            if !valid_id(&panel.id)
                || panel.title.trim().is_empty()
                || panel.category.trim().is_empty()
            {
                fail!("panel id, title and category must be valid");
            }
            if ids.contains(&panel.id) {
                fail!("duplicate contribution id {}", panel.id);
            }
            ids.push(panel.id.clone());
        }
        Ok(())
    }
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

fn safe_relative_path(path: &str) -> bool {
    let path = Path::new(path);
    !path.as_os_str().is_empty()
        && path.is_relative()
        && path
            .components()
            .all(|part| matches!(part, Component::Normal(_) | Component::CurDir))
}

#[derive(Clone, Debug, Error, PartialEq, Eq)]
#[error("{plugin}: {message}")]
pub struct PluginError {
    pub plugin: String,
    pub message: String,
}

impl PluginError {
    fn new(plugin: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            plugin: plugin.into(),
            message: message.into(),
        }
    }
}

#[derive(Debug, Default)]
pub struct PluginStore {
    plugins: Vec<PluginManifest>,
    errors: Vec<PluginError>,
}

impl PluginStore {
    pub fn load_directory(path: &Path) -> Self {
        let mut store = Self::default();
        let Ok(entries) = std::fs::read_dir(path) else {
            return store;
        };
        let mut paths: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path().join("plugin.json"))
            .filter(|manifest| manifest.is_file())
            .collect();
        paths.sort();
        for path in paths {
            match std::fs::read_to_string(&path) {
                Ok(text) => match PluginManifest::parse(&text) {
                    Ok(manifest) => {
                        if let Err(err) = store.register(manifest) {
                            store.errors.push(err);
                        }
                    }
                    Err(err) => store.errors.push(err),
                },
                Err(err) => store.errors.push(PluginError::new(
                    path.display().to_string(),
                    err.to_string(),
                )),
            }
        }
        store
    }

    pub fn register(&mut self, manifest: PluginManifest) -> Result<(), PluginError> {
        manifest.validate()?;
        if self.plugins.iter().any(|plugin| plugin.id == manifest.id) {
            return Err(PluginError::new(
                &manifest.id,
                "plugin id already registered",
            ));
        }
        self.plugins.push(manifest);
        Ok(())
    }

    pub fn plugins(&self) -> &[PluginManifest] {
        &self.plugins
    }

    pub fn errors(&self) -> &[PluginError] {
        &self.errors
    }

    pub fn len(&self) -> usize {
        self.plugins.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(id: &str) -> String {
        format!(
            r#"{{
              "id": "{id}",
              "name": "Example",
              "version": "1.0.0",
              "api_version": 1,
              "capabilities": ["commands", "panels"],
              "commands": [{{"id": "example.command", "title": "Example", "keymap": "ctrl-alt-e"}}],
              "panels": [{{"id": "example.panel", "title": "Example", "category": "about"}}]
            }}"#
        )
    }

    #[test]
    fn parses_valid_manifest() {
        let parsed = PluginManifest::parse(&manifest("example")).unwrap();
        assert_eq!(parsed.capabilities, vec!["commands", "panels"]);
        assert_eq!(parsed.commands[0].keymap, "ctrl-alt-e");
    }

    #[test]
    fn rejects_invalid_api_version_and_paths() {
        let bad_api = manifest("example").replace("\"api_version\": 1", "\"api_version\": 2");
        assert!(PluginManifest::parse(&bad_api).is_err());
        let traversal = manifest("example").replace(
            "\"name\": \"Example\"",
            "\"name\": \"Example\", \"entry\": \"../outside.js\"",
        );
        assert!(PluginManifest::parse(&traversal).is_err());
    }

    #[test]
    fn rejects_undeclared_and_duplicate_capabilities() {
        let undeclared = manifest("example").replace(
            "\"capabilities\": [\"commands\", \"panels\"]",
            "\"capabilities\": [\"commands\"]",
        );
        assert!(PluginManifest::parse(&undeclared).is_err());
        let duplicate = manifest("example").replace(
            "\"capabilities\": [\"commands\", \"panels\"]",
            "\"capabilities\": [\"commands\", \"commands\", \"panels\"]",
        );
        assert!(PluginManifest::parse(&duplicate).is_err());
    }

    #[test]
    fn store_deduplicates_ids() {
        let mut store = PluginStore::default();
        let parsed = PluginManifest::parse(&manifest("example")).unwrap();
        assert!(store.register(parsed.clone()).is_ok());
        assert!(store.register(parsed).is_err());
        assert_eq!(store.len(), 1);
    }

    #[test]
    fn load_directory_reports_bad_manifest() {
        let root = std::env::temp_dir().join(format!("swiftleaf-plugins-{}", std::process::id()));
        let good = root.join("good");
        let bad = root.join("bad");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&good).unwrap();
        std::fs::create_dir_all(&bad).unwrap();
        std::fs::write(good.join("plugin.json"), manifest("good")).unwrap();
        std::fs::write(bad.join("plugin.json"), "{").unwrap();
        let store = PluginStore::load_directory(&root);
        assert_eq!(store.len(), 1);
        assert_eq!(store.errors().len(), 1);
        let _ = std::fs::remove_dir_all(&root);
    }
}
