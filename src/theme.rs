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
    pub fn cycle(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Contrast,
            Self::Contrast => Self::Dark,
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
    #[default]
    Opaque,
    Transparent,
    Blurred,
    Mica,
}

impl Vibrancy {
    pub fn cycle(self) -> Self {
        match self {
            Self::Opaque => Self::Transparent,
            Self::Transparent => Self::Blurred,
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
            Self::Transparent => "transparent",
            Self::Blurred => "blurred",
            Self::Mica => "mica",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "transparent" => Some(Self::Transparent),
            "blurred" => Some(Self::Blurred),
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
            "transparent" => Some(Self::Transparent),
            "blurred" => Some(Self::Blurred),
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
            Vibrancy::Transparent => Self::Transparent,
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
                background: gpui::rgb(0x101113),
                panel: gpui::rgb(0x17191c),
                surface: gpui::rgb(0x1f2226),
                text: gpui::rgb(0xe8eaed),
                muted: gpui::rgb(0x9aa0a8),
                accent: gpui::rgb(0xb6bcc6),
                border: gpui::rgba(0xffffff16),
                selection: gpui::rgba(0xb6bcc62e),
                highlight: gpui::rgba(0xd7d7d78c),
                hover_overlay: gpui::rgba(0xffffff14),
                active_overlay: gpui::rgba(0xffffff26),
            },
            Theme::Light => Self {
                background: gpui::rgb(0xf5f5f6),
                panel: gpui::rgb(0xffffff),
                surface: gpui::rgb(0xe9e9eb),
                text: gpui::rgb(0x17181a),
                muted: gpui::rgb(0x6a6f75),
                accent: gpui::rgb(0x7a8088),
                border: gpui::rgba(0x00000014),
                selection: gpui::rgba(0x7a808833),
                highlight: gpui::rgba(0x74797e66),
                hover_overlay: gpui::rgba(0x0000000f),
                active_overlay: gpui::rgba(0x0000001f),
            },
            Theme::Contrast => Self {
                background: gpui::rgb(0x050505),
                panel: gpui::rgb(0x0d0d0d),
                surface: gpui::rgb(0x181818),
                text: gpui::rgb(0xffffff),
                muted: gpui::rgb(0xd6d6d6),
                accent: gpui::rgb(0xc0c5cc),
                border: gpui::rgba(0xffffff33),
                selection: gpui::rgba(0xc0c5cc55),
                highlight: gpui::rgba(0xd7d7d780),
                hover_overlay: gpui::rgba(0xffffff1f),
                active_overlay: gpui::rgba(0xffffff38),
            },
        }
    }

    pub fn with_vibrancy(mut self, vibrancy: Vibrancy, opacity: f32) -> Self {
        if vibrancy.is_translucent() {
            let alpha = opacity.clamp(0.1, 1.0) * 0.62;
            self.background.a = alpha;
            self.panel.a = alpha;
            self.surface.a = (alpha + 0.12).min(1.0);
        }
        self
    }
}
