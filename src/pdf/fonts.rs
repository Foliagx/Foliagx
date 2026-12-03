use std::sync::Arc;

use rust_embed::RustEmbed;
use serde_json::Value;

pub(crate) use hayro::hayro_interpret::font::FontData;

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

pub(crate) fn settings_font() -> (Option<String>, Option<FontData>) {
    let family = std::fs::read_to_string(config_dir().join("settings.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|value| {
            value
                .get("font_family")
                .and_then(Value::as_str)
                .map(str::to_string)
        });
    let font = family.as_deref().and_then(font_for_family);
    (family, font)
}
