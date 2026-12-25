use super::{decode_base64, decode_url, json_str, parse_proxy_uri};
use crate::models::{QuotaHealth, SubscriptionHealth, SubscriptionUserinfo, BUILTIN_OUTBOUNDS};
use crate::settings::DEFAULT_DELAY_TEST_URL;
use anyhow::{bail, Result};
use reqwest::header::HeaderMap;
use reqwest::Url;
use ring::hmac;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::time::{SystemTime, UNIX_EPOCH};

/// Deep-link URI schemes accepted for one-click subscription import.
pub const DEEP_LINK_SCHEMES: &[&str] = &[
    "clash://",
    "clash-meta://",
    "clashmeta://",
    "mihomo://",
    "qzyrium://",
];

/// Returns `true` if `raw` begins with a supported Clash/Mihomo/Qzyrium deep-link scheme.
pub fn is_deep_link_url(raw: &str) -> bool {
    let lower = raw.trim().to_ascii_lowercase();
    DEEP_LINK_SCHEMES
        .iter()
        .any(|scheme| lower.starts_with(scheme))
}

#[derive(Clone, Debug, Default)]
pub struct SubscriptionMetadata {
    pub provider_name: Option<String>,
    pub user_info: Option<SubscriptionUserinfo>,
    pub server_interval: Option<u32>,
    pub profile_logo: Option<String>,
    pub profile_background: Option<String>,
    pub announce: Option<String>,
    pub support_url: Option<String>,
    pub display_mode: Option<String>,
    pub protocols_hidden: Option<bool>,
    pub device_status: Option<String>,
}

fn is_clash_yaml(content: &str) -> bool {
    let Ok(Value::Object(parsed)) = crate::config_builder::parse_yaml_to_json(content) else {
        return false;
    };
    [
        "proxies",
        "proxy-providers",
        "proxy-groups",
        "rule-providers",
        "rules",
    ]
    .iter()
    .any(|key| parsed.contains_key(*key))
}

#[derive(Clone, Debug)]
pub struct SubscriptionConvertOptions {
    pub include_auto_group: bool,
    pub auto_interval_secs: u64,
    pub auto_max_candidates: Option<usize>,
}

impl Default for SubscriptionConvertOptions {
    fn default() -> Self {
        Self {
            include_auto_group: true,
            auto_interval_secs: 300,
            auto_max_candidates: None,
        }
    }
}

pub fn convert_subscription(content: &str) -> Result<String> {
    convert_subscription_with_options(content, &SubscriptionConvertOptions::default())
}

pub fn convert_subscription_with_options(
    content: &str,
    opts: &SubscriptionConvertOptions,
) -> Result<String> {
    let content = content.strip_prefix('\u{feff}').unwrap_or(content);
    if is_clash_yaml(content) {
        return Ok(content.into());
    }
    let decoded = decode_base64(content);
    if let Some(ref decoded_str) = decoded {
        let cleaned_decoded = decoded_str.strip_prefix('\u{feff}').unwrap_or(decoded_str);
        if is_clash_yaml(cleaned_decoded) {
            return Ok(cleaned_decoded.to_string());
        }
    }
    let candidate = decoded.as_deref().unwrap_or(content);
    let mut nodes: Vec<Value> = candidate.lines().filter_map(parse_proxy_uri).collect();
    if nodes.is_empty() {
        bail!("No supported proxy URIs or Clash configuration found");
    }

    let mut names: Vec<Value> = Vec::with_capacity(nodes.len());
    let builtin_names = || {
        BUILTIN_OUTBOUNDS
            .iter()
            .copied()
            .chain(std::iter::once("GLOBAL"))
            .map(str::to_ascii_uppercase)
    };
    let mut reserved: HashSet<String> = builtin_names().collect();
    for node in &nodes {
        reserved.insert(json_str(node, "name").trim().to_ascii_uppercase());
    }
    let mut seen: HashSet<String> = builtin_names().collect();
    for node in &mut nodes {
        let base_name = json_str(node, "name").trim().to_string();
        let mut name = base_name.clone();
        if !seen.insert(name.to_ascii_uppercase()) {
            let mut suffix = 2usize;
            loop {
                let candidate = format!("{} ({})", base_name, suffix);
                let upper = candidate.to_ascii_uppercase();
                if !reserved.contains(&upper) && seen.insert(upper.clone()) {
                    reserved.insert(upper);
                    name = candidate;
                    break;
                }
                suffix += 1;
            }
        }
        node["name"] = json!(name);
        names.push(json!(name));
    }

    let pick_unique_group = |primary: &str, fallback: &str, used: &mut HashSet<String>| -> String {
        if !used.contains(&primary.to_ascii_uppercase()) {
            used.insert(primary.to_ascii_uppercase());
            return primary.to_string();
        }
        if !used.contains(&fallback.to_ascii_uppercase()) {
            used.insert(fallback.to_ascii_uppercase());
            return fallback.to_string();
        }
        let mut idx = 2usize;
        loop {
            let cand = format!("{}-{}", fallback, idx);
            if !used.contains(&cand.to_ascii_uppercase()) {
                used.insert(cand.to_ascii_uppercase());
                return cand;
            }
            idx += 1;
        }
    };
    let select = pick_unique_group("PROXY", "QZYRIUM-PROXY", &mut seen);

    let proxy_groups = if opts.include_auto_group {
        let auto = pick_unique_group("AUTO", "QZYRIUM-AUTO", &mut seen);
        let interval = opts.auto_interval_secs.clamp(60, 86_400);
        let auto_proxies: Vec<Value> = match opts.auto_max_candidates {
            Some(max) if max > 0 && max < names.len() => names[..max].to_vec(),
            _ => names.clone(),
        };
        let mut options = vec![json!(auto)];
        options.extend(names.clone());
        let mut auto_group = json!({
            "name": auto,
            "type": "url-test",
            "url": DEFAULT_DELAY_TEST_URL,
            "interval": interval,
            "tolerance": 50,
            "proxies": auto_proxies,
        });
        if interval >= 600 {
            auto_group["lazy"] = json!(true);
        }
        vec![
            json!({"name": select, "type": "select", "proxies": options}),
            auto_group,
        ]
    } else {
        vec![json!({"name": select, "type": "select", "proxies": names})]
    };

    Ok(serde_yaml::to_string(&json!({
        "proxies": nodes,
        "proxy-groups": proxy_groups,
        "rules": [format!("MATCH,{}", select)]
    }))?)
}

fn decode_header_text(raw: &str) -> String {
    let trimmed = raw.trim();
    let decoded = if let Some(b64) = trimmed
        .strip_prefix("base64:")
        .or_else(|| trimmed.strip_prefix("BASE64:"))
    {
        decode_base64(b64).unwrap_or_else(|| decode_url(trimmed))
    } else {
        decode_url(trimmed)
    };
    decoded
        .chars()
        .filter(|c| !c.is_control() || *c == '\n')
        .collect::<String>()
        .trim()
        .to_string()
}

fn header_str(headers: &HeaderMap, names: &[&str]) -> Option<String> {
    for name in names {
        if let Some(val) = headers.get(*name).and_then(|v| v.to_str().ok()) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

fn header_bool(headers: &HeaderMap, names: &[&str]) -> Option<bool> {
    header_str(headers, names)
        .map(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
}

fn parse_content_disposition_filename(cd: &str) -> Option<String> {
    let lower = cd.to_ascii_lowercase();
    for (marker, strip_charset) in [("filename*=", true), ("filename=", false)] {
        if let Some(idx) = lower.find(marker) {
            let rest = &cd[idx + marker.len()..];
            let val = rest
                .split(';')
                .next()
                .unwrap_or("")
                .trim()
                .trim_matches('"');
            let cleaned = if strip_charset {
                val.strip_prefix("UTF-8''")
                    .or_else(|| val.strip_prefix("utf-8''"))
                    .unwrap_or(val)
            } else {
                val
            };
            let decoded = decode_url(cleaned);
            let stem = decoded
                .trim_end_matches(".yaml")
                .trim_end_matches(".yml")
                .trim();
            if !stem.is_empty() {
                return Some(stem.to_string());
            }
        }
    }
    None
}

pub fn parse_metadata(headers: &HeaderMap) -> SubscriptionMetadata {
    let user_info = headers
        .get("subscription-userinfo")
        .and_then(|v| v.to_str().ok())
        .and_then(|raw| {
            let mut ui = SubscriptionUserinfo::default();
            let mut found = false;
            for field in raw.split(';') {
                let Some((name, value)) = field.trim().split_once('=') else {
                    continue;
                };
                let Some(val) = value.trim().parse::<u64>().ok() else {
                    continue;
                };
                match name.trim().to_ascii_lowercase().as_str() {
                    "upload" => {
                        ui.upload = Some(val);
                        found = true;
                    }
                    "download" => {
                        ui.download = Some(val);
                        found = true;
                    }
                    "total" => {
                        ui.total = Some(val);
                        found = true;
                    }
                    "expire" => {
                        ui.expire = Some(val);
                        found = true;
                    }
                    _ => {}
                }
            }
            if found {
                Some(ui)
            } else {
                None
            }
        });

    let provider_name = header_str(headers, &["profile-title", "x-profile-title"])
        .map(|s| decode_header_text(&s))
        .filter(|s| !s.is_empty())
        .or_else(|| {
            header_str(headers, &["content-disposition"])
                .and_then(|cd| parse_content_disposition_filename(&cd))
        });

    let server_interval = header_str(headers, &["profile-update-interval"])
        .and_then(|s| s.parse::<u32>().ok())
        .map(|hours| hours.clamp(1, 720).saturating_mul(60)); // Mihomo/Clash header is in hours -> minutes

    let profile_logo = header_str(
        headers,
        &[
            "profile-logo",
            "x-profile-logo",
            "profile-icon",
            "x-profile-icon",
        ],
    )
    .filter(|u| {
        let trimmed = u.trim();
        if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
            return false;
        }
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("https://") {
            trimmed.len() <= 2048
                && reqwest::Url::parse(trimmed).ok().is_some_and(|parsed| {
                    parsed.username().is_empty()
                        && parsed.password().is_none()
                        && crate::net::validate_external_url(&parsed, false).is_ok()
                })
        } else if lower.starts_with("data:image/") {
            trimmed.len() <= 1024 * 1024
        } else {
            false
        }
    });

    let profile_background = header_str(
        headers,
        &[
            "profile-background",
            "x-profile-background",
            "page-background",
            "x-page-background",
            "background-image",
            "x-background-image",
        ],
    )
    .and_then(|u| {
        let trimmed = u.trim().to_string();
        crate::background::validate_background_url(&trimmed)
            .ok()
            .map(|parsed| parsed.to_string())
    });

    let announce = header_str(headers, &["announce", "profile-announce", "x-announce"])
        .map(|s| decode_header_text(&s))
        .filter(|s| !s.is_empty());

    let support_url = header_str(headers, &["support-url", "profile-web-page-url"])
        .filter(|u| crate::net::validate_external_open_url(u).is_ok());

    let display_mode = header_str(
        headers,
        &["display-mode", "x-display-mode", "profile-display-mode"],
    )
    .and_then(|m| match m.to_ascii_lowercase().as_str() {
        "single" | "simple" => Some("single".to_string()),
        "full" => Some("full".to_string()),
        _ => None,
    });

    let protocols_hidden = header_bool(
        headers,
        &[
            "protocols-hidden",
            "x-protocols-hidden",
            "profile-protocols-hidden",
        ],
    );

    let device_status = if header_bool(headers, &["x-hwid-max-devices-reached"]).unwrap_or(false) {
        Some("limit".to_string())
    } else if header_bool(headers, &["x-hwid-not-supported"]).unwrap_or(false) {
        Some("hwid".to_string())
    } else {
        None
    };

    SubscriptionMetadata {
        provider_name,
        user_info,
        server_interval,
        profile_logo,
        profile_background,
        announce,
        support_url,
        display_mode,
        protocols_hidden,
        device_status,
    }
}

/// Extract `#profile-title: ...` comment from YAML content as fallback name.
pub fn extract_yaml_comment_title(content: &str) -> Option<String> {
    for line in content.lines().take(12) {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix('#') {
            let rest = rest.trim();
            if let Some((k, v)) = rest.split_once(':') {
                if k.trim().eq_ignore_ascii_case("profile-title")
                    || k.trim().eq_ignore_ascii_case("name")
                {
                    let name = decode_header_text(v);
                    if !name.is_empty() {
                        return Some(name);
                    }
                }
            }
        }
    }
    None
}

/// Parse `clash://install-config?url=...&name=...`, `clash-meta://...`, `clashmeta://...`,
/// `mihomo://...`, `qzyrium://...` deep links.
pub fn parse_clash_deep_link(raw: &str) -> Option<(String, Option<String>)> {
    let trimmed = raw.trim();
    if !is_deep_link_url(trimmed) {
        return None;
    }
    let parsed = Url::parse(trimmed).ok()?;
    let mut sub_url: Option<String> = None;
    let mut name: Option<String> = None;
    for (k, v) in parsed.query_pairs() {
        match k.as_ref() {
            "url" => sub_url = Some(v.into_owned()),
            "name" => {
                let n = v.trim().to_string();
                if !n.is_empty() {
                    name = Some(n);
                }
            }
            _ => {}
        }
    }
    let u = sub_url?;
    let sub_parsed = Url::parse(&u).ok()?;
    if !sub_parsed.username().is_empty() || sub_parsed.password().is_some() {
        return None;
    }
    crate::net::validate_external_url(&sub_parsed, true).ok()?;
    Some((u, name))
}

/// Strict heuristic matching Electron's `isProbableSubscriptionUrl` so clipboard auto-detect avoids false positives.
pub fn is_probable_subscription_url(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 2048 || trimmed.contains(char::is_whitespace) {
        return false;
    }
    if parse_clash_deep_link(trimmed).is_some() {
        return true;
    }
    let Ok(parsed) = Url::parse(trimmed) else {
        return false;
    };
    if crate::net::validate_external_url(&parsed, true).is_err() {
        return false;
    }
    let host_l = parsed.host_str().unwrap_or("").to_ascii_lowercase();

    let path_l = parsed.path().to_ascii_lowercase();
    let query_l = parsed.query().unwrap_or("").to_ascii_lowercase();

    // Common subscription markers
    let markers = [
        "/sub/",
        "/sub",
        "/subscribe",
        "/subscription",
        "/clash",
        "/mihomo",
        "/v2ray",
        "/link/",
        "/api/v1/client/subscribe",
        "token=",
        "flag=clash",
        "flag=meta",
        ".yaml",
        ".yml",
    ];
    markers
        .iter()
        .any(|m| path_l.contains(m) || query_l.contains(m))
        || host_l.starts_with("sub.")
        || host_l.contains("vpn")
        || host_l.contains("clash")
}

/// Compute deterministic per-origin HMAC-SHA256 hardware device ID header (`x-hwid`).
pub fn compute_hwid_header(url_str: &str, machine_salt: &str) -> String {
    let origin = Url::parse(url_str)
        .map(|u| match u.port() {
            Some(port) => format!("{}://{}:{}", u.scheme(), u.host_str().unwrap_or(""), port),
            None => format!("{}://{}", u.scheme(), u.host_str().unwrap_or("")),
        })
        .unwrap_or_else(|_| url_str.to_string());
    let key = hmac::Key::new(hmac::HMAC_SHA256, machine_salt.as_bytes());
    hex::encode(hmac::sign(&key, origin.as_bytes()).as_ref())
}

/// Compute subscription quota/expiry health matching Electron's `subscription-health.ts`.
pub fn compute_subscription_health(
    info: &SubscriptionUserinfo,
    runtime_vpn_delta: u64,
) -> SubscriptionHealth {
    let base_used = info
        .upload
        .unwrap_or(0)
        .saturating_add(info.download.unwrap_or(0));
    let used = base_used.saturating_add(runtime_vpn_delta);
    let total = info.total.unwrap_or(0);
    let remaining = total.saturating_sub(used);
    let percent = if total > 0 {
        ((used as f64 / total as f64) * 100.0).clamp(0.0, 100.0)
    } else {
        0.0
    };
    let quota_state = if total > 0 {
        if used >= total {
            Some(QuotaHealth::Exhausted)
        } else if percent >= 90.0 {
            Some(QuotaHealth::Near)
        } else {
            Some(QuotaHealth::Normal)
        }
    } else {
        None
    };

    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let (days_remaining, is_expired, is_expiring_soon) = match info.expire {
        Some(raw_exp) if raw_exp > 0 => {
            let exp_secs = if raw_exp > 10_000_000_000 {
                (raw_exp / 1000) as i64
            } else {
                raw_exp as i64
            };
            let diff = exp_secs - now_secs;
            if diff <= 0 {
                (Some(0), true, false)
            } else {
                let days = (diff + 86399) / 86400;
                (Some(days), false, days <= 3)
            }
        }
        _ => (None, false, false),
    };

    SubscriptionHealth {
        used,
        total,
        remaining,
        percent,
        quota_state,
        days_remaining,
        is_expired,
        is_expiring_soon,
    }
}

#[cfg(test)]
mod deep_link_tests {
    use super::*;

    #[test]
    fn parse_clash_deep_link_accepts_public_and_rejects_ssrf_and_credentials() {
        assert_eq!(
            parse_clash_deep_link(
                "clash://install-config?url=https%3A%2F%2Fexample.com%2Fsub&name=MyVPN"
            ),
            Some((
                "https://example.com/sub".to_string(),
                Some("MyVPN".to_string())
            ))
        );
        assert_eq!(
            parse_clash_deep_link("clash://install-config?url=http%3A%2F%2F127.0.0.1%3A9095%2Fsub"),
            None
        );
        assert_eq!(
            parse_clash_deep_link("clash://install-config?url=https%3A%2F%2F192.168.1.1%2Fsub"),
            None
        );
        assert_eq!(
            parse_clash_deep_link(
                "clash://install-config?url=https%3A%2F%2Fuser%3Apass%40example.com%2Fsub"
            ),
            None
        );
    }
}
