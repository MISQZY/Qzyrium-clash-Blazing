use super::config::subscription_metadata_json;
use super::{err_json, ok_json, run_blocking_async, SERIALIZATION_ERROR_JSON};
use qzyrium_core::converter::{download_profile_logo, extract_yaml_comment_title};
use qzyrium_core::geo::fetch_direct_origin;
use qzyrium_core::net::{is_security_policy_error, validate_external_url};
use qzyrium_core::profile_manager::fetch_remote_subscription_with_salt_and_convert_options;
use qzyrium_core::{
    download_and_sanitize_background, validate_background_url, ProfileFetchOptions,
    SubscriptionConvertOptions,
};
use reqwest::Url;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::time::Duration;

fn subscription_err_json(msg: &str, security_policy: bool) -> String {
    if security_policy {
        serde_json::to_string(&json!({
            "ok": false,
            "securityPolicy": true,
            "error": msg,
        }))
        .unwrap_or_else(|_| SERIALIZATION_ERROR_JSON.to_string())
    } else {
        err_json(msg)
    }
}

fn parse_local_proxy_endpoint(proxy_url: &str) -> Result<Option<(String, u16)>, String> {
    let trimmed = proxy_url.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.bytes().all(|b| b.is_ascii_digit()) {
        let port = trimmed
            .parse::<u16>()
            .map_err(|_| format!("Invalid local proxy port: {trimmed}"))?;
        if port == 0 {
            return Err("Invalid local proxy port: 0".to_string());
        }
        return Ok(Some(("127.0.0.1".to_string(), port)));
    }
    let parsed = Url::parse(trimmed).map_err(|e| format!("Invalid local proxy URL: {e}"))?;
    if parsed.scheme() != "http" {
        return Err("Local proxy URL must use http://".to_string());
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("Local proxy URL must not contain embedded credentials".to_string());
    }
    let host = parsed
        .host_str()
        .map(|h| h.trim_matches(['[', ']']).to_ascii_lowercase())
        .unwrap_or_default();
    if !matches!(host.as_str(), "127.0.0.1" | "localhost" | "::1") {
        return Err("Local proxy URL must point to a loopback address".to_string());
    }
    let port = parsed
        .port()
        .filter(|&p| p != 0)
        .ok_or_else(|| "Local proxy URL must specify a non-zero port".to_string())?;
    Ok(Some((host, port)))
}

pub(super) fn parse_local_proxy_port(proxy_url: &str) -> Result<Option<u16>, String> {
    Ok(parse_local_proxy_endpoint(proxy_url)?.map(|(_, p)| p))
}

pub(super) fn normalize_local_proxy_url(proxy_url: &str) -> Result<Option<String>, String> {
    Ok(parse_local_proxy_endpoint(proxy_url)?.map(|(host, port)| {
        if host == "::1" {
            format!("http://[::1]:{port}")
        } else {
            format!("http://127.0.0.1:{port}")
        }
    }))
}

/// Fetches the caller's real direct origin geolocation (intentionally bypassing any proxy).
pub fn bridge_fetch_direct_origin() -> String {
    match run_blocking_async(
        Duration::from_secs(15),
        "Direct origin lookup",
        fetch_direct_origin(),
    ) {
        Ok(Some(pt)) => match serde_json::to_value(pt) {
            Ok(val) => ok_json("origin", val),
            Err(_) => err_json("Serialization failed"),
        },
        Ok(None) => err_json("Direct origin unavailable"),
        Err(e) => err_json(e),
    }
}

/// Fetches and parses a remote subscription URL with optional User-Agent, HWID salt, and local
/// loopback HTTP proxy (`http://127.0.0.1:<port>` or bare port).
pub fn bridge_fetch_subscription(
    url: &str,
    user_agent: &str,
    hwid_salt: &str,
    proxy_url: &str,
) -> String {
    bridge_fetch_subscription_with_options(url, user_agent, hwid_salt, proxy_url, true, 300, 0)
}

pub fn bridge_fetch_subscription_with_options(
    url: &str,
    user_agent: &str,
    hwid_salt: &str,
    proxy_url: &str,
    include_auto_group: bool,
    auto_interval_secs: u64,
    auto_max_candidates: usize,
) -> String {
    let url_trimmed = url.trim();
    if url_trimmed.is_empty() {
        return err_json("Subscription URL must not be empty");
    }
    // Validate synchronously so malformed/SSRF URLs fail immediately without spawning async work.
    let parsed_url = match Url::parse(url_trimmed) {
        Ok(u) => u,
        Err(e) => return err_json(format!("Invalid subscription URL: {e}")),
    };
    if let Err(err) = validate_external_url(&parsed_url, false) {
        return subscription_err_json(&err.to_string(), is_security_policy_error(&err));
    }
    let proxy_port = match parse_local_proxy_port(proxy_url) {
        Ok(p) => p,
        Err(e) => return err_json(e),
    };

    let ua_trimmed = user_agent.trim();
    let salt_trimmed = hwid_salt.trim();
    let opts = ProfileFetchOptions {
        custom_ua: (!ua_trimmed.is_empty()).then(|| ua_trimmed.to_string()),
        default_ua: None,
        send_hwid: !salt_trimmed.is_empty(),
        update_via_proxy: proxy_port.is_some(),
        proxy_port,
        timeout_secs: Some(40),
    };
    let url_owned = parsed_url.to_string();
    let salt_owned = (!salt_trimmed.is_empty()).then(|| salt_trimmed.to_string());
    let convert_opts = SubscriptionConvertOptions {
        include_auto_group,
        auto_interval_secs,
        auto_max_candidates: (auto_max_candidates > 0).then_some(auto_max_candidates),
    };

    let result = run_blocking_async(
        Duration::from_secs(45),
        "Fetch subscription",
        async move {
            fetch_remote_subscription_with_salt_and_convert_options(
                &url_owned,
                &opts,
                salt_owned.as_deref(),
                &convert_opts,
            )
            .await
            .map_err(|e| (is_security_policy_error(&e), e.to_string()))
        },
    );

    match result {
        Ok(Ok((yaml, meta))) => {
            let comment_title = extract_yaml_comment_title(&yaml);
            let metadata = subscription_metadata_json(&meta, comment_title);
            serde_json::to_string(&json!({
                "ok": true,
                "yaml": yaml,
                "metadata": metadata,
            }))
            .unwrap_or_else(|_| SERIALIZATION_ERROR_JSON.to_string())
        }
        Ok(Err((is_policy, msg))) => subscription_err_json(&msg, is_policy),
        Err(msg) => err_json(msg),
    }
}

/// Downloads (or decodes `data:image/...;base64,...`) and caches a profile logo inside `cache_dir`.
pub fn bridge_fetch_profile_logo(url: &str, cache_dir: &str) -> String {
    let url_trimmed = url.trim();
    if url_trimmed.is_empty() {
        return err_json("Logo URL must not be empty");
    }
    let dir_trimmed = cache_dir.trim();
    if dir_trimmed.is_empty() {
        return err_json("Cache directory must not be empty");
    }
    let lower = url_trimmed.to_ascii_lowercase();
    if !lower.starts_with("data:image/") {
        if !lower.starts_with("https://") {
            return err_json(
                "Unsupported profile logo URL scheme (only https:// and data:image/ are allowed)",
            );
        }
        let parsed = match Url::parse(url_trimmed) {
            Ok(u) => u,
            Err(e) => return err_json(format!("Invalid profile logo URL: {e}")),
        };
        if let Err(err) = validate_external_url(&parsed, false) {
            return err_json(err.to_string());
        }
    }

    let url_owned = url_trimmed.to_string();
    let dir_owned = PathBuf::from(dir_trimmed);
    match run_blocking_async(Duration::from_secs(20), "Fetch profile logo", async move {
        download_profile_logo(&url_owned, &dir_owned)
            .await
            .map_err(|e| e.to_string())
    }) {
        Ok(Ok(path)) => ok_json("path", Value::String(path.to_string_lossy().into_owned())),
        Ok(Err(msg)) => err_json(msg),
        Err(msg) => err_json(msg),
    }
}

/// Downloads, validates, and re-encodes a remote `https://` background image into `cache_dir`.
pub fn bridge_download_and_sanitize_background(
    url: &str,
    cache_dir: &str,
    fallback_proxy: &str,
) -> String {
    let url_trimmed = url.trim();
    if url_trimmed.is_empty() {
        return err_json("Background URL must not be empty");
    }
    let dir_trimmed = cache_dir.trim();
    if dir_trimmed.is_empty() {
        return err_json("Cache directory must not be empty");
    }
    // Validate synchronously so invalid/SSRF/non-raster URLs fail immediately without network I/O.
    if let Err(err) = validate_background_url(url_trimmed) {
        return err_json(err.to_string());
    }

    let url_owned = url_trimmed.to_string();
    let dir_owned = PathBuf::from(dir_trimmed);
    let proxy_owned = match normalize_local_proxy_url(fallback_proxy) {
        Ok(p) => p,
        Err(e) => return err_json(e),
    };
    match run_blocking_async(
        Duration::from_secs(30),
        "Download background",
        async move {
            download_and_sanitize_background(&url_owned, &dir_owned, proxy_owned.as_deref())
                .await
                .map_err(|e| e.to_string())
        },
    ) {
        Ok(Ok(path)) => ok_json("path", Value::String(path.to_string_lossy().into_owned())),
        Ok(Err(msg)) => err_json(msg),
        Err(msg) => err_json(msg),
    }
}
