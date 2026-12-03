use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};
use rust_embed::RustEmbed;

#[derive(RustEmbed)]
#[folder = "assets/"]
struct EmbeddedAssets;

pub fn embedded_font_files() -> Vec<Cow<'static, [u8]>> {
    EmbeddedAssets::iter()
        .filter(|path| path.starts_with("fonts/") && path.ends_with(".ttf"))
        .filter_map(|path| {
            EmbeddedAssets::get(&path).map(|file| Cow::Owned(file.data.into_owned()))
        })
        .collect()
}

pub struct IconAssets;

impl AssetSource for IconAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(EmbeddedAssets::get(path).map(|file| Cow::Owned(file.data.into_owned())))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let prefix = if path.is_empty() || path == "." {
            String::new()
        } else {
            format!("{path}/")
        };
        Ok(EmbeddedAssets::iter()
            .filter(|name| name.starts_with(&prefix))
            .map(SharedString::from)
            .collect())
    }
}
