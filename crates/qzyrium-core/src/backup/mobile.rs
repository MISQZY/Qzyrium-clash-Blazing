use super::MAX_BACKUP_BYTES;
use crate::atomic::is_safe_identifier;
use crate::background::validate_background_url;
use crate::models::CustomRuleItem;
use crate::net::validate_external_url;
use crate::settings::{
    DEFAULT_CONTROLLER_PORT, DEFAULT_DELAY_TEST_URL, DEFAULT_MIXED_PORT,
    DEFAULT_SUBSCRIPTION_USER_AGENT,
};
use crate::themes::{CustomThemePack, ThemeStore};
use anyhow::{bail, Result};
use reqwest::Url;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

pub const ANDROID_BACKUP_FORMAT: &str = "qzyrium-android-backup";
pub const DESKTOP_BACKUP_FORMAT: &str = "qzyrium-backup";

fn is_valid_https_external_url(raw: &str) -> bool {
    let trimmed = raw.trim();
    let Ok(parsed) = Url::parse(trimmed) else {
        return false;
    };
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return false;
    }
    validate_external_url(&parsed, false).is_ok()
}

fn is_valid_profile_logo_url(raw: &str) -> bool {
    let trimmed = raw.trim();
    if is_valid_https_external_url(trimmed) {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    if !lower.starts_with("data:image/") {
        return false;
    }
    // Reject inline SVG data URIs unless decoded and validated, and cap inline size (~4 MiB decoded).
    if lower.starts_with("data:image/svg") || trimmed.len() > 6 * 1024 * 1024 {
        return false;
    }
    true
}

fn sanitize_backup_single_line(raw: &str) -> String {
    raw.chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .to_string()
}

fn is_valid_subscription_url(raw: &str) -> bool {
    let trimmed = raw.trim();
    let Ok(parsed) = Url::parse(trimmed) else {
        return false;
    };
    if !matches!(parsed.scheme(), "https" | "http")
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || trimmed.chars().any(char::is_control)
    {
        return false;
    }
    validate_external_url(&parsed, true).is_ok()
}

fn obj_str<'a>(obj: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    obj.get(key).and_then(Value::as_str)
}

fn obj_bool(obj: &Map<String, Value>, key: &str) -> Option<bool> {
    obj.get(key).and_then(Value::as_bool)
}

fn obj_i64(obj: &Map<String, Value>, key: &str) -> Option<i64> {
    obj.get(key).and_then(Value::as_i64)
}

fn minutes_to_clamped_hours(minutes: i64) -> Option<i64> {
    if minutes <= 0 {
        return None;
    }
    Some((minutes.saturating_add(59) / 60).clamp(1, 168))
}

fn parse_exported_at_millis(root: &Map<String, Value>) -> i64 {
    if let Some(ms) = obj_i64(root, "exportedAt") {
        return ms;
    }
    if let Some(ms) = obj_str(root, "exportedAt")
        .or_else(|| obj_str(root, "createdAt"))
        .and_then(|raw| chrono::DateTime::parse_from_rfc3339(raw.trim()).ok())
        .map(|dt| dt.timestamp_millis())
    {
        return ms;
    }
    chrono::Utc::now().timestamp_millis()
}

fn parse_desktop_usage(val: Option<&Value>) -> Option<Value> {
    let obj = val.and_then(Value::as_object)?;
    let upload = obj_i64(obj, "upload").unwrap_or(0).max(0);
    let download = obj_i64(obj, "download").unwrap_or(0).max(0);
    let total = obj_i64(obj, "total").unwrap_or(0).max(0);
    let expire = obj_i64(obj, "expire").filter(|&v| v > 0).map(|v| {
        if v > 10_000_000_000 {
            v / 1000
        } else {
            v
        }
    });
    if total <= 0 && upload <= 0 && download <= 0 && expire.is_none() {
        return None;
    }
    Some(json!({
        "upload": upload,
        "download": download,
        "total": total,
        "expire": expire,
    }))
}

fn parse_and_validate_themes(arr: Option<&Vec<Value>>) -> Result<Vec<Value>> {
    let Some(items) = arr else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    let mut seen_ids = HashSet::new();
    for el in items {
        let Some(obj) = el.as_object() else {
            bail!("Invalid Qzyrium backup format");
        };
        let id = obj_str(obj, "id").unwrap_or("").trim();
        let name = obj_str(obj, "name").unwrap_or("").trim();
        if id.is_empty() || name.is_empty() {
            bail!("Invalid Qzyrium backup format");
        }
        if !is_safe_identifier(id) {
            bail!("Invalid theme id in backup: {}", id);
        }
        if !seen_ids.insert(id.to_ascii_lowercase()) {
            bail!("Duplicate theme id in backup: {}", id);
        }
        let mode_raw = obj_str(obj, "mode")
            .or_else(|| obj_str(obj, "base"))
            .unwrap_or("dark")
            .trim()
            .to_ascii_lowercase();
        let mode = if mode_raw == "light" { "light" } else { "dark" };
        let Some(colors_obj) = obj
            .get("colors")
            .or_else(|| obj.get("tokens"))
            .and_then(Value::as_object)
        else {
            bail!("Invalid Qzyrium backup format");
        };
        let mut colors = Map::new();
        let mut tokens_map = HashMap::new();
        for (k, v) in colors_obj {
            if let Some(s) = v.as_str() {
                let trimmed = s.trim().to_string();
                colors.insert(k.clone(), Value::String(trimmed.clone()));
                tokens_map.insert(k.clone(), trimmed);
            }
        }
        let pack = CustomThemePack {
            id: id.to_string(),
            name: name.to_string(),
            base: mode.to_string(),
            tokens: tokens_map,
        };
        ThemeStore::validate(&pack)?;
        out.push(json!({
            "id": id,
            "name": name,
            "mode": mode,
            "colors": colors,
            "builtIn": false,
        }));
    }
    Ok(out)
}

fn sanitize_android_settings(settings: &Map<String, Value>) -> Map<String, Value> {
    let mut out = settings.clone();
    if let Some(val) = out.get("delayTestUrl") {
        let valid = val
            .as_str()
            .map(str::trim)
            .filter(|s| {
                Url::parse(s)
                    .ok()
                    .is_some_and(|u| validate_external_url(&u, true).is_ok())
            })
            .map(|s| Value::String(s.to_string()));
        out.insert(
            "delayTestUrl".to_string(),
            valid.unwrap_or_else(|| Value::String(DEFAULT_DELAY_TEST_URL.to_string())),
        );
    }
    if let Some(sel) = out.get("selectedGroupProxies").and_then(Value::as_object) {
        let cleaned: Map<String, Value> = sel
            .iter()
            .filter_map(|(k, v)| {
                v.as_str()
                    .map(|s| (k.clone(), Value::String(s.to_string())))
            })
            .collect();
        out.insert("selectedGroupProxies".to_string(), Value::Object(cleaned));
    }
    for key in ["userAgent", "logLevel", "activeThemeId"] {
        if let Some(s) = out.get(key).and_then(Value::as_str) {
            if s.chars().any(char::is_control) {
                out.remove(key);
            }
        }
    }
    out
}

fn sanitize_url_field(
    obj: &mut Map<String, Value>,
    key: &str,
    check: impl Fn(&str) -> Option<String>,
) {
    if let Some(val) = obj.get(key) {
        match val.as_str().and_then(|s| check(s.trim())) {
            Some(clean) => {
                obj.insert(key.to_string(), Value::String(clean));
            }
            None => {
                obj.insert(key.to_string(), Value::Null);
            }
        }
    }
}

fn sanitize_android_profiles(profiles_arr: Option<&Vec<Value>>) -> Result<Vec<Value>> {
    let Some(items) = profiles_arr else {
        return Ok(Vec::new());
    };
    let mut out = Vec::with_capacity(items.len());
    let mut seen_ids = HashSet::new();
    for el in items {
        let Some(obj) = el.as_object() else {
            bail!("Invalid Qzyrium backup format");
        };
        let id = obj_str(obj, "id").unwrap_or("").trim();
        let name = obj_str(obj, "name").unwrap_or("").trim();
        if id.is_empty() || name.is_empty() {
            bail!("Invalid Qzyrium backup format");
        }
        if !is_safe_identifier(id) {
            bail!("Invalid profile id in backup: {}", id);
        }
        if !seen_ids.insert(id.to_ascii_lowercase()) {
            bail!("Duplicate profile id in backup: {}", id);
        }
        let mut clean = obj.clone();
        sanitize_url_field(&mut clean, "url", |s| {
            is_valid_subscription_url(s).then(|| s.to_string())
        });
        sanitize_url_field(&mut clean, "supportUrl", |s| {
            is_valid_https_external_url(s).then(|| s.to_string())
        });
        sanitize_url_field(&mut clean, "homeUrl", |s| {
            is_valid_https_external_url(s).then(|| s.to_string())
        });
        for logo_key in ["logo", "profileLogo"] {
            sanitize_url_field(&mut clean, logo_key, |s| {
                is_valid_profile_logo_url(s).then(|| s.to_string())
            });
        }
        for bg_key in ["background", "profileBackground"] {
            sanitize_url_field(&mut clean, bg_key, |s| {
                validate_background_url(s).ok().map(|u| u.to_string())
            });
        }
        out.push(Value::Object(clean));
    }
    Ok(out)
}

fn parse_desktop_settings(
    settings_obj: Option<&Map<String, Value>>,
    themes: &[Value],
) -> (Value, Option<String>) {
    let Some(settings) = settings_obj else {
        return (json!({}), None);
    };
    let general = settings.get("general").and_then(Value::as_object);
    let kernel = settings.get("kernel").and_then(Value::as_object);
    let tun = kernel.and_then(|k| k.get("tun")).and_then(Value::as_object);
    let dns = kernel.and_then(|k| k.get("dns")).and_then(Value::as_object);
    let sniffer = kernel
        .and_then(|k| k.get("sniffer"))
        .and_then(Value::as_object);

    let language = general
        .and_then(|g| obj_str(g, "language"))
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| s == "ru" || s == "en")
        .unwrap_or_else(|| "ru".to_string());

    let active_theme_id = general
        .and_then(|g| obj_str(g, "theme"))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("dark")
        .to_string();

    let custom_mode_is_light = themes.iter().any(|t| {
        t.get("id").and_then(Value::as_str) == Some(active_theme_id.as_str())
            && t.get("mode")
                .and_then(Value::as_str)
                .is_some_and(|m| m.eq_ignore_ascii_case("light"))
    });
    let theme_pref = if active_theme_id.eq_ignore_ascii_case("light") || custom_mode_is_light {
        "LIGHT"
    } else if active_theme_id.eq_ignore_ascii_case("system") {
        "SYSTEM"
    } else {
        "DARK"
    };

    let mode = match kernel
        .and_then(|k| obj_str(k, "mode"))
        .map(|s| s.trim().to_ascii_lowercase())
        .as_deref()
    {
        Some("global") => "GLOBAL",
        Some("direct") => "DIRECT",
        _ => "RULE",
    };

    let mixed_port = kernel
        .and_then(|k| obj_i64(k, "mixedPort"))
        .filter(|&p| (1..=65535).contains(&p))
        .unwrap_or(i64::from(DEFAULT_MIXED_PORT));
    let controller_port = kernel
        .and_then(|k| obj_i64(k, "controllerPort"))
        .filter(|&p| (1..=65535).contains(&p))
        .unwrap_or(i64::from(DEFAULT_CONTROLLER_PORT));
    let allow_lan = kernel
        .and_then(|k| obj_bool(k, "allowLan"))
        .unwrap_or(false);
    let ipv6 = kernel
        .and_then(|k| obj_bool(k, "ipv6"))
        .or_else(|| tun.and_then(|t| obj_bool(t, "ipv6")))
        .unwrap_or(false);
    let log_level = kernel
        .and_then(|k| obj_str(k, "logLevel"))
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| {
            matches!(
                s.as_str(),
                "silent" | "error" | "warning" | "info" | "debug"
            )
        })
        .unwrap_or_else(|| "warning".to_string());
    let enable_tun = tun.and_then(|t| obj_bool(t, "enable")).unwrap_or(true);
    let auto_update_profiles = general
        .and_then(|g| obj_bool(g, "autoUpdateProfiles"))
        .unwrap_or(true);
    let user_agent = general
        .and_then(|g| obj_str(g, "userAgent"))
        .map(sanitize_backup_single_line)
        .filter(|s| !s.is_empty() && s.len() <= 256)
        .unwrap_or_else(|| DEFAULT_SUBSCRIPTION_USER_AGENT.to_string());
    let delay_test_url = general
        .and_then(|g| obj_str(g, "delayTestUrl"))
        .map(str::trim)
        .filter(|s| {
            !s.is_empty()
                && !s.chars().any(char::is_control)
                && reqwest::Url::parse(s)
                    .ok()
                    .is_some_and(|u| crate::net::validate_external_url(&u, true).is_ok())
        })
        .unwrap_or(DEFAULT_DELAY_TEST_URL)
        .to_string();
    let delay_test_timeout_ms = general
        .and_then(|g| obj_i64(g, "delayTestTimeout").or_else(|| obj_i64(g, "delayTestTimeoutMs")))
        .unwrap_or(5000)
        .clamp(100, 60_000);
    let dns_override_enabled = dns.is_some();
    let dns_fake_ip = dns
        .and_then(|d| obj_str(d, "enhanced-mode"))
        .map(|m| !m.eq_ignore_ascii_case("redir-host"))
        .unwrap_or(true);
    let sniffer_override_enabled = sniffer.is_some();
    let sniffer_enabled = sniffer.and_then(|s| obj_bool(s, "enable")).unwrap_or(true);
    let background_enabled = general
        .and_then(|g| obj_bool(g, "backgroundEnabled"))
        .unwrap_or(true);
    let background_blur = general
        .and_then(|g| obj_i64(g, "backgroundBlur"))
        .unwrap_or(0)
        .clamp(0, 24);
    let globe_twinkle = general
        .and_then(|g| obj_bool(g, "globeTwinkle"))
        .unwrap_or(true);
    let seasonal_themes = general
        .and_then(|g| obj_bool(g, "seasonalThemes"))
        .unwrap_or(true);

    let mut selected_group_proxies = Map::new();
    if let Some(sel) = settings
        .get("selectedGroupProxies")
        .and_then(Value::as_object)
    {
        for (k, v) in sel {
            if let Some(node) = v.as_str() {
                selected_group_proxies.insert(k.clone(), Value::String(node.to_string()));
            }
        }
    }

    let active_id = obj_str(settings, "activeProfileId")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);

    let mapped = json!({
        "language": language,
        "theme": theme_pref,
        "activeThemeId": active_theme_id,
        "mode": mode,
        "mixedPort": mixed_port,
        "controllerPort": controller_port,
        "allowLan": allow_lan,
        "ipv6": ipv6,
        "logLevel": log_level,
        "enableTun": enable_tun,
        "autoUpdateProfiles": auto_update_profiles,
        "userAgent": user_agent,
        "delayTestUrl": delay_test_url,
        "delayTestTimeoutMs": delay_test_timeout_ms,
        "dnsOverrideEnabled": dns_override_enabled,
        "dnsFakeIp": dns_fake_ip,
        "snifferOverrideEnabled": sniffer_override_enabled,
        "snifferEnabled": sniffer_enabled,
        "selectedGroupProxies": selected_group_proxies,
        "backgroundEnabled": background_enabled,
        "backgroundBlur": background_blur,
        "globeTwinkle": globe_twinkle,
        "seasonalThemes": seasonal_themes,
    });
    (mapped, active_id)
}

fn normalize_custom_rules(val: Option<&Value>) -> Vec<Value> {
    let Some(arr) = val.and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for rule_el in arr {
        let Ok(mut item) = serde_json::from_value::<CustomRuleItem>(rule_el.clone()) else {
            continue;
        };
        if item.position.as_deref().is_none_or(|p| p.trim().is_empty()) {
            item.position = Some("top".to_string());
        }
        if let Ok(v) = serde_json::to_value(item) {
            out.push(v);
        }
    }
    out
}

fn parse_desktop_profiles(
    profiles_arr: Option<&Vec<Value>>,
    now_ms: i64,
) -> Result<(Vec<Value>, BTreeMap<String, String>)> {
    let mut profiles = Vec::new();
    let mut embedded_contents = BTreeMap::new();
    let mut seen_ids = HashSet::new();
    let Some(items) = profiles_arr else {
        return Ok((profiles, embedded_contents));
    };
    for el in items {
        let Some(entry) = el.as_object() else {
            bail!("Invalid Qzyrium backup format");
        };
        let nested_profile = entry.get("profile").and_then(Value::as_object);
        let profile_obj = nested_profile.unwrap_or(entry);
        let id = obj_str(profile_obj, "id").unwrap_or("").trim();
        let name = obj_str(profile_obj, "name").unwrap_or("").trim();
        if id.is_empty() || name.is_empty() {
            bail!("Invalid Qzyrium backup format");
        }
        if !is_safe_identifier(id) {
            bail!("Invalid profile id in backup: {}", id);
        }
        if !seen_ids.insert(id.to_ascii_lowercase()) {
            bail!("Duplicate profile id in backup: {}", id);
        }
        if let (Some(_), Some(content)) = (
            nested_profile,
            obj_str(entry, "content").filter(|s| !s.trim().is_empty()),
        ) {
            embedded_contents.insert(id.to_string(), content.to_string());
        }

        let usage = parse_desktop_usage(
            profile_obj
                .get("usage")
                .or_else(|| profile_obj.get("userInfo"))
                .or_else(|| profile_obj.get("extra")),
        );
        let custom_rules = normalize_custom_rules(profile_obj.get("customRules"));

        // Explicit `updateIntervalHours` is already in hours; Desktop `interval` / `updateInterval`
        // is stored in minutes and must be converted to hours (`ceil(minutes / 60)` clamped `1..=168`).
        let update_interval_hours = obj_i64(profile_obj, "updateIntervalHours")
            .filter(|&h| (1..=8760).contains(&h))
            .or_else(|| {
                obj_i64(profile_obj, "interval")
                    .or_else(|| obj_i64(profile_obj, "updateInterval"))
                    .and_then(minutes_to_clamped_hours)
            });

        let support_url = obj_str(profile_obj, "supportUrl")
            .map(str::trim)
            .filter(|s| is_valid_https_external_url(s))
            .map(String::from);
        let home_url = obj_str(profile_obj, "homeUrl")
            .map(str::trim)
            .filter(|s| is_valid_https_external_url(s))
            .map(String::from);
        let logo = obj_str(profile_obj, "logo")
            .or_else(|| obj_str(profile_obj, "profileLogo"))
            .map(str::trim)
            .filter(|s| is_valid_profile_logo_url(s))
            .map(String::from);
        let background = obj_str(profile_obj, "background")
            .or_else(|| obj_str(profile_obj, "profileBackground"))
            .map(str::trim)
            .and_then(|s| validate_background_url(s).ok().map(|u| u.to_string()));
        let announcement = obj_str(profile_obj, "announcement")
            .or_else(|| obj_str(profile_obj, "announce"))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
        let url = obj_str(profile_obj, "url")
            .map(str::trim)
            .filter(|s| is_valid_subscription_url(s))
            .map(String::from);
        let device_status = obj_str(profile_obj, "deviceStatus")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
        let display_mode = obj_str(profile_obj, "displayMode")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);

        profiles.push(json!({
            "id": id,
            "name": name,
            "url": url,
            "updatedAt": obj_i64(profile_obj, "updatedAt").unwrap_or(now_ms),
            "usage": usage,
            "customRules": custom_rules,
            "sendHwid": obj_bool(profile_obj, "sendHwid").unwrap_or(false),
            "announcement": announcement,
            "logo": logo,
            "background": background,
            "updateIntervalHours": update_interval_hours,
            "supportUrl": support_url,
            "homeUrl": home_url,
            "deviceStatus": device_status,
            "protocolsHidden": obj_bool(profile_obj, "protocolsHidden").unwrap_or(false),
            "displayMode": display_mode,
        }));
    }
    Ok((profiles, embedded_contents))
}

/// Validates and normalizes an Android (`qzyrium-android-backup`), legacy Android
/// (`version == 1` with `settings`/`profiles`), or Desktop (`qzyrium-backup` v1)
/// backup JSON payload into the canonical `AndroidBackupBundle` JSON schema.
pub fn normalize_mobile_backup_json(raw_json: &str) -> Result<String> {
    if raw_json.len() > MAX_BACKUP_BYTES {
        bail!("Backup JSON exceeds 100 MiB size limit");
    }
    let val: Value = serde_json::from_str(raw_json)
        .map_err(|_| anyhow::anyhow!("Invalid Qzyrium backup format"))?;
    let Some(root) = val.as_object() else {
        bail!("Invalid Qzyrium backup format");
    };

    if obj_i64(root, "version") != Some(1) {
        bail!("Invalid Qzyrium backup format");
    }

    let format = match root.get("format") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s.as_str()),
        _ => bail!("Invalid Qzyrium backup format"),
    };

    let settings_el = root.get("settings");
    let profiles_el = root.get("profiles");
    let contents_el = root.get("profileContents");

    let has_valid_settings = matches!(settings_el, Some(Value::Object(_)));
    let has_valid_profiles = matches!(profiles_el, Some(Value::Array(_)));

    if settings_el.is_some_and(|v| !v.is_null() && !v.is_object()) {
        bail!("Invalid Qzyrium backup format");
    }
    if profiles_el.is_some_and(|v| !v.is_null() && !v.is_array()) {
        bail!("Invalid Qzyrium backup format");
    }
    if contents_el.is_some_and(|v| !v.is_null() && !v.is_object()) {
        bail!("Invalid Qzyrium backup format");
    }
    if !has_valid_settings && !has_valid_profiles {
        bail!("Invalid Qzyrium backup format");
    }

    let exported_at = parse_exported_at_millis(root);

    match format {
        Some(DESKTOP_BACKUP_FORMAT) => {
            let themes_el = root.get("themes").or_else(|| root.get("customThemes"));
            if themes_el.is_some_and(|v| !v.is_null() && !v.is_array()) {
                bail!("Invalid Qzyrium backup format");
            }
            let themes = parse_and_validate_themes(themes_el.and_then(Value::as_array))?;
            let (mapped_settings, desktop_active_id) =
                parse_desktop_settings(settings_el.and_then(Value::as_object), &themes);
            let now_ms = chrono::Utc::now().timestamp_millis();
            let (mapped_profiles, mut profile_contents) =
                parse_desktop_profiles(profiles_el.and_then(Value::as_array), now_ms)?;
            if let Some(map) = contents_el.and_then(Value::as_object) {
                for (id, yaml_el) in map {
                    if !is_safe_identifier(id) {
                        bail!("Invalid profile id in backup contents: {}", id);
                    }
                    if let Some(yaml) = yaml_el.as_str() {
                        profile_contents.insert(id.clone(), yaml.to_string());
                    }
                }
            }
            let active_id = obj_str(root, "activeProfileId")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .or(desktop_active_id);
            if let Some(ref aid) = active_id {
                if !is_safe_identifier(aid) {
                    bail!("Invalid activeProfileId in backup: {}", aid);
                }
            }

            let normalized = json!({
                "format": ANDROID_BACKUP_FORMAT,
                "version": 1,
                "exportedAt": exported_at,
                "settings": mapped_settings,
                "activeProfileId": active_id,
                "profiles": mapped_profiles,
                "profileContents": profile_contents,
                "customThemes": themes,
            });
            Ok(serde_json::to_string(&normalized)?)
        }
        Some(ANDROID_BACKUP_FORMAT) | None => {
            let custom_themes_el = root.get("customThemes");
            if custom_themes_el.is_some_and(|v| !v.is_null() && !v.is_array()) {
                bail!("Invalid Qzyrium backup format");
            }
            let themes = parse_and_validate_themes(custom_themes_el.and_then(Value::as_array))?;
            let profiles = sanitize_android_profiles(profiles_el.and_then(Value::as_array))?;
            let mut profile_contents = BTreeMap::new();
            if let Some(map) = contents_el.and_then(Value::as_object) {
                for (id, yaml_el) in map {
                    if !is_safe_identifier(id) {
                        bail!("Invalid profile id in backup contents: {}", id);
                    }
                    if let Some(yaml) = yaml_el.as_str() {
                        profile_contents.insert(id.clone(), yaml.to_string());
                    }
                }
            }
            let mut out = Map::new();
            out.insert(
                "format".to_string(),
                Value::String(ANDROID_BACKUP_FORMAT.to_string()),
            );
            out.insert("version".to_string(), json!(1));
            out.insert("exportedAt".to_string(), json!(exported_at));
            if let Some(s) = settings_el.and_then(Value::as_object) {
                out.insert(
                    "settings".to_string(),
                    Value::Object(sanitize_android_settings(s)),
                );
            }
            if let Some(active) = obj_str(root, "activeProfileId")
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                if !is_safe_identifier(active) {
                    bail!("Invalid activeProfileId in backup: {}", active);
                }
                out.insert(
                    "activeProfileId".to_string(),
                    Value::String(active.to_string()),
                );
            }
            out.insert("profiles".to_string(), Value::Array(profiles));
            out.insert(
                "profileContents".to_string(),
                serde_json::to_value(profile_contents)?,
            );
            out.insert("customThemes".to_string(), Value::Array(themes));
            Ok(serde_json::to_string(&Value::Object(out))?)
        }
        Some(_) => bail!("Invalid Qzyrium backup format"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_mobile_backup_converts_desktop_minutes_to_hours_and_maps_fields() {
        let desktop = json!({
            "format": "qzyrium-backup",
            "version": 1,
            "exportedAt": "2026-01-01T00:00:00Z",
            "settings": {
                "activeProfileId": "desk-1",
                "selectedGroupProxies": { "Proxy": "DE-01" },
                "general": {
                    "language": "en",
                    "theme": "ocean-light",
                    "delayTestUrl": "https://cp.cloudflare.com/generate_204",
                    "delayTestTimeout": 3500,
                    "userAgent": "QzyriumDesktop/1.0",
                    "autoUpdateProfiles": true,
                    "backgroundEnabled": false,
                    "backgroundBlur": 12,
                    "globeTwinkle": false
                },
                "kernel": {
                    "mode": "global",
                    "logLevel": "debug",
                    "mixedPort": 7891,
                    "controllerPort": 9091,
                    "allowLan": true,
                    "ipv6": true,
                    "tun": { "enable": true },
                    "dns": { "enhanced-mode": "fake-ip" },
                    "sniffer": { "enable": false }
                }
            },
            "profiles": [
                {
                    "id": "desk-1",
                    "name": "Desktop Main",
                    "type": "remote",
                    "url": "https://sub.example.com/clash",
                    "updatedAt": 1750000000000i64,
                    "userInfo": { "upload": 10, "download": 20, "total": 1000, "expire": 1900000000000i64 },
                    "updateInterval": 720,
                    "sendHwid": true,
                    "announce": "Desktop announcement",
                    "supportUrl": "https://support.example.com/chat",
                    "logo": "https://cdn.example.com/logo.png",
                    "protocolsHidden": true,
                    "displayMode": "compact"
                },
                {
                    "id": "desk-round",
                    "name": "Rounding Check",
                    "interval": 90,
                    "supportUrl": "http://127.0.0.1/blocked"
                },
                {
                    "id": "desk-clamp",
                    "name": "Clamp Check",
                    "interval": 99999
                },
                {
                    "id": "desk-zero",
                    "name": "Zero Interval",
                    "interval": 0
                }
            ],
            "profileContents": {
                "desk-1": "proxies: []\nrules:\n  - MATCH,DIRECT\n"
            },
            "themes": [
                {
                    "id": "ocean-light",
                    "name": "Ocean Light",
                    "base": "light",
                    "tokens": {
                        "--background": "#f8fafc",
                        "--primary": "#0284c7"
                    }
                }
            ]
        })
        .to_string();

        let normalized_raw = normalize_mobile_backup_json(&desktop).expect("desktop backup valid");
        let parsed: Value = serde_json::from_str(&normalized_raw).unwrap();

        assert_eq!(parsed["format"], ANDROID_BACKUP_FORMAT);
        assert_eq!(parsed["version"], 1);
        assert_eq!(parsed["activeProfileId"], "desk-1");
        assert_eq!(parsed["settings"]["language"], "en");
        assert_eq!(parsed["settings"]["theme"], "LIGHT");
        assert_eq!(parsed["settings"]["activeThemeId"], "ocean-light");
        assert_eq!(parsed["settings"]["mode"], "GLOBAL");
        assert_eq!(parsed["settings"]["mixedPort"], 7891);
        assert_eq!(parsed["settings"]["controllerPort"], 9091);
        assert_eq!(parsed["settings"]["dnsOverrideEnabled"], true);
        assert_eq!(parsed["settings"]["snifferOverrideEnabled"], true);
        assert_eq!(parsed["settings"]["snifferEnabled"], false);
        assert_eq!(parsed["settings"]["globeTwinkle"], false);

        let profiles = parsed["profiles"].as_array().unwrap();
        assert_eq!(profiles.len(), 4);
        assert_eq!(profiles[0]["updateIntervalHours"], 12);
        assert_eq!(profiles[0]["usage"]["expire"], 1_900_000_000i64);
        assert_eq!(
            profiles[0]["supportUrl"],
            "https://support.example.com/chat"
        );
        assert_eq!(profiles[0]["logo"], "https://cdn.example.com/logo.png");
        assert_eq!(profiles[1]["updateIntervalHours"], 2);
        assert!(profiles[1]["supportUrl"].is_null());
        assert_eq!(profiles[2]["updateIntervalHours"], 168);
        assert!(profiles[3]["updateIntervalHours"].is_null());

        let themes = parsed["customThemes"].as_array().unwrap();
        assert_eq!(themes.len(), 1);
        assert_eq!(themes[0]["mode"], "light");
        assert_eq!(themes[0]["colors"]["--primary"], "#0284c7");
        assert_eq!(themes[0]["builtIn"], false);
    }

    #[test]
    fn normalize_mobile_backup_accepts_android_and_legacy_and_rejects_invalid() {
        let android = r#"{"format":"qzyrium-android-backup","version":1,"exportedAt":1700000000000,"settings":{"language":"en","mixedPort":7999},"activeProfileId":"p1","profiles":[{"id":"p1","name":"Mobile"}],"profileContents":{"p1":"proxies: []\n"}}"#;
        let out_a: Value =
            serde_json::from_str(&normalize_mobile_backup_json(android).unwrap()).unwrap();
        assert_eq!(out_a["format"], ANDROID_BACKUP_FORMAT);
        assert_eq!(out_a["settings"]["mixedPort"], 7999);
        assert_eq!(out_a["profiles"][0]["name"], "Mobile");

        let legacy = r#"{"version":1,"exportedAt":1700000000000,"profiles":[{"id":"leg-1","name":"Legacy"}]}"#;
        let out_l: Value =
            serde_json::from_str(&normalize_mobile_backup_json(legacy).unwrap()).unwrap();
        assert_eq!(out_l["format"], ANDROID_BACKUP_FORMAT);
        assert_eq!(out_l["profiles"][0]["id"], "leg-1");

        for invalid in [
            "{}",
            "[]",
            "not-json",
            r#"{"version":1}"#,
            r#"{"format":"qzyrium-android-backup","version":2,"profiles":[]}"#,
            r#"{"format":"qzyrium-backup","version":2,"settings":{},"profiles":[]}"#,
            r#"{"format":"other-app-backup","version":1,"settings":{},"profiles":[]}"#,
            r##"{"id":"nord","name":"Nord","mode":"dark","colors":{"--primary":"#88c0d0"}}"##,
            r#"{"format":"qzyrium-android-backup","version":1,"profiles":"not-an-array"}"#,
            r#"{"format":"qzyrium-android-backup","version":1,"settings":123}"#,
        ] {
            let err = normalize_mobile_backup_json(invalid).unwrap_err();
            assert_eq!(
                err.to_string(),
                "Invalid Qzyrium backup format",
                "case: {invalid}"
            );
        }
    }

    #[test]
    fn normalize_mobile_backup_rejects_traversal_and_duplicate_ids_and_sanitizes_android_urls() {
        for fmt in [DESKTOP_BACKUP_FORMAT, ANDROID_BACKUP_FORMAT] {
            let traversal_profile = json!({
                "format": fmt,
                "version": 1,
                "profiles": [{ "id": "../../evil", "name": "Evil" }]
            })
            .to_string();
            assert!(
                normalize_mobile_backup_json(&traversal_profile).is_err(),
                "format {fmt} must reject traversal profile id"
            );

            let traversal_theme = json!({
                "format": fmt,
                "version": 1,
                "profiles": [],
                "customThemes": [{
                    "id": "../../evil",
                    "name": "Evil Theme",
                    "mode": "dark",
                    "colors": { "--primary": "#ffffff" }
                }]
            })
            .to_string();
            assert!(
                normalize_mobile_backup_json(&traversal_theme).is_err(),
                "format {fmt} must reject traversal theme id"
            );

            let dup_profile = json!({
                "format": fmt,
                "version": 1,
                "profiles": [
                    { "id": "P1", "name": "One" },
                    { "id": "p1", "name": "Two" }
                ]
            })
            .to_string();
            assert!(
                normalize_mobile_backup_json(&dup_profile).is_err(),
                "format {fmt} must reject duplicate profile ids"
            );

            let dup_theme = json!({
                "format": fmt,
                "version": 1,
                "profiles": [],
                "customThemes": [
                    { "id": "Neon", "name": "One", "mode": "dark", "colors": { "--primary": "#fff" } },
                    { "id": "neon", "name": "Two", "mode": "dark", "colors": { "--primary": "#000" } }
                ]
            })
            .to_string();
            assert!(
                normalize_mobile_backup_json(&dup_theme).is_err(),
                "format {fmt} must reject duplicate theme ids"
            );
        }

        let android_urls = json!({
            "format": ANDROID_BACKUP_FORMAT,
            "version": 1,
            "settings": { "delayTestUrl": "http://127.0.0.1:9090/secret" },
            "profiles": [{
                "id": "safe-1",
                "name": "Safe",
                "supportUrl": "javascript:alert(1)",
                "homeUrl": "http://127.0.0.1/home",
                "logo": "http://169.254.169.254/logo.png",
                "background": "https://cdn.example.com/evil.svg"
            }]
        })
        .to_string();
        let out: Value =
            serde_json::from_str(&normalize_mobile_backup_json(&android_urls).unwrap()).unwrap();
        assert_eq!(out["settings"]["delayTestUrl"], DEFAULT_DELAY_TEST_URL);
        assert!(out["profiles"][0]["supportUrl"].is_null());
        assert!(out["profiles"][0]["homeUrl"].is_null());
        assert!(out["profiles"][0]["logo"].is_null());
        assert!(out["profiles"][0]["background"].is_null());
    }
}
