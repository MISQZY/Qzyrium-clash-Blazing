use super::{err_json, ok_json, parse_optional_json_vec};
use qzyrium_core::converter::{
    extract_yaml_comment_title, parse_clash_deep_link, parse_metadata, parse_offline_proxies,
};
use qzyrium_core::models::ServiceCheckTarget;
use qzyrium_core::service_check::{
    classify_service_check_response, default_service_check_targets, remnawave_geocheck_targets,
    run_checks_via_proxy, validate_service_check_targets,
};
use qzyrium_core::{
    convert_subscription, convert_subscription_with_options, ActiveConfigBuilder, CustomRuleItem,
    SubscriptionConvertOptions, SubscriptionMetadata,
};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

pub fn checked_ports(mixed: i32, controller: i32) -> Option<(u16, u16)> {
    let ports = (u16::try_from(mixed).ok()?, u16::try_from(controller).ok()?);
    (ports.0 != 0 && ports.1 != 0 && ports.0 != ports.1).then_some(ports)
}

pub fn bridge_convert_subscription(input: &str) -> Result<String, String> {
    convert_subscription(input).map_err(|e| e.to_string())
}

pub fn bridge_convert_subscription_with_options(
    input: &str,
    include_auto_group: bool,
    auto_interval_secs: u64,
    auto_max_candidates: usize,
) -> Result<String, String> {
    let opts = SubscriptionConvertOptions {
        include_auto_group,
        auto_interval_secs,
        auto_max_candidates: (auto_max_candidates > 0).then_some(auto_max_candidates),
    };
    convert_subscription_with_options(input, &opts).map_err(|e| e.to_string())
}

pub fn bridge_build_config(
    profile_yaml: &str,
    mixed_port: i32,
    controller_port: i32,
) -> Result<String, String> {
    let (mixed, controller) = checked_ports(mixed_port, controller_port)
        .ok_or_else(|| "Invalid port range".to_string())?;
    let secret = qzyrium_core::settings::generate_controller_secret();
    let builder = ActiveConfigBuilder::new(mixed, controller, Some(secret), false);
    builder.render(profile_yaml).map_err(|e| e.to_string())
}

pub fn bridge_build_config_with_settings(
    profile_yaml: &str,
    settings_json: &str,
    custom_rules_json: &str,
) -> Result<String, String> {
    let parsed: Value = if settings_json.trim().is_empty() {
        Value::Object(Default::default())
    } else {
        serde_json::from_str(settings_json)
            .map_err(|e| format!("Invalid settings JSON: {e}"))?
    };
    let settings = qzyrium_core::settings::normalize_settings(&parsed)
        .map_err(|e| format!("Invalid settings: {e}"))?;
    let custom_rules: Vec<CustomRuleItem> =
        parse_optional_json_vec!(custom_rules_json, "customRules")?;
    ActiveConfigBuilder::from_settings(settings)
        .render_with_rules(profile_yaml, &custom_rules)
        .map_err(|e| e.to_string())
}

pub fn bridge_build_config_with_settings_result(
    profile_yaml: &str,
    settings_json: &str,
    custom_rules_json: &str,
) -> String {
    match bridge_build_config_with_settings(profile_yaml, settings_json, custom_rules_json) {
        Ok(yaml) => ok_json("yaml", json!(yaml)),
        Err(err) => err_json(err),
    }
}

pub fn bridge_parse_offline_proxies(
    profile_yaml: &str,
    run_dir: &str,
    selected_json: &str,
) -> String {
    let selected: HashMap<String, String> = serde_json::from_str(selected_json).unwrap_or_default();
    let dir = if run_dir.trim().is_empty() {
        Path::new("")
    } else {
        Path::new(run_dir)
    };
    let (groups, nodes) = parse_offline_proxies(profile_yaml, dir, &selected);
    serde_json::to_string(&json!({
        "groups": groups,
        "nodes": nodes,
    }))
    .unwrap_or_else(|_| r#"{"groups":[],"nodes":[]}"#.to_string())
}

pub fn bridge_parse_clash_deep_link(uri: &str) -> String {
    match parse_clash_deep_link(uri) {
        Some((url, name)) => serde_json::to_string(&json!({
            "ok": true,
            "url": url,
            "name": name,
        }))
        .unwrap_or_else(|_| r#"{"ok":false}"#.to_string()),
        None => r#"{"ok":false}"#.to_string(),
    }
}

pub(super) fn subscription_metadata_json(
    meta: &SubscriptionMetadata,
    comment_title: Option<String>,
) -> Value {
    let title = meta.provider_name.clone().or_else(|| comment_title.clone());
    let user_info = meta.user_info.as_ref();
    let clamp_i64 = |v: u64| v.min(i64::MAX as u64);

    json!({
        "title": title,
        "commentTitle": comment_title,
        "upload": user_info.and_then(|u| u.upload).map(clamp_i64),
        "download": user_info.and_then(|u| u.download).map(clamp_i64),
        "total": user_info.and_then(|u| u.total).map(clamp_i64),
        "expire": user_info.and_then(|u| u.expire).map(clamp_i64),
        "updateInterval": meta.server_interval,
        "profileLogo": meta.profile_logo,
        "profileBackground": meta.profile_background,
        "announce": meta.announce,
        "supportUrl": meta.support_url,
        "displayMode": meta.display_mode,
        "protocolsHidden": meta.protocols_hidden,
        "deviceStatus": meta.device_status,
    })
}

pub fn bridge_parse_subscription_metadata(headers_json: &str, yaml_content: &str) -> String {
    let mut headers = HeaderMap::new();
    if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(headers_json) {
        for (k, v) in map {
            let raw_val = match v {
                Value::String(s) => Some(s),
                Value::Array(arr) => arr.into_iter().find_map(|el| match el {
                    Value::String(s) if !s.trim().is_empty() => Some(s),
                    _ => None,
                }),
                _ => None,
            };
            let Some(val) = raw_val else { continue };
            let trimmed_val = val.trim();
            if trimmed_val.is_empty() {
                continue;
            }
            let lower_name = k.trim().to_ascii_lowercase();
            let Ok(name) = HeaderName::from_bytes(lower_name.as_bytes()) else {
                continue;
            };
            let Ok(value) = HeaderValue::from_str(trimmed_val) else {
                continue;
            };
            headers.insert(name, value);
        }
    }

    if !headers.contains_key("profile-logo") && !headers.contains_key("x-profile-logo") {
        if let Some(icon) = headers
            .get("profile-icon")
            .or_else(|| headers.get("x-profile-icon"))
            .cloned()
        {
            headers.insert(HeaderName::from_static("profile-logo"), icon);
        }
    }

    let meta = parse_metadata(&headers);
    let comment_title = extract_yaml_comment_title(yaml_content);
    serde_json::to_string(&subscription_metadata_json(&meta, comment_title))
        .unwrap_or_else(|_| "{}".to_string())
}

/// Parses, normalizes, and validates settings JSON via `qzyrium_core::settings::normalize_settings`.
pub fn bridge_sanitize_settings_json(raw_json: &str) -> String {
    let val: Value = match serde_json::from_str(raw_json) {
        Ok(v) => v,
        Err(e) => return err_json(format!("Invalid settings JSON: {e}")),
    };
    match qzyrium_core::settings::normalize_settings(&val) {
        Ok(normalized) => ok_json("settings", normalized),
        Err(e) => err_json(e.to_string()),
    }
}

pub fn bridge_service_check_presets() -> String {
    serde_json::to_string(&json!({
        "geocheck": remnawave_geocheck_targets(),
        "default": default_service_check_targets(),
    }))
    .unwrap_or_else(|_| r#"{"geocheck":[],"default":[]}"#.to_string())
}

pub fn bridge_classify_service_check(
    target_json: &str,
    status_code: u16,
    body: &str,
    final_url: &str,
    region_hint: &str,
) -> String {
    let target: ServiceCheckTarget = match serde_json::from_str(target_json) {
        Ok(t) => t,
        Err(e) => return err_json(format!("Invalid target JSON: {e}")),
    };
    let hint = (!region_hint.trim().is_empty()).then(|| region_hint.trim().to_ascii_uppercase());
    let result = classify_service_check_response(&target, status_code, body, final_url, hint);
    serde_json::to_string(&result).unwrap_or_else(|_| "{}".to_string())
}

/// Run service checks via the local mixed proxy on `127.0.0.1:{mixed_port}`.
///
/// `node_name` is reserved for FFI signature compatibility and is currently ignored because no
/// Mihomo controller client is passed across the mobile bridge; checks test the active selection.
pub fn bridge_run_service_checks(
    mixed_port: u16,
    node_name: &str,
    targets_json: &str,
) -> Result<String, String> {
    let _ = node_name;
    if mixed_port == 0 {
        return Err("Invalid mixed port: 0".to_string());
    }
    let trimmed = targets_json.trim();
    let targets: Vec<ServiceCheckTarget> =
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("geocheck") {
            remnawave_geocheck_targets()
        } else if trimmed.eq_ignore_ascii_case("default") {
            default_service_check_targets()
        } else {
            serde_json::from_str(trimmed).map_err(|e| format!("Invalid targets JSON: {e}"))?
        };

    validate_service_check_targets(&targets).map_err(|e| e.to_string())?;

    let (ip_info, results) = super::run_blocking_async(
        Duration::from_secs(45),
        "Service checks",
        async move {
            run_checks_via_proxy(mixed_port, &targets)
                .await
                .map_err(|e| e.to_string())
        },
    )??;

    serde_json::to_string(&json!({
        "ok": true,
        "ipInfo": ip_info,
        "results": results,
    }))
    .map_err(|e| e.to_string())
}

pub fn bridge_run_service_checks_result(
    mixed_port: u16,
    node_name: &str,
    targets_json: &str,
) -> String {
    match bridge_run_service_checks(mixed_port, node_name, targets_json) {
        Ok(payload) => payload,
        Err(e) => err_json(e),
    }
}
