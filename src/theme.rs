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

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub background: Rgba,
    pub panel: Rgba,
    pub surface: Rgba,
    pub text: Rgba,
    pub muted: Rgba,
    pub accent: Rgba,
    pub selected: Rgba,
    pub on_selected: Rgba,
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
                // Graphite glass: warm off-white type, champagne only for
                // focus, selection, and active marks.
                background: gpui::rgb(0x121316),
                panel: gpui::rgb(0x1a1b1f),
                surface: gpui::rgb(0x232429),
                text: gpui::rgb(0xf5f4f1),
                muted: gpui::rgb(0xa3a29d),
                accent: gpui::rgb(0xd6b981),
                selected: gpui::rgb(0x000000),
                on_selected: gpui::rgb(0xffffff),
                border: gpui::rgba(0xffffff14),
                selection: gpui::rgba(0xd6b98133),
                highlight: gpui::rgba(0xe8dcc04d),
                hover_overlay: gpui::rgba(0xffffff10),
                active_overlay: gpui::rgba(0xffffff1f),
            },
            Theme::Light => Self {
                background: gpui::rgb(0xf6f4f0),
                panel: gpui::rgb(0xfcfbf9),
                surface: gpui::rgb(0xefece5),
                text: gpui::rgb(0x1b1a17),
                muted: gpui::rgb(0x6f6c64),
                accent: gpui::rgb(0xa8813f),
                selected: gpui::rgb(0x000000),
                on_selected: gpui::rgb(0xffffff),
                border: gpui::rgba(0x00000014),
                selection: gpui::rgba(0xa8813f2e),
                highlight: gpui::rgba(0x6e6a5f59),
                hover_overlay: gpui::rgba(0x0000000d),
                active_overlay: gpui::rgba(0x0000001a),
            },
            Theme::Contrast => Self {
                background: gpui::rgb(0x060605),
                panel: gpui::rgb(0x0e0e0c),
                surface: gpui::rgb(0x1a1916),
                text: gpui::rgb(0xffffff),
                muted: gpui::rgb(0xded9cc),
                accent: gpui::rgb(0xe5c68a),
                selected: gpui::rgb(0x000000),
                on_selected: gpui::rgb(0xffffff),
                border: gpui::rgba(0xffffff3b),
                selection: gpui::rgba(0xe5c68a66),
                highlight: gpui::rgba(0xf2e7d180),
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

    pub fn with_vibrancy(mut self, vibrancy: Vibrancy, opacity: f32) -> Self {
        if vibrancy.is_translucent() {
            let alpha = opacity.clamp(crate::settings::MIN_VIBRANCY_OPACITY, 1.0) * 0.62;
            self.background.a = alpha;
            self.panel.a = alpha;
            self.surface.a = (alpha + 0.12).min(1.0);
        }
        self
    }
}
