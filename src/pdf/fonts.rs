use std::sync::Arc;

use rust_embed::RustEmbed;
use serde_json::Value;

use hayro::hayro_interpret::font::FontData;

use crate::recent::config_dir;

#[derive(RustEmbed)]
#[folder = "assets/fonts/"]
struct EmbeddedFonts;

pub(crate) fn font_for_family(family: &str) -> Option<FontData> {
    let file = match family {
        "plex-sans" => "IBMPlexSans-Regular.ttf",
        "plex-serif" => "IBMPlexSerif-Regular.ttf",
        "jetbrains-mono" => "JetBrainsMono-Regular.ttf",
        _ => return None,
    };
    let bytes = EmbeddedFonts::get(file)?.data.into_owned();
    Some(Arc::new(bytes))
}

pub(crate) fn settings_font() -> Option<FontData> {
    let text = std::fs::read_to_string(config_dir().join("settings.json")).ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    let family = value.get("font_family")?.as_str()?;
    font_for_family(family)
}
