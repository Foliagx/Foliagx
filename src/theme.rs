use std::fs;

use gpui::{Rgba, WindowBackgroundAppearance};

use crate::recent::config_dir;

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum Theme {
    #[default]
    Dark,
    Light,
    Sepia,
    Contrast,
}

impl Theme {
    pub fn cycle(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Sepia,
            Self::Sepia => Self::Contrast,
            Self::Contrast => Self::Dark,
        }
    }

    pub fn load() -> Self {
        match fs::read_to_string(config_dir().join("theme.txt"))
            .unwrap_or_default()
            .trim()
        {
            "light" => Self::Light,
            "sepia" => Self::Sepia,
            "contrast" => Self::Contrast,
            _ => Self::Dark,
        }
    }

    pub fn save(self) {
        let name = match self {
            Self::Dark => "dark",
            Self::Light => "light",
            Self::Sepia => "sepia",
            Self::Contrast => "contrast",
        };
        let _ = fs::write(config_dir().join("theme.txt"), name);
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Vibrancy {
    #[default]
    Opaque,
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

    pub fn load() -> Self {
        match fs::read_to_string(config_dir().join("vibrancy.txt"))
            .unwrap_or_default()
            .trim()
        {
            "blurred" => Self::Blurred,
            "mica" => Self::Mica,
            _ => Self::Opaque,
        }
    }

    pub fn save(self) {
        let name = match self {
            Self::Opaque => "opaque",
            Self::Blurred => "blurred",
            Self::Mica => "mica",
        };
        let _ = fs::write(config_dir().join("vibrancy.txt"), name);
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
                background: gpui::rgb(0x141416),
                panel: gpui::rgb(0x1b1b1e),
                surface: gpui::rgb(0x242428),
                text: gpui::rgb(0xf4f2ed),
                muted: gpui::rgb(0xa8a6a0),
                accent: gpui::rgb(0xb8a06a),
                border: gpui::rgba(0xffffff16),
                selection: gpui::rgba(0xb8a06a44),
                highlight: gpui::rgba(0xb8a06a55),
                hover_overlay: gpui::rgba(0xffffff14),
                active_overlay: gpui::rgba(0xffffff26),
            },
            Theme::Light => Self {
                background: gpui::rgb(0xfaf9f7),
                panel: gpui::rgb(0xffffff),
                surface: gpui::rgb(0xf1efe9),
                text: gpui::rgb(0x1c1b19),
                muted: gpui::rgb(0x6f6c65),
                accent: gpui::rgb(0x8a7440),
                border: gpui::rgba(0x00000014),
                selection: gpui::rgba(0x8a744033),
                highlight: gpui::rgba(0x8a744044),
                hover_overlay: gpui::rgba(0x0000000f),
                active_overlay: gpui::rgba(0x0000001f),
            },
            Theme::Sepia => Self {
                background: gpui::rgb(0xf7f1e6),
                panel: gpui::rgb(0xfdf9f0),
                surface: gpui::rgb(0xefe6d6),
                text: gpui::rgb(0x3b3228),
                muted: gpui::rgb(0x7d6f5d),
                accent: gpui::rgb(0x9a7c4a),
                border: gpui::rgba(0x5a46321f),
                selection: gpui::rgba(0x9a7c4a33),
                highlight: gpui::rgba(0x9a7c4a44),
                hover_overlay: gpui::rgba(0x5a463212),
                active_overlay: gpui::rgba(0x5a463224),
            },
            Theme::Contrast => Self {
                background: gpui::rgb(0x050505),
                panel: gpui::rgb(0x0d0d0d),
                surface: gpui::rgb(0x181818),
                text: gpui::rgb(0xffffff),
                muted: gpui::rgb(0xd6d6d6),
                accent: gpui::rgb(0xd8c189),
                border: gpui::rgba(0xffffff33),
                selection: gpui::rgba(0xd8c18944),
                highlight: gpui::rgba(0xd8c18966),
                hover_overlay: gpui::rgba(0xffffff1f),
                active_overlay: gpui::rgba(0xffffff38),
            },
        }
    }

    pub fn with_vibrancy(mut self, vibrancy: Vibrancy) -> Self {
        if vibrancy.is_translucent() {
            self.background.a = 0.72;
            self.panel.a = 0.85;
            self.surface.a = 0.88;
        }
        self
    }
}
