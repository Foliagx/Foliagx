use std::sync::{Arc, OnceLock, RwLock};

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

type CachedFont = (Option<String>, Option<FontData>);

/// Parsed fallback font settings. Rendering reads this per page, so the file
/// is parsed once and only re-read after the settings change.
static FONT_CACHE: OnceLock<RwLock<Option<CachedFont>>> = OnceLock::new();

fn cache() -> &'static RwLock<Option<CachedFont>> {
    FONT_CACHE.get_or_init(|| RwLock::new(None))
}

pub(crate) fn settings_font() -> CachedFont {
    let cached = cache().read().expect("font cache lock").clone();
    if let Some(cached) = cached {
        return cached;
    }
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
    *cache().write().expect("font cache lock") = Some((family.clone(), font.clone()));
    (family, font)
}

/// Drops the cached settings so the next render picks up a new font family.
pub(crate) fn invalidate_settings_font() {
    *cache().write().expect("font cache lock") = None;
}
