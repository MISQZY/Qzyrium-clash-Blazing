use super::{err_json, ok_json};
use qzyrium_core::themes::palette::SemanticPalette;
use qzyrium_core::themes::{CustomThemePack, JsonPack, ThemeStore};

fn parse_and_validate_custom_theme(raw_json: &str) -> Result<CustomThemePack, String> {
    if raw_json.len() > CustomThemePack::MAX_BYTES {
        return Err(format!(
            "{} JSON exceeds {} size limit",
            CustomThemePack::KIND_LABEL,
            CustomThemePack::LIMIT_LABEL
        ));
    }
    let pack: CustomThemePack =
        serde_json::from_str(raw_json).map_err(|e| format!("Invalid theme JSON: {e}"))?;
    ThemeStore::validate(&pack).map_err(|e| e.to_string())?;
    Ok(pack)
}

/// Parses and validates a custom theme pack JSON using `qzyrium-core`'s single source of truth
/// (`ThemeStore::validate`), returning canonical normalized JSON (`mode`/`colors`) on success.
pub fn bridge_validate_custom_theme(raw_json: &str) -> Result<String, String> {
    let pack = parse_and_validate_custom_theme(raw_json)?;
    serde_json::to_string(&pack).map_err(|_| "Serialization failed".to_string())
}

/// Structured JSON wrapper around [`bridge_validate_custom_theme`] for JNI/FFI callers that
/// need the exact validation error message on failure.
pub fn bridge_validate_custom_theme_result(raw_json: &str) -> String {
    match parse_and_validate_custom_theme(raw_json) {
        Ok(pack) => match serde_json::to_value(&pack) {
            Ok(val) => ok_json("theme", val),
            Err(_) => err_json("Serialization failed"),
        },
        Err(err) => err_json(err),
    }
}

/// Returns the canonical sample custom theme pack template JSON from `qzyrium-core`.
pub fn bridge_sample_theme_template() -> String {
    ThemeStore::sample_template_json()
}

/// Resolves the semantic ARGB palette for `preference` (`"system"`, `"light"`, `"dark"`, or a
/// custom theme pack ID). An invalid or empty `custom_pack_json` safely falls back to no custom pack.
pub fn bridge_resolve_theme_palette(
    preference: &str,
    is_system_dark: bool,
    custom_pack_json: &str,
) -> String {
    let custom_pack = if custom_pack_json.trim().is_empty() {
        None
    } else {
        parse_and_validate_custom_theme(custom_pack_json).ok()
    };
    let packs = custom_pack.as_slice();
    let argb = SemanticPalette::resolve(preference.trim(), is_system_dark, packs).to_argb();
    match serde_json::to_value(argb) {
        Ok(val) => ok_json("palette", val),
        Err(_) => err_json("Serialization failed"),
    }
}
