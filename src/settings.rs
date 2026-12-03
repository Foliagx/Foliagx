use std::fs;

use serde::{Deserialize, Serialize};

use crate::recent::config_dir;

pub const MIN_FONT_SIZE: f32 = 12.0;
pub const MAX_FONT_SIZE: f32 = 18.0;

pub const FONT_SYSTEM: &str = "system";
pub const FONT_PLEX_SANS: &str = "plex-sans";
pub const FONT_PLEX_SERIF: &str = "plex-serif";
pub const FONT_JETBRAINS_MONO: &str = "jetbrains-mono";

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct Settings {
    pub theme: String,
    pub vibrancy: String,
    pub font_family: String,
    pub font_size: f32,
    pub progress_bar: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: "dark".to_string(),
            vibrancy: "opaque".to_string(),
            font_family: FONT_SYSTEM.to_string(),
            font_size: 16.0,
            progress_bar: true,
        }
    }
}

impl Settings {
    pub fn load() -> Self {
        let path = config_dir().join("settings.json");
        if let Ok(text) = fs::read_to_string(&path)
            && let Ok(settings) = serde_json::from_str::<Settings>(&text)
        {
            return settings;
        }
        let mut settings = Self::default();
        if let Some(theme) = crate::theme::Theme::from_legacy_file() {
            settings.theme = theme.id().to_string();
        }
        if let Some(vibrancy) = crate::theme::Vibrancy::from_legacy_file() {
            settings.vibrancy = vibrancy.id().to_string();
        }
        settings.save();
        settings
    }

    pub fn save(&self) {
        if let Ok(text) = serde_json::to_string_pretty(self) {
            let _ = fs::write(config_dir().join("settings.json"), text);
        }
    }

    pub fn font_size(&self) -> f32 {
        self.font_size.clamp(MIN_FONT_SIZE, MAX_FONT_SIZE)
    }

    pub fn font_family_name(&self) -> Option<&'static str> {
        match self.font_family.as_str() {
            FONT_PLEX_SANS => Some("IBM Plex Sans"),
            FONT_PLEX_SERIF => Some("IBM Plex Serif"),
            FONT_JETBRAINS_MONO => Some("JetBrains Mono"),
            _ => None,
        }
    }
}
