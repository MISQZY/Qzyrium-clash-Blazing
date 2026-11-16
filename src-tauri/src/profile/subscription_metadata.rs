use super::models::SubscriptionUserinfo;
use base64::{engine::general_purpose, Engine};
use reqwest::header::HeaderMap;

#[derive(Clone, Debug, Default)]
pub struct SubscriptionMetadata {
    pub provider_name: Option<String>,
    pub user_info: Option<SubscriptionUserinfo>,
    pub server_interval: Option<u32>,
    pub profile_logo: Option<String>,
    pub announce: Option<String>,
    pub support_url: Option<String>,
    pub device_status: Option<String>,
}

pub fn decode_base64(raw: &str) -> Option<String> {
    let text: String = raw.chars().filter(|ch| !ch.is_whitespace()).collect();
    let text = text.trim_end_matches('=');
    let bytes = general_purpose::STANDARD_NO_PAD.decode(text)
        .or_else(|_| general_purpose::URL_SAFE_NO_PAD.decode(text)).ok()?;
    let value = String::from_utf8(bytes).ok()?;
    if value.is_empty() || value.chars().any(|ch| ch.is_control() && !['\n', '\r', '\t'].contains(&ch)) { return None; }
    Some(value)
}

fn clean_name(value: &str) -> Option<String> {
    let value: String = value.chars().filter(|ch| !ch.is_control()).collect();
    let value = value.trim();
    if value.is_empty() || value.contains('\u{fffd}') { None } else { Some(value.into()) }
}

fn title(value: &str) -> Option<String> {
    if value.get(..7).is_some_and(|prefix| prefix.eq_ignore_ascii_case("base64:")) {
        clean_name(&decode_base64(value[7..].trim())?)
    } else { clean_name(value) }
}

fn header(headers: &HeaderMap, name: &str) -> Option<String> {
    String::from_utf8(headers.get(name)?.as_bytes().to_vec()).ok().map(|value| value.trim().into())
}

fn https_url(value: Option<String>) -> Option<String> {
    let value = value?;
    let parsed = reqwest::Url::parse(&value).ok()?;
    (parsed.scheme() == "https" && parsed.host_str().is_some()).then_some(value)
}

fn filename_title(raw: &str) -> Option<String> {
    let mut fields = Vec::new();
    let (mut start, mut quoted, mut escaped) = (0, false, false);
    for (index, ch) in raw.char_indices() {
        if escaped { escaped = false; continue; }
        match ch {
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            ';' if !quoted => { fields.push(&raw[start..index]); start = index + 1; }
            _ => {}
        }
    }
    fields.push(&raw[start..]);
    for extended in [true, false] {
        for field in &fields {
            let Some((key, value)) = field.trim().split_once('=') else { continue; };
            if !key.trim().eq_ignore_ascii_case(if extended { "filename*" } else { "filename" }) { continue; }
            let raw = value.trim().trim_matches('"');
            let decoded = if extended {
                let mut parts = raw.splitn(3, '\'');
                let encoding = parts.next()?;
                if !encoding.eq_ignore_ascii_case("utf-8") && !encoding.eq_ignore_ascii_case("us-ascii") { continue; }
                parts.next()?;
                match urlencoding::decode(parts.next()?) { Ok(value) => value.into_owned(), Err(_) => continue }
            } else { raw.replace("\\\"", "\"").replace("\\\\", "\\") };
            let lower = decoded.to_ascii_lowercase();
            let suffix = [".yaml", ".yml", ".json", ".txt"].iter().find(|suffix| lower.ends_with(**suffix));
            let name = suffix.map_or(decoded.as_str(), |suffix| &decoded[..decoded.len() - suffix.len()]);
            if let Some(name) = title(name) { return Some(name); }
        }
    }
    None
}

pub fn parse_metadata(headers: &HeaderMap, content: &str) -> SubscriptionMetadata {
    let mut user_info = SubscriptionUserinfo::default();
    if let Some(raw) = header(headers, "subscription-userinfo") {
        for field in raw.split(';') {
            let Some((name, value)) = field.trim().split_once('=') else { continue; };
            let Some(value) = value.trim().parse::<u64>().ok().filter(|value| *value <= 9_007_199_254_740_991) else { continue; };
            match name.trim().to_ascii_lowercase().as_str() {
                "upload" => user_info.upload = Some(value), "download" => user_info.download = Some(value),
                "total" => user_info.total = Some(value), "expire" => user_info.expire = Some(value), _ => {}
            }
        }
    }
    let has_info = [&user_info.upload, &user_info.download, &user_info.total, &user_info.expire].iter().any(|value| value.is_some());
    let provider_name = header(headers, "profile-title").and_then(|raw| title(&raw))
        .or_else(|| header(headers, "content-disposition").and_then(|raw| filename_title(&raw)))
        .or_else(|| content.lines().find_map(|line| {
            if line.starts_with(char::is_whitespace) { return None; }
            let line = line.strip_prefix('#').unwrap_or(line).trim_start();
            for key in ["profile-title:", "name:", "title:"] {
                if let Some(value) = line.strip_prefix(key).filter(|value| value.len() < 8192) {
                    if let Ok(value) = serde_yaml::from_str::<String>(value.trim()) { return title(&value); }
                }
            }
            None
        }));
    let announce = header(headers, "announce").or_else(|| header(headers, "profile-announce")).and_then(|raw| {
        let text = if raw.get(..7).is_some_and(|p| p.eq_ignore_ascii_case("base64:")) { decode_base64(raw[7..].trim())? }
            else { decode_base64(&raw).unwrap_or_else(|| urlencoding::decode(&raw).map(|v| v.into_owned()).unwrap_or(raw)) };
        (!text.trim().is_empty()).then(|| text.trim().to_string())
    });
    let enabled = |name| header(headers, name).is_some_and(|value| value.eq_ignore_ascii_case("true"));
    SubscriptionMetadata {
        provider_name,
        user_info: has_info.then_some(user_info),
        server_interval: header(headers, "profile-update-interval").and_then(|raw| raw.parse::<u32>().ok()).filter(|hours| (1..=720).contains(hours)).map(|hours| hours * 60),
        profile_logo: https_url(header(headers, "profile-logo")),
        support_url: https_url(header(headers, "support-url")),
        announce,
        device_status: if enabled("x-hwid-limit") || enabled("x-hwid-max-devices-reached") { Some("limit".into()) }
            else if enabled("x-hwid-not-supported") { Some("required".into()) } else { None },
    }
}
