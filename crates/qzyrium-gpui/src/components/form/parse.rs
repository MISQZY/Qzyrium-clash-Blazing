use crate::i18n::ActiveI18n;
use crate::state::{AppState, ToastKind};
use gpui::{App, Entity};
use gpui_component::input::InputState;

fn push_invalid_numeric_toast(field_label: &str, state: &Entity<AppState>, cx: &mut App) {
    let msg = cx.t_args(
        "networksettings",
        "invalidNumericOption",
        &[("field", field_label)],
    );
    state.update(cx, |s, cx| s.push_toast(msg, ToastKind::Error, cx));
}

/// Parse a required `u64` from an `InputState`, clamping to `[min, max]`.
/// On invalid input, pushes a localized error toast and returns `None`.
pub fn parse_u64_field(
    input: &Entity<InputState>,
    min: u64,
    max: u64,
    field_label: &str,
    state: &Entity<AppState>,
    cx: &mut App,
) -> Option<u64> {
    let raw = input.read(cx).value().trim().to_string();
    let Ok(parsed) = raw.parse::<u64>() else {
        push_invalid_numeric_toast(field_label, state, cx);
        return None;
    };
    Some(parsed.clamp(min, max))
}

/// Parse an optional `u64` from an `InputState`: empty returns `Some(None)`,
/// valid returns `Some(Some(value))`, and invalid pushes a localized error toast and returns `None`.
pub fn parse_optional_u64_field(
    input: &Entity<InputState>,
    field_label: &str,
    state: &Entity<AppState>,
    cx: &mut App,
) -> Option<Option<u64>> {
    let raw = input.read(cx).value().trim().to_string();
    if raw.is_empty() {
        return Some(None);
    }
    let Ok(parsed) = raw.parse::<u64>() else {
        push_invalid_numeric_toast(field_label, state, cx);
        return None;
    };
    Some(Some(parsed))
}

/// Split a comma/semicolon/newline-delimited textarea value into trimmed non-empty strings.
pub fn parse_string_list(raw: &str) -> Vec<String> {
    raw.split([',', ';', '\n'])
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

/// Join a JSON array of strings into a newline-delimited string for multiline form editors.
pub fn join_json_string_list(val: &serde_json::Value) -> String {
    val.as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str())
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default()
}
