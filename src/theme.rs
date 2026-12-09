use std::fs;

use gpui::{Rgba, WindowBackgroundAppearance};

use crate::recent::config_dir;

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum Theme {
    #[default]
    Dark,
    Light,
    Contrast,
}

impl Theme {
    /// Continuous position of this theme on the light-to-dark scale, used as
    /// the fallback PDF filter value for settings without an explicit one.
    pub fn appearance(self) -> f32 {
        match self {
            Self::Light => 0.0,
            Self::Dark | Self::Contrast => 1.0,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
            Self::Contrast => "contrast",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "dark" => Some(Self::Dark),
            "light" => Some(Self::Light),
            "contrast" => Some(Self::Contrast),
            _ => None,
        }
    }

    pub fn from_legacy_file() -> Option<Self> {
        match fs::read_to_string(config_dir().join("theme.txt"))
            .unwrap_or_default()
            .trim()
        {
            "light" => Some(Self::Light),
            "contrast" => Some(Self::Contrast),
            "dark" => Some(Self::Dark),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Vibrancy {
    Opaque,
    /// Frosted glass. This is the shipped default; full transparency is
    /// deliberately not offered because chrome becomes unreadable.
    #[default]
    Blurred,
    Mica,
}

impl Vibrancy {
    pub fn cycle(self) -> Self {
        match self {
            Self::Opaque => Self::Blurred,
            Self::Blurred => Self::Mica,
            Self::Mica => Self::Opaque,
        }
    }

    pub fn is_translucent(self) -> bool {
        self != Self::Opaque
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Opaque => "opaque",
            Self::Blurred => "blurred",
            Self::Mica => "mica",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            // "transparent" predates the no-full-transparency rule; degrade it
            // to frosted glass instead of allowing an unreadable window.
            "transparent" | "blurred" => Some(Self::Blurred),
            "mica" => Some(Self::Mica),
            "opaque" => Some(Self::Opaque),
            _ => None,
        }
    }

    pub fn from_legacy_file() -> Option<Self> {
        match fs::read_to_string(config_dir().join("vibrancy.txt"))
            .unwrap_or_default()
            .trim()
        {
            "transparent" | "blurred" => Some(Self::Blurred),
            "mica" => Some(Self::Mica),
            "opaque" => Some(Self::Opaque),
            _ => None,
        }
    }
}

impl From<Vibrancy> for WindowBackgroundAppearance {
    fn from(value: Vibrancy) -> Self {
        match value {
            Vibrancy::Opaque => Self::Opaque,
            Vibrancy::Blurred => Self::Blurred,
            Vibrancy::Mica => Self::MicaBackdrop,
        }
    }
}

/// Parses a user-entered accent color: `#rgb`, `rgb`, `#rrggbb`, or
/// `rrggbb`. Whitespace and a leading `#` are ignored.
pub fn parse_hex(value: &str) -> Option<Rgba> {
    let hex = value.trim().trim_start_matches('#');
    let digit = |ch: char| ch.to_digit(16).map(|value| value as u8);
    let (r, g, b) = match hex.len() {
        3 => {
            let mut chars = hex.chars();
            let r = digit(chars.next()?)?;
            let g = digit(chars.next()?)?;
            let b = digit(chars.next()?)?;
            (r * 17, g * 17, b * 17)
        }
        6 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            (r, g, b)
        }
        _ => return None,
    };
    Some(gpui::rgb(((r as u32) << 16) | ((g as u32) << 8) | b as u32))
}

/// Formats an opaque palette color as `#rrggbb` for the settings entry.
pub fn hex(color: Rgba) -> String {
    let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!(
        "#{:02x}{:02x}{:02x}",
        channel(color.r),
        channel(color.g),
        channel(color.b)
    )
}

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub background: Rgba,
    pub panel: Rgba,
    pub surface: Rgba,
    pub text: Rgba,
    pub muted: Rgba,
    pub accent: Rgba,
    pub border: Rgba,
    pub selection: Rgba,
    pub highlight: Rgba,
    pub hover_overlay: Rgba,
    pub active_overlay: Rgba,
}

impl Palette {
    pub fn for_theme(theme: Theme) -> Self {
        match theme {
            Theme::Dark => Self {
                // Vercel/Geist dark palette: pure-black canvas, near-black
                // cards, white accent — the accent stays monochrome (white on
                // dark, black on light) for focus, selection, and active marks.
                background: gpui::rgb(0x000000),
                panel: gpui::rgb(0x000000),
                surface: gpui::rgb(0x0a0a0a),
                text: gpui::rgb(0xededed),
                muted: gpui::rgb(0xa1a1a1),
                accent: gpui::rgb(0xffffff),
                border: gpui::rgba(0x262626ff),
                selection: gpui::rgba(0xffffff24),
                highlight: gpui::rgba(0xffffff3d),
                hover_overlay: gpui::rgba(0xffffff0f),
                active_overlay: gpui::rgba(0xffffff1a),
            },
            Theme::Light => Self {
                background: gpui::rgb(0xffffff),
                panel: gpui::rgb(0xffffff),
                surface: gpui::rgb(0xfafafa),
                text: gpui::rgb(0x171717),
                muted: gpui::rgb(0x666666),
                accent: gpui::rgb(0x000000),
                border: gpui::rgba(0xeaeaeaff),
                selection: gpui::rgba(0x0000001a),
                highlight: gpui::rgba(0x0000002e),
                hover_overlay: gpui::rgba(0x0000000d),
                active_overlay: gpui::rgba(0x0000001a),
            },
            Theme::Contrast => Self {
                background: gpui::rgb(0x000000),
                panel: gpui::rgb(0x000000),
                surface: gpui::rgb(0x141414),
                text: gpui::rgb(0xffffff),
                muted: gpui::rgb(0xc4c4c4),
                accent: gpui::rgb(0xffffff),
                border: gpui::rgba(0x3b3b3bff),
                selection: gpui::rgba(0xffffff66),
                highlight: gpui::rgba(0xffffff80),
                hover_overlay: gpui::rgba(0xffffff1f),
                active_overlay: gpui::rgba(0xffffff38),
            },
        }
    }

    /// Whether the palette was built for a translucent window. Nested
    /// translucent fills stack their alpha on Windows and turn opaque, so
    /// region backgrounds must be skipped in this mode.
    pub fn is_translucent(self) -> bool {
        self.panel.a < 1.0
    }

    /// Panel color forced to full opacity for popovers and menus. Floating
    /// surfaces must stay readable over the document, even when the window
    /// itself uses a translucent material.
    pub fn opaque_panel(self) -> Rgba {
        let mut panel = self.panel;
        panel.a = 1.0;
        panel
    }

    /// Subtle accent wash for hovered controls so every highlight reads as
    /// the same configured color.
    pub fn hover_accent(self) -> Rgba {
        Rgba {
            a: 0.12,
            ..self.accent
        }
    }

    pub fn active_accent(self) -> Rgba {
        Rgba {
            a: 0.2,
            ..self.accent
        }
    }

    pub fn with_vibrancy(mut self, vibrancy: Vibrancy, opacity: f32) -> Self {
        if vibrancy.is_translucent() {
            let alpha = opacity.clamp(crate::settings::MIN_VIBRANCY_OPACITY, 1.0) * 0.62;
            self.background.a = alpha;
            self.panel.a = alpha;
            self.surface.a = (alpha + 0.12).min(1.0);
        }
        self
    }

    /// Overrides the highlight color from a user setting. Selection and
    /// search highlights are derived from it so progress bars, sliders,
    /// buttons, and marks all share one hue.
    pub fn with_accent(mut self, accent: Option<Rgba>) -> Self {
        let Some(accent) = accent else {
            return self;
        };
        self.accent = accent;
        self.selection = Rgba { a: 0.24, ..accent };
        self.highlight = Rgba { a: 0.32, ..accent };
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_short_and_long_hex() {
        assert_eq!(parse_hex("#d6b981"), Some(gpui::rgb(0xd6b981)));
        assert_eq!(parse_hex("d6b981"), Some(gpui::rgb(0xd6b981)));
        assert_eq!(parse_hex("#fff"), Some(gpui::rgb(0xffffff)));
        assert_eq!(parse_hex("#12"), None);
        assert_eq!(parse_hex("nope"), None);
    }

    #[test]
    fn hex_round_trips_accent() {
        let color = gpui::rgb(0xa8813f);
        assert_eq!(parse_hex(&hex(color)), Some(color));
    }

    #[test]
    fn accent_override_derives_selection() {
        let base = Palette::for_theme(Theme::Dark);
        let custom = gpui::rgb(0x3366ff);
        let palette = base.with_accent(Some(custom));
        assert_eq!(palette.accent, custom);
        assert!(palette.selection.a > 0.0 && palette.selection.a < 1.0);
        assert_eq!(palette.selection.r, custom.r);
    }

    #[test]
    fn dark_palette_matches_vercel_geist() {
        let palette = Palette::for_theme(Theme::Dark);
        assert_eq!(palette.background, gpui::rgb(0x000000));
        assert_eq!(palette.panel, gpui::rgb(0x000000));
        assert_eq!(palette.surface, gpui::rgb(0x0a0a0a));
        assert_eq!(palette.text, gpui::rgb(0xededed));
        assert_eq!(palette.muted, gpui::rgb(0xa1a1a1));
        assert_eq!(palette.accent, gpui::rgb(0xffffff));
        assert_eq!(palette.border, gpui::rgba(0x262626ff));
    }

    #[test]
    fn light_palette_matches_vercel_geist() {
        let palette = Palette::for_theme(Theme::Light);
        assert_eq!(palette.background, gpui::rgb(0xffffff));
        assert_eq!(palette.panel, gpui::rgb(0xffffff));
        assert_eq!(palette.surface, gpui::rgb(0xfafafa));
        assert_eq!(palette.text, gpui::rgb(0x171717));
        assert_eq!(palette.muted, gpui::rgb(0x666666));
        assert_eq!(palette.accent, gpui::rgb(0x000000));
        assert_eq!(palette.border, gpui::rgba(0xeaeaeaff));
    }
}
