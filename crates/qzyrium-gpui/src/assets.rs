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

pub fn clear_dynamic_assets() {
    if let Some(map) = DYNAMIC_SVGS.get() {
        if let Ok(mut guard) = map.write() {
            guard.clear();
            guard.shrink_to_fit();
        }
    }
}

#[derive(RustEmbed)]
#[folder = "assets"]
pub struct EmbeddedAssets;

/// Flag glyphs must work on Windows even before a proxy is available.
pub fn bundled_flag(emoji: &str) -> Option<&'static str> {
    static FLAGS: std::sync::LazyLock<HashMap<String, String>> = std::sync::LazyLock::new(|| {
        EmbeddedAssets::iter().filter_map(|path| {
            let id = path.strip_prefix("flags/")?.strip_suffix(".svg")?.to_owned();
            Some((id, path.into_owned()))
        }).collect()
    });
    if !matches!(emoji.chars().next(), Some('\u{1f1e6}'..='\u{1f1ff}' | '\u{1f3f3}' | '\u{1f3f4}')) {
        return None;
    }
    FLAGS.get(&qzyrium_core::converter::emoji_hex_id(emoji)).map(String::as_str)
}

/// Combined asset source serving dynamic SVGs, Qzyrium's embedded assets (fonts, brand SVG, locales),
/// with fallback to `gpui_kit_assets::AllAssets` for all Lucide icons.
pub struct QzyriumAssets;

impl AssetSource for QzyriumAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path.is_empty() {
            return Ok(None);
        }
        // GPUI's SvgRenderer probes two Zed-specific bundled font paths on first SVG text render.
        // We use Windows system fonts + Science Gothic, so return empty bytes to silence unused-font WARNs.
        if matches!(
            path,
            "fonts/ibm-plex-sans/IBMPlexSans-Regular.ttf" | "fonts/lilex/Lilex-Regular.ttf"
        ) {
            return Ok(Some(Cow::Borrowed(&[])));
        }
        if let Some(map) = DYNAMIC_SVGS.get() {
            if let Ok(guard) = map.read() {
                if let Some(bytes) = guard.get(path) {
                    return Ok(Some(Cow::Owned(bytes.clone())));
                }
            }
        }
        // Compatibility aliases for gpui-component built-in icon names so they also resolve to
        // our embedded Android Material Rounded icons before falling back to gpui-kit-assets.
        let mapped = match path {
            "icons/alt/search.svg" => "icons/search.svg",
            "icons/replacement.svg" => "icons/replace.svg",
            "icons/trash-2.svg" => "icons/trash.svg",
            _ => path,
        };
        if let Some(file) = EmbeddedAssets::get(mapped) {
            return Ok(Some(file.data));
        }
        if let Ok(Some(data)) = gpui_kit_assets::AllAssets.load(mapped) {
            // base.css sets a 1.5-unit stroke on Lucide icons at a 24-unit viewBox.
            if mapped.starts_with("icons/") && mapped.ends_with(".svg") {
                if let Ok(svg) = std::str::from_utf8(&data) {
                    if svg.contains(r#"stroke-width="2""#) {
                        return Ok(Some(Cow::Owned(
                            svg.replacen(r#"stroke-width="2""#, r#"stroke-width="1.5""#, 1)
                                .into_bytes(),
                        )));
                    }
                }
            }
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

#[test]
fn flag_assets_are_available_offline() {
    for code in ["DE", "NL", "RU", "US", "JP", "EU", "UN"] {
        let flag = qzyrium_core::converter::country_flag(code).unwrap();
        let path = bundled_flag(&flag).unwrap();
        assert!(QzyriumAssets.load(path).unwrap().unwrap().starts_with(b"<svg"));
    }
    assert!(bundled_flag("\u{1f1e6}").is_none());
}

#[test]
fn android_material_rounded_icons_are_embedded() {
    for path in [
        "icons/zap.svg",
        "icons/search.svg",
        "icons/alt/search.svg",
        "icons/trash-2.svg",
        "icons/replacement.svg",
        "icons/globe.svg",
        "icons/chevron-down.svg",
        "icons/chevron-right.svg",
        "icons/chevrons-up-down.svg",
        "icons/chevrons-down-up.svg",
        "icons/arrow-up-down.svg",
        "icons/refresh-cw.svg",
        "icons/loader-circle.svg",
        "icons/tabler/home.svg",
        "icons/tabler/server-2.svg",
    ] {
        let bytes = QzyriumAssets
            .load(path)
            .unwrap_or_else(|e| panic!("failed to load {path}: {e}"))
            .unwrap_or_else(|| panic!("missing icon {path}"));
        let text = std::str::from_utf8(&bytes).expect("icon SVG must be UTF-8");
        assert!(text.starts_with("<svg"), "{path} must start with <svg");
        assert!(text.contains("<path"), "{path} must contain SVG path data");
    }
}
