use std::collections::HashMap;
use std::sync::OnceLock;

static RU_MESSAGES: OnceLock<HashMap<String, String>> = OnceLock::new();
static EN_MESSAGES: OnceLock<HashMap<String, String>> = OnceLock::new();

fn get_ru() -> &'static HashMap<String, String> {
    RU_MESSAGES.get_or_init(|| {
        let json_str = include_str!("../../../src/shared/locales/ru.json");
        serde_json::from_str(json_str).unwrap_or_default()
    })
}

fn get_en() -> &'static HashMap<String, String> {
    EN_MESSAGES.get_or_init(|| {
        let json_str = include_str!("../../../src/shared/locales/en.json");
        serde_json::from_str(json_str).unwrap_or_default()
    })
}

pub fn get_message<'a>(lang: &str, key: &'a str) -> String {
    let map = if lang == "ru" { get_ru() } else { get_en() };
    if let Some(val) = map.get(key) {
        return val.clone();
    }
    // Fallback to English if not in Russian
    if let Some(val) = get_en().get(key) {
        return val.clone();
    }
    key.to_string()
}

pub fn get_tray_tooltip(lang: &str, is_running: bool, down: u64, up: u64) -> String {
    let status_msg = if is_running {
        get_message(lang, "vpnOn")
    } else {
        get_message(lang, "vpnOff")
    };
    let state_msg = if is_running {
        get_message(lang, "running")
    } else {
        get_message(lang, "stopped")
    };

    if !is_running {
        format!("Qzyrium-clash: {} ({})", status_msg, state_msg)
    } else {
        fn format_rate(bytes: u64, lang: &str) -> String {
            let unit = if lang == "ru" { "/с" } else { "/s" };
            if bytes >= 1024 * 1024 {
                format!("{:.1} MB{}", bytes as f64 / (1024.0 * 1024.0), unit)
            } else if bytes >= 1024 {
                format!("{:.1} KB{}", bytes as f64 / 1024.0, unit)
            } else {
                format!("{} B{}", bytes, unit)
            }
        }
        format!(
            "Qzyrium-clash: {} ({})\n↓ {}   ↑ {}",
            status_msg,
            state_msg,
            format_rate(down, lang),
            format_rate(up, lang)
        )
    }
}
