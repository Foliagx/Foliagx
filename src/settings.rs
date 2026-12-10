use std::fs;

use serde::{Deserialize, Serialize};

use crate::recent::config_dir;

pub const MIN_FONT_SIZE: f32 = 12.0;
pub const MAX_FONT_SIZE: f32 = 18.0;

/// Floor for the window-opacity slider. Fully transparent windows make the
/// chrome unreadable, so the floor keeps at least a solid frosted panel.
pub const MIN_VIBRANCY_OPACITY: f32 = 0.35;
pub const MAX_VIBRANCY_OPACITY: f32 = 1.0;

pub const MIN_THUMBNAIL_WIDTH: f32 = 160.0;
pub const MAX_THUMBNAIL_WIDTH: f32 = 320.0;

pub const MIN_INFO_WIDTH: f32 = 220.0;
pub const MAX_INFO_WIDTH: f32 = 520.0;

pub const FONT_SYSTEM: &str = "system";
pub const FONT_PLEX_SANS: &str = "plex-sans";
pub const FONT_PLEX_SERIF: &str = "plex-serif";
pub const FONT_JETBRAINS_MONO: &str = "jetbrains-mono";

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct Settings {
    pub theme: String,
    pub vibrancy: String,
    pub vibrancy_opacity: f32,
    /// Continuous PDF content filter (0.0 = original colors, 1.0 = inverted)
    /// driven by the top-bar bar, like a CSS `filter: invert(x%)` on the
    /// pages. Independent of the UI `theme`.
    pub appearance: Option<f32>,
    pub font_family: String,
    pub font_size: f32,
    /// Optional `#rrggbb` override for the highlight color. Empty means the
    /// theme's built-in accent.
    pub accent: Option<String>,
    pub progress_bar: bool,
    pub animations: bool,
    pub show_toolbar: bool,
    pub thumbnail_width: f32,
    pub info_width: f32,
    pub restore_last_document: bool,
    pub last_document: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: "dark".to_string(),
            vibrancy: "blurred".to_string(),
            vibrancy_opacity: MIN_VIBRANCY_OPACITY,
            appearance: None,
            font_family: FONT_SYSTEM.to_string(),
            font_size: 16.0,
            accent: None,
            progress_bar: true,
            animations: true,
            show_toolbar: true,
            thumbnail_width: 200.0,
            info_width: 300.0,
            restore_last_document: false,
            last_document: None,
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

    pub fn serialize(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    pub fn font_size(&self) -> f32 {
        self.font_size.clamp(MIN_FONT_SIZE, MAX_FONT_SIZE)
    }

    pub fn vibrancy_opacity(&self) -> f32 {
        self.vibrancy_opacity
            .clamp(MIN_VIBRANCY_OPACITY, MAX_VIBRANCY_OPACITY)
    }

    /// Continuous appearance position; falls back to the discrete theme for
    /// settings written before the appearance bar existed.
    pub fn appearance(&self) -> f32 {
        self.appearance.unwrap_or_else(|| {
            crate::theme::Theme::from_id(&self.theme)
                .map(|t| t.appearance())
                .unwrap_or(1.0)
        })
    }

    pub fn thumbnail_width(&self) -> f32 {
        self.thumbnail_width
            .clamp(MIN_THUMBNAIL_WIDTH, MAX_THUMBNAIL_WIDTH)
    }

    pub fn info_width(&self) -> f32 {
        self.info_width.clamp(MIN_INFO_WIDTH, MAX_INFO_WIDTH)
    }

    pub fn accent_color(&self) -> Option<gpui::Rgba> {
        self.accent.as_deref().and_then(crate::theme::parse_hex)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn animations_default_on_and_survive_round_trip() {
        let default = Settings::default();
        assert!(default.animations);
        let restored: Settings = serde_json::from_str(&default.serialize()).unwrap();
        assert!(restored.animations);
    }

    #[test]
    fn legacy_settings_without_animations_use_default() {
        let settings: Settings = serde_json::from_str(r#"{"theme":"dark"}"#).unwrap();
        assert!(settings.animations);
        assert!(settings.show_toolbar);
        assert_eq!(settings.vibrancy, "blurred");
        assert_eq!(settings.vibrancy_opacity(), MIN_VIBRANCY_OPACITY);
    }

    #[test]
    fn toolbar_visibility_survives_round_trip() {
        let settings = Settings {
            show_toolbar: false,
            ..Settings::default()
        };
        let restored: Settings = serde_json::from_str(&settings.serialize()).unwrap();
        assert!(!restored.show_toolbar);
    }
}
