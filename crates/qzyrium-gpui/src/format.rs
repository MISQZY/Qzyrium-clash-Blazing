use chrono::{DateTime, Local, TimeZone};

/// Formats a byte count using locale-aware units and decimal separator,
/// matching Electron `src/shared/format.ts` (`['Б', 'КБ', 'МБ', 'ГБ', 'ТБ']` with comma for RU,
/// `['B', 'KB', 'MB', 'GB', 'TB']` with dot for EN; 0 decimals for bytes, 1 decimal for KB+).
pub fn format_bytes_locale(bytes: u64, locale: &str) -> String {
    let is_ru = locale.starts_with("ru");
    let units = if is_ru {
        ["Б", "КБ", "МБ", "ГБ", "ТБ"]
    } else {
        ["B", "KB", "MB", "GB", "TB"]
    };
    let index = if bytes == 0 {
        0
    } else {
        (((bytes as f64).log2() / 10.0).floor() as i64).clamp(0, (units.len() - 1) as i64) as usize
    };
    if index == 0 {
        return format!("{} {}", bytes, units[0]);
    }
    let val = (bytes as f64) / 1024_f64.powi(index as i32);
    let mut num = format!("{:.1}", val);
    if is_ru {
        num = num.replace('.', ",");
    }
    format!("{} {}", num, units[index])
}

pub fn format_bytes(bytes: u64) -> String {
    format_bytes_locale(bytes, "en")
}

pub fn format_speed_locale(bytes_per_sec: u64, locale: &str) -> String {
    let value = format_bytes_locale(bytes_per_sec, locale);
    if locale.starts_with("ru") {
        format!("{}/с", value)
    } else {
        format!("{}/s", value)
    }
}

pub fn format_speed(bytes_per_sec: u64) -> String {
    format_speed_locale(bytes_per_sec, "en")
}

/// Unicode-aware case-insensitive substring check (`needle_lower` must already be lowercased).
/// Uses a zero-allocation ASCII fast path and falls back to Unicode lowercase for Cyrillic/non-ASCII.
pub fn contains_ci(hay: &str, needle_lower: &str) -> bool {
    if needle_lower.is_empty() {
        return true;
    }
    if hay.is_ascii() && needle_lower.is_ascii() {
        let n = needle_lower.as_bytes();
        return hay
            .as_bytes()
            .windows(n.len())
            .any(|w| w.eq_ignore_ascii_case(n));
    }
    hay.to_lowercase().contains(needle_lower)
}

pub fn format_duration(ms: u64) -> String {
    let total_secs = ms / 1000;
    let h = total_secs / 3600;
    let m = (total_secs % 3600) / 60;
    let s = total_secs % 60;
    format!("{:02}:{:02}:{:02}", h, m, s)
}

pub fn format_unix_timestamp(unix_secs: i64) -> String {
    if unix_secs <= 0 {
        return "-".to_string();
    }
    match Local.timestamp_opt(unix_secs, 0).single() {
        Some(dt) => dt.format("%Y-%m-%d %H:%M").to_string(),
        None => "-".to_string(),
    }
}

pub fn format_unix_date(unix_secs: u64) -> String {
    if unix_secs == 0 {
        return "-".to_string();
    }
    match Local.timestamp_opt(unix_secs as i64, 0).single() {
        Some(dt) => dt.format("%Y-%m-%d").to_string(),
        None => "-".to_string(),
    }
}

pub fn format_elapsed_since_rfc3339_locale(start_iso: &str, locale: &str) -> String {
    if start_iso.is_empty() {
        return String::new();
    }
    let Ok(parsed) = DateTime::parse_from_rfc3339(start_iso) else {
        return String::new();
    };
    let now = chrono::Utc::now();
    let secs = (now - parsed.with_timezone(&chrono::Utc))
        .num_seconds()
        .max(0) as u64;
    let is_ru = locale.starts_with("ru");
    if secs < 60 {
        if is_ru {
            format!("{}с", secs)
        } else {
            format!("{}s", secs)
        }
    } else if secs < 3600 {
        if is_ru {
            format!("{}м {}с", secs / 60, secs % 60)
        } else {
            format!("{}m {}s", secs / 60, secs % 60)
        }
    } else if is_ru {
        format!("{}ч {}м", secs / 3600, (secs % 3600) / 60)
    } else {
        format!("{}h {}m", secs / 3600, (secs % 3600) / 60)
    }
}

pub fn format_elapsed_since_rfc3339(start_iso: &str) -> String {
    format_elapsed_since_rfc3339_locale(start_iso, "en")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_bytes_matches_electron_locales() {
        assert_eq!(format_bytes_locale(0, "ru"), "0 Б");
        assert_eq!(format_bytes_locale(0, "en"), "0 B");
        assert_eq!(format_bytes_locale(512, "ru"), "512 Б");
        assert_eq!(format_bytes_locale(1024, "ru"), "1,0 КБ");
        assert_eq!(format_bytes_locale(1024, "en"), "1.0 KB");
        assert_eq!(format_bytes_locale(1536 * 1024, "ru"), "1,5 МБ");
        assert_eq!(format_bytes_locale(1536 * 1024, "en"), "1.5 MB");
        assert_eq!(format_speed_locale(0, "ru"), "0 Б/с");
        assert_eq!(format_speed_locale(0, "en"), "0 B/s");
        assert_eq!(format_speed_locale(2048, "ru"), "2,0 КБ/с");
    }
}
