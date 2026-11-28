use anyhow::anyhow;
use gpui::{App, AssetSource, Result, SharedString};
use rust_embed::RustEmbed;
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

static DYNAMIC_SVGS: OnceLock<RwLock<HashMap<String, Vec<u8>>>> = OnceLock::new();

pub fn register_dynamic_asset(path: String, bytes: Vec<u8>) {
    let map = DYNAMIC_SVGS.get_or_init(|| RwLock::new(HashMap::new()));
    if let Ok(mut guard) = map.write() {
        guard.insert(path, bytes);
    }
}

#[derive(RustEmbed)]
#[folder = "assets"]
pub struct EmbeddedAssets;

/// Combined asset source serving dynamic SVGs, Qzyrium's embedded assets (fonts, brand SVG, locales),
/// with fallback to `gpui_kit_assets::AllAssets` for all Lucide icons.
pub struct QzyriumAssets;

impl AssetSource for QzyriumAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path.is_empty() {
            return Ok(None);
        }
        if let Some(map) = DYNAMIC_SVGS.get() {
            if let Ok(guard) = map.read() {
                if let Some(bytes) = guard.get(path) {
                    return Ok(Some(Cow::Owned(bytes.clone())));
                }
            }
        }
        if let Some(file) = EmbeddedAssets::get(path) {
            return Ok(Some(file.data));
        }
        if let Ok(Some(data)) = gpui_kit_assets::AllAssets.load(path) {
            return Ok(Some(data));
        }
        Err(anyhow!("could not find asset at path \"{}\"", path))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut items: Vec<SharedString> = EmbeddedAssets::iter()
            .filter_map(|name| name.starts_with(path).then(|| name.into()))
            .collect();
        if let Ok(kit_items) = gpui_kit_assets::AllAssets.list(path) {
            items.extend(kit_items);
        }
        Ok(items)
    }
}

/// Register embedded fonts (Science Gothic) into GPUI's TextSystem.
pub fn register_fonts(cx: &mut App) {
    let mut fonts = Vec::new();
    for path in EmbeddedAssets::iter() {
        if path.starts_with("fonts/") && (path.ends_with(".ttf") || path.ends_with(".otf")) {
            if let Some(file) = EmbeddedAssets::get(&path) {
                fonts.push(file.data);
            }
        }
    }
    if !fonts.is_empty() {
        if let Err(err) = cx.text_system().add_fonts(fonts) {
            tracing::warn!("Failed to register embedded fonts: {:?}", err);
        }
    }
}
