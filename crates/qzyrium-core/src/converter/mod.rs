mod emoji;
mod logos;
mod offline_proxies;
mod subscription;
mod uri;

pub use emoji::{
    country_flag, download_emoji_svg, emoji_cache_path, emoji_hex_id, flag_code,
    split_emoji_segments,
};
pub use logos::{download_profile_logo, logo_cache_path};
pub use offline_proxies::parse_offline_proxies;
pub use subscription::{
    compute_hwid_header, compute_subscription_health, convert_subscription,
    convert_subscription_with_options, extract_yaml_comment_title, is_deep_link_url,
    is_probable_subscription_url, parse_clash_deep_link, parse_metadata,
    SubscriptionConvertOptions, SubscriptionMetadata, DEEP_LINK_SCHEMES,
};
pub use uri::parse_proxy_uri;

use base64::{engine::general_purpose, Engine};
use serde_json::Value;

pub(crate) fn decode_base64_bytes(raw: &str) -> Option<Vec<u8>> {
    let text: String = raw.chars().filter(|ch| !ch.is_whitespace()).collect();
    let text = text.trim_end_matches('=');
    general_purpose::STANDARD_NO_PAD
        .decode(text)
        .or_else(|_| general_purpose::URL_SAFE_NO_PAD.decode(text))
        .ok()
}

pub fn decode_base64(raw: &str) -> Option<String> {
    let bytes = decode_base64_bytes(raw)?;
    let value = String::from_utf8(bytes).ok()?;
    if value.is_empty()
        || value
            .chars()
            .any(|ch| ch.is_control() && !['\n', '\r', '\t'].contains(&ch))
    {
        return None;
    }
    Some(value)
}

pub(super) fn decode_url(value: &str) -> String {
    urlencoding::decode(value)
        .map(|value| value.into_owned())
        .unwrap_or_else(|_| value.into())
}

pub(super) fn json_str<'a>(value: &'a Value, name: &str) -> &'a str {
    value[name].as_str().unwrap_or("")
}

pub(super) fn json_number(value: &Value, fallback: u64) -> u64 {
    value
        .as_u64()
        .or_else(|| value.as_str().and_then(|v| v.parse().ok()))
        .unwrap_or(fallback)
}
