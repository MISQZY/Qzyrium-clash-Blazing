//! Platform-agnostic, host-testable mobile bridge backed by `qzyrium-core`.
//!
//! Both Android JNI ([`crate::android`]) and iOS/macOS C-ABI ([`crate::ios`])
//! delegate to these functions so all parsing, validation, config rendering,
//! and JSON serialization logic is shared and unit-testable on host platforms.

use qzyrium_core::converter::{
    extract_yaml_comment_title, parse_clash_deep_link, parse_metadata, parse_offline_proxies,
};
use qzyrium_core::geo::{
    lookup_country_center, parse_profile_header_fast, resolve_globe_chains, LocalGeoIp,
};
use qzyrium_core::log_format::{
    parse_connection_log_parts, parse_mihomo_log_line, ConnectionLogPartKind,
};
use qzyrium_core::models::{GlobePoint, ProxyGroup, ProxyNode, VpnMode};
use qzyrium_core::rule_editor::{
    collect_proxy_groups_from_yaml, merge_rule_overrides, parse_base_rules_from_yaml,
    parse_yaml_to_visual_rules, resolve_effective_rules, serialize_rules_to_yaml, to_custom_rules,
    validate_rule_payload, VisualRuleItem,
};
use qzyrium_core::service_check::{default_service_check_targets, remnawave_geocheck_targets};
use qzyrium_core::updater::{
    check_app_update_isolated_with_options, AppReleaseTarget, AppUpdateStatus,
};
use qzyrium_core::{convert_subscription, ActiveConfigBuilder, CustomRuleItem};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use serde_json::{json, Value};
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

const SERIALIZATION_ERROR_JSON: &str = r#"{"ok":false,"error":"Serialization failed"}"#;

pub(crate) fn ok_json(field: &str, value: Value) -> String {
    serde_json::to_string(&json!({
        "ok": true,
        field: value,
    }))
    .unwrap_or_else(|_| SERIALIZATION_ERROR_JSON.to_string())
}

pub(crate) fn err_json(msg: impl AsRef<str>) -> String {
    serde_json::to_string(&json!({
        "ok": false,
        "error": msg.as_ref(),
    }))
    .unwrap_or_else(|_| SERIALIZATION_ERROR_JSON.to_string())
}

macro_rules! parse_optional_json_vec {
    ($raw:expr, $label:expr) => {{
        let raw: &str = $raw;
        if raw.trim().is_empty() {
            Ok(Vec::new())
        } else {
            serde_json::from_str(raw).map_err(|e| format!("Invalid {} JSON: {e}", $label))
        }
    }};
}

macro_rules! parse_json_vec {
    ($raw:expr, $label:expr) => {
        match parse_optional_json_vec!($raw, $label) {
            Ok(v) => v,
            Err(e) => return err_json(e),
        }
    };
}

pub fn checked_ports(mixed: i32, controller: i32) -> Option<(u16, u16)> {
    let ports = (u16::try_from(mixed).ok()?, u16::try_from(controller).ok()?);
    (ports.0 != 0 && ports.1 != 0 && ports.0 != ports.1).then_some(ports)
}

pub fn bridge_convert_subscription(input: &str) -> Result<String, String> {
    convert_subscription(input).map_err(|e| e.to_string())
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

    let meta = parse_metadata(&headers);
    let comment_title = extract_yaml_comment_title(yaml_content);
    let title = meta.provider_name.or_else(|| comment_title.clone());
    let user_info = meta.user_info.as_ref();

    serde_json::to_string(&json!({
        "title": title,
        "commentTitle": comment_title,
        "upload": user_info.and_then(|u| u.upload),
        "download": user_info.and_then(|u| u.download),
        "total": user_info.and_then(|u| u.total),
        "expire": user_info.and_then(|u| u.expire),
        "updateInterval": meta.server_interval,
        "profileLogo": meta.profile_logo,
        "profileBackground": meta.profile_background,
        "announce": meta.announce,
        "supportUrl": meta.support_url,
        "displayMode": meta.display_mode,
        "protocolsHidden": meta.protocols_hidden,
        "deviceStatus": meta.device_status,
    }))
    .unwrap_or_else(|_| "{}".to_string())
}

pub fn bridge_service_check_presets() -> String {
    serde_json::to_string(&json!({
        "geocheck": remnawave_geocheck_targets(),
        "default": default_service_check_targets(),
    }))
    .unwrap_or_else(|_| r#"{"geocheck":[],"default":[]}"#.to_string())
}

pub fn bridge_validate_rule(rule_type: &str, payload: &str) -> String {
    match validate_rule_payload(rule_type, payload) {
        Ok(()) => r#"{"valid":true}"#.to_string(),
        Err(msg) => serde_json::to_string(&json!({
            "valid": false,
            "error": msg,
        }))
        .unwrap_or_else(|_| r#"{"valid":false,"error":"Validation failed"}"#.to_string()),
    }
}

fn resolve_effective_rules_from_json(
    base_rules_json: &str,
    custom_rules_json: &str,
    strict: bool,
) -> Result<Vec<String>, String> {
    let base_res: Result<Vec<String>, String> =
        parse_optional_json_vec!(base_rules_json, "baseRules");
    let custom_res: Result<Vec<CustomRuleItem>, String> =
        parse_optional_json_vec!(custom_rules_json, "customRules");
    let (base, custom) = if strict {
        (base_res?, custom_res?)
    } else {
        (base_res.unwrap_or_default(), custom_res.unwrap_or_default())
    };
    Ok(resolve_effective_rules(&base, &custom))
}

pub fn bridge_resolve_effective_rules(base_rules_json: &str, custom_rules_json: &str) -> String {
    let effective = resolve_effective_rules_from_json(base_rules_json, custom_rules_json, false)
        .unwrap_or_default();
    serde_json::to_string(&effective).unwrap_or_else(|_| "[]".to_string())
}

pub fn bridge_resolve_effective_rules_checked(
    base_rules_json: &str,
    custom_rules_json: &str,
) -> String {
    match resolve_effective_rules_from_json(base_rules_json, custom_rules_json, true) {
        Ok(effective) => ok_json("rules", json!(effective)),
        Err(err) => err_json(err),
    }
}

pub fn bridge_parse_base_rules_from_yaml(profile_yaml: &str) -> String {
    let rules = parse_base_rules_from_yaml(profile_yaml);
    serde_json::to_string(&rules).unwrap_or_else(|_| "[]".to_string())
}

pub fn bridge_merge_rule_overrides(base_rules_json: &str, custom_rules_json: &str) -> String {
    let base: Vec<VisualRuleItem> = parse_json_vec!(base_rules_json, "baseRules");
    let overrides: Vec<CustomRuleItem> = parse_json_vec!(custom_rules_json, "customRules");
    let merged = merge_rule_overrides(&base, &overrides);
    ok_json("rules", json!(merged))
}

pub fn bridge_to_custom_rules(visual_rules_json: &str) -> String {
    let rules: Vec<VisualRuleItem> = parse_json_vec!(visual_rules_json, "visualRules");
    let overrides = to_custom_rules(&rules);
    ok_json("rules", json!(overrides))
}

pub fn bridge_serialize_rules_to_yaml(visual_rules_json: &str) -> String {
    let rules: Vec<VisualRuleItem> = parse_json_vec!(visual_rules_json, "visualRules");
    ok_json("yaml", json!(serialize_rules_to_yaml(&rules)))
}

pub fn bridge_parse_yaml_to_visual_rules(yaml_text: &str, base_rules_json: &str) -> String {
    let base: Vec<VisualRuleItem> = parse_json_vec!(base_rules_json, "baseRules");
    match parse_yaml_to_visual_rules(yaml_text, &base) {
        Ok(rules) => ok_json("rules", json!(rules)),
        Err(err) => err_json(err),
    }
}

pub fn bridge_collect_proxy_groups_from_yaml(profile_yaml: &str) -> String {
    let groups = collect_proxy_groups_from_yaml(profile_yaml);
    serde_json::to_string(&groups).unwrap_or_else(|_| "[]".to_string())
}

pub fn bridge_core_version() -> &'static str {
    qzyrium_core::core_version()
}

pub fn bridge_parse_mihomo_log_line(raw: &str) -> String {
    let (level, message) = parse_mihomo_log_line(raw);
    let parts_json: Vec<Value> = parse_connection_log_parts(&message)
        .unwrap_or_default()
        .into_iter()
        .map(|part| {
            let kind = part.kind.map(|k| match k {
                ConnectionLogPartKind::Source => "source",
                ConnectionLogPartKind::Arrow => "arrow",
                ConnectionLogPartKind::Destination => "destination",
                ConnectionLogPartKind::Rule => "rule",
                ConnectionLogPartKind::Proxy => "proxy",
                ConnectionLogPartKind::Node => "node",
            });
            json!({
                "text": part.text,
                "kind": kind,
            })
        })
        .collect();
    serde_json::to_string(&json!({
        "level": level,
        "message": message,
        "parts": parts_json,
    }))
    .unwrap_or_else(|_| r#"{"level":null,"message":"","parts":[]}"#.to_string())
}

fn parse_preferred_abis_csv(csv: &str) -> Vec<String> {
    csv.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect()
}

fn run_isolated_update_check(
    release_target: AppReleaseTarget,
    current_version: &str,
    preferred_abis: Vec<String>,
    fallback_proxy: Option<String>,
) -> Result<AppUpdateStatus, String> {
    let version = current_version.to_owned();
    let run = move || -> Result<AppUpdateStatus, String> {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        rt.block_on(async move {
            match tokio::time::timeout(
                Duration::from_secs(20),
                check_app_update_isolated_with_options(
                    release_target,
                    &version,
                    &preferred_abis,
                    fallback_proxy.as_deref(),
                ),
            )
            .await
            {
                Ok(Ok(status)) => Ok(status),
                Ok(Err(e)) => Err(e.to_string()),
                Err(_) => Err("Update check timed out after 20s".to_string()),
            }
        })
    };

    if tokio::runtime::Handle::try_current().is_ok() {
        std::thread::spawn(run)
            .join()
            .map_err(|_| "Update check thread panicked".to_string())?
    } else {
        run()
    }
}

pub fn bridge_check_app_update_ex(
    target: &str,
    current_version: &str,
    preferred_abis_csv: &str,
    fallback_proxy: &str,
) -> String {
    let release_target = match target.trim().to_ascii_lowercase().as_str() {
        "desktop" => AppReleaseTarget::Desktop,
        "android" => AppReleaseTarget::Android,
        "ios" => AppReleaseTarget::Ios,
        other => return err_json(format!("Unsupported update target: {other}")),
    };
    let preferred_abis = parse_preferred_abis_csv(preferred_abis_csv);
    let proxy = {
        let trimmed = fallback_proxy.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    };
    match run_isolated_update_check(release_target, current_version, preferred_abis, proxy) {
        Ok(status) => serde_json::to_string(&json!({
            "ok": true,
            "currentVersion": status.current_version,
            "latestVersion": status.latest_version,
            "updateAvailable": status.update_available,
            "releaseUrl": status.release_url,
            "installerUrl": status.installer_url,
            "installerSha256": status.installer_sha256,
            "notes": status.notes,
        }))
        .unwrap_or_else(|_| SERIALIZATION_ERROR_JSON.to_string()),
        Err(e) => err_json(e),
    }
}

pub fn bridge_check_app_update(target: &str, current_version: &str) -> String {
    bridge_check_app_update_ex(target, current_version, "", "")
}

type CachedServerMap = (u64, HashMap<String, (String, Option<String>)>);
static CACHED_PROFILE_SERVER_MAP: OnceLock<Mutex<Option<CachedServerMap>>> = OnceLock::new();

fn cached_server_map(profile_yaml: &str) -> HashMap<String, (String, Option<String>)> {
    if profile_yaml.trim().is_empty() {
        return HashMap::new();
    }
    let mut hasher = DefaultHasher::new();
    profile_yaml.hash(&mut hasher);
    let key = hasher.finish();
    let lock = CACHED_PROFILE_SERVER_MAP.get_or_init(|| Mutex::new(None));
    if let Ok(guard) = lock.lock() {
        if let Some((cached_key, ref map)) = *guard {
            if cached_key == key {
                return map.clone();
            }
        }
    }
    let map = parse_profile_header_fast(profile_yaml).server_map;
    if let Ok(mut guard) = lock.lock() {
        *guard = Some((key, map.clone()));
    }
    map
}

fn parse_globe_groups(groups_json: &str) -> Vec<ProxyGroup> {
    let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(groups_json) else {
        return Vec::new();
    };
    let mut groups = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(obj) = item.as_object() else { continue };
        let name = obj
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if name.is_empty() {
            continue;
        }
        let group_type = obj
            .get("type")
            .or_else(|| obj.get("group_type"))
            .and_then(Value::as_str)
            .unwrap_or("Selector")
            .to_string();
        let now = obj
            .get("now")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let all = obj
            .get("all")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default();
        let hidden = obj.get("hidden").and_then(Value::as_bool).unwrap_or(false);
        groups.push(ProxyGroup {
            name,
            group_type,
            now,
            all,
            hidden,
            icon: None,
        });
    }
    groups
}

fn parse_globe_nodes(nodes_json: &str) -> HashMap<String, ProxyNode> {
    let Ok(Value::Object(map)) = serde_json::from_str::<Value>(nodes_json) else {
        return HashMap::new();
    };
    let mut nodes = HashMap::with_capacity(map.len());
    for (k, val) in map {
        let Some(obj) = val.as_object() else { continue };
        let name = obj
            .get("name")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or(&k)
            .to_string();
        let node_type = obj
            .get("type")
            .or_else(|| obj.get("node_type"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let delay = obj
            .get("delay")
            .and_then(Value::as_i64)
            .and_then(|d| u32::try_from(d).ok());
        let udp = obj.get("udp").and_then(Value::as_bool).unwrap_or(false);
        nodes.insert(
            k,
            ProxyNode {
                name,
                node_type,
                delay,
                udp,
                icon: None,
                hidden: false,
            },
        );
    }
    nodes
}

fn parse_globe_chains(connections_json: &str) -> HashMap<Vec<String>, usize> {
    let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(connections_json) else {
        return HashMap::new();
    };
    let mut chain_counts = HashMap::new();
    for item in arr {
        let chains: Vec<String> = item
            .get("chains")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default();
        if !chains.is_empty() {
            *chain_counts.entry(chains).or_default() += 1;
        }
    }
    chain_counts
}

fn open_geoip_in_dir(run_dir: &str) -> Option<Arc<LocalGeoIp>> {
    if run_dir.trim().is_empty() {
        return None;
    }
    let base = Path::new(run_dir);
    ["Country.mmdb", "country.mmdb"]
        .into_iter()
        .map(|name| base.join(name))
        .find(|p| p.exists())
        .map(|p| LocalGeoIp::open_cached(&p))
}

#[allow(clippy::too_many_arguments)]
pub fn bridge_resolve_globe_locations(
    profile_yaml: &str,
    run_dir: &str,
    groups_json: &str,
    nodes_json: &str,
    connections_json: &str,
    origin_json: &str,
    fallback_country: &str,
    mode: &str,
    core_running: bool,
) -> String {
    let mut origin: Option<GlobePoint> = if origin_json.trim().is_empty() {
        None
    } else {
        serde_json::from_str::<GlobePoint>(origin_json).ok()
    };
    if origin.is_none() {
        let code = fallback_country.trim().to_ascii_uppercase();
        if let Some((lat, lon)) = lookup_country_center(&code) {
            origin = Some(GlobePoint {
                lat,
                lon,
                label: code.clone(),
                country_code: Some(code),
                city: None,
            });
        }
    }

    let geoip = open_geoip_in_dir(run_dir);

    let server_map = cached_server_map(profile_yaml);
    let groups = parse_globe_groups(groups_json);
    let nodes = parse_globe_nodes(nodes_json);
    let chain_counts = parse_globe_chains(connections_json);

    let active_mode = core_running.then(|| match mode.trim().to_ascii_lowercase().as_str() {
        "global" => VpnMode::Global,
        "direct" => VpnMode::Direct,
        _ => VpnMode::Rule,
    });

    let locations = resolve_globe_chains(
        origin,
        geoip.as_deref(),
        &server_map,
        &groups,
        &nodes,
        chain_counts
            .iter()
            .map(|(chains, count)| (chains.as_slice(), *count)),
        active_mode,
    );

    serde_json::to_string(&locations)
        .unwrap_or_else(|_| r#"{"origin":null,"routes":[],"pendingNodes":[],"statusNote":null}"#.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jni_port_range() {
        assert_eq!(checked_ports(1, 65535), Some((1, 65535)));
        for invalid in [-1, 0, 65536, 65537] {
            assert_eq!(checked_ports(invalid, 9095), None);
            assert_eq!(checked_ports(7890, invalid), None);
        }
    }

    #[test]
    fn android_bridge_helpers_roundtrip() {
        let yaml = "proxies:\n  - name: DE-1\n    type: ss\n    server: 1.1.1.1\n    port: 443\n    cipher: aes-256-gcm\n    password: test\nproxy-groups:\n  - name: PROXY\n    type: select\n    proxies:\n      - DE-1\nrules:\n  - MATCH,PROXY\n";
        let rendered = bridge_build_config(yaml, 7895, 9095).expect("build config");
        assert!(rendered.contains("mixed-port: 7895"));
        assert!(rendered.contains("127.0.0.1:9095"));

        let rendered_custom = bridge_build_config_with_settings(
            yaml,
            "",
            r#"[{"id":"r1","type":"DOMAIN-SUFFIX","payload":"example.com","proxy":"DIRECT","position":"top","enabled":true}]"#,
        )
        .expect("build with custom rules");
        assert!(rendered_custom.contains("DOMAIN-SUFFIX,example.com,DIRECT"));

        let offline: Value =
            serde_json::from_str(&bridge_parse_offline_proxies(yaml, "", "{}")).unwrap();
        let groups = offline["groups"].as_array().unwrap();
        assert!(groups.iter().any(|g| g["name"] == "PROXY"));

        let dl: Value = serde_json::from_str(&bridge_parse_clash_deep_link(
            "clash://install-config?url=https%3A%2F%2Fexample.com%2Fsub&name=MySub",
        ))
        .unwrap();
        assert_eq!(dl["ok"], true);
        assert_eq!(dl["url"], "https://example.com/sub");
        assert_eq!(dl["name"], "MySub");

        let ok_rule: Value =
            serde_json::from_str(&bridge_validate_rule("DOMAIN-SUFFIX", "google.com")).unwrap();
        assert_eq!(ok_rule["valid"], true);
        let bad_rule: Value =
            serde_json::from_str(&bridge_validate_rule("IP-CIDR", "not-a-cidr")).unwrap();
        assert_eq!(bad_rule["valid"], false);

        let eff: Vec<String> = serde_json::from_str(&bridge_resolve_effective_rules(
            r#"["MATCH,PROXY"]"#,
            r#"[{"id":"r2","type":"DOMAIN","payload":"a.com","proxy":"DIRECT","position":"top","enabled":true}]"#,
        ))
        .unwrap();
        assert_eq!(eff, vec!["DOMAIN,a.com,DIRECT", "MATCH,PROXY"]);
        assert!(!bridge_core_version().is_empty());

        let parsed_log: Value = serde_json::from_str(&bridge_parse_mihomo_log_line(
            r#"time="2026-12-18T21:20:49Z" level=info msg="[TCP] 127.0.0.1:52341(app) --> example.com:443 match RuleSet(ai) using PROXY[DE-1]""#,
        ))
        .unwrap();
        assert_eq!(parsed_log["level"], "info");
        assert_eq!(
            parsed_log["message"],
            "[TCP] 127.0.0.1:52341(app) --> example.com:443 match RuleSet(ai) using PROXY[DE-1]"
        );
        let parts = parsed_log["parts"].as_array().unwrap();
        assert!(parts.iter().any(|p| p["kind"] == "arrow" && p["text"] == "→"));
        assert!(parts
            .iter()
            .any(|p| p["kind"] == "destination" && p["text"] == "example.com:443"));
        assert!(parts.iter().any(|p| p["kind"] == "node" && p["text"] == "DE-1"));

        let globe_raw = bridge_resolve_globe_locations(
            yaml,
            "",
            r#"[{"name":"PROXY","type":"Selector","now":"DE-1","all":["DE-1"],"hidden":false}]"#,
            r#"{"DE-1":{"name":"DE-1","type":"Shadowsocks","delay":42,"udp":true}}"#,
            r#"[{"chains":["DE-1","PROXY"]}]"#,
            "",
            "RU",
            "rule",
            true,
        );
        let globe: Value = serde_json::from_str(&globe_raw).unwrap();
        assert_eq!(globe["origin"]["countryCode"], "RU");
        let routes = globe["routes"].as_array().unwrap();
        assert_eq!(routes.len(), 1);
        assert_eq!(routes[0]["to"]["countryCode"], "DE");
        assert_eq!(routes[0]["delay"], 42);
    }

    #[test]
    fn check_app_update_ex_parses_options_and_validates_target() {
        assert_eq!(
            parse_preferred_abis_csv(" arm64-v8a , , armeabi-v7a,x86_64 "),
            vec!["arm64-v8a", "armeabi-v7a", "x86_64"]
        );
        assert!(parse_preferred_abis_csv(" , ").is_empty());

        let ex_raw = bridge_check_app_update_ex(
            "unsupported",
            "0.2.0",
            "arm64-v8a,armeabi-v7a",
            "http://127.0.0.1:7895",
        );
        let ex_json: Value = serde_json::from_str(&ex_raw).unwrap();
        assert_eq!(ex_json["ok"], false);
        assert!(ex_json["error"]
            .as_str()
            .unwrap()
            .contains("Unsupported update target: unsupported"));

        // Legacy wrapper delegates cleanly to bridge_check_app_update_ex
        assert_eq!(
            bridge_check_app_update("unsupported", "0.2.0"),
            ex_raw
        );
    }

    #[test]
    fn parse_subscription_metadata_handles_headers_and_yaml_fallback() {
        // Full header set: case-insensitive names, userinfo, base64 title & announce, logo, supportUrl, interval, flags.
        let headers_json = serde_json::to_string(&json!({
            "Subscription-Userinfo": "upload=1048576; download=2097152; total=10737418240; expire=1893456000",
            "Profile-Title": "base64:UXp5cml1bSBWUE4=",
            "Profile-Update-Interval": "12",
            "Profile-Logo": "https://cdn.example.com/logo.png",
            "Announce": "base64:SGVsbG8gVXNlcnMh",
            "Support-Url": "https://t.me/qzyrium_support",
            "Display-Mode": "single",
            "Protocols-Hidden": "true",
            "X-Hwid-Max-Devices-Reached": "1"
        }))
        .unwrap();
        let yaml_with_comment = "#profile-title: FallbackName\nproxies: []\n";

        let parsed: Value = serde_json::from_str(&bridge_parse_subscription_metadata(
            &headers_json,
            yaml_with_comment,
        ))
        .unwrap();
        assert_eq!(parsed["title"], "Qzyrium VPN");
        assert_eq!(parsed["commentTitle"], "FallbackName");
        assert_eq!(parsed["upload"], 1_048_576);
        assert_eq!(parsed["download"], 2_097_152);
        assert_eq!(parsed["total"], 10_737_418_240u64);
        assert_eq!(parsed["expire"], 1_893_456_000u64);
        assert_eq!(parsed["updateInterval"], 720);
        assert_eq!(parsed["profileLogo"], "https://cdn.example.com/logo.png");
        assert_eq!(parsed["announce"], "Hello Users!");
        assert_eq!(parsed["supportUrl"], "https://t.me/qzyrium_support");
        assert_eq!(parsed["displayMode"], "single");
        assert_eq!(parsed["protocolsHidden"], true);
        assert_eq!(parsed["deviceStatus"], "limit");

        // YAML comment fallback when headers are empty or invalid JSON.
        let fallback: Value = serde_json::from_str(&bridge_parse_subscription_metadata(
            "not-valid-json",
            "# profile-title: base64:Q29tbWVudCBUaXRsZQ==\nproxies: []\n",
        ))
        .unwrap();
        assert_eq!(fallback["title"], "Comment Title");
        assert_eq!(fallback["commentTitle"], "Comment Title");
        assert!(fallback["upload"].is_null());
        assert!(fallback["profileLogo"].is_null());
        assert!(fallback["announce"].is_null());

        // Empty inputs stay valid JSON with null fields.
        let empty: Value =
            serde_json::from_str(&bridge_parse_subscription_metadata("", "")).unwrap();
        assert!(empty["title"].is_null());
        assert!(empty["commentTitle"].is_null());
    }

    #[test]
    fn service_check_presets_returns_geocheck_and_default_targets() {
        let raw = bridge_service_check_presets();
        let parsed: Value = serde_json::from_str(&raw).unwrap();

        let geocheck = parsed["geocheck"].as_array().expect("geocheck array");
        assert_eq!(geocheck.len(), 10);
        assert_eq!(geocheck[0]["id"], "netflix");
        assert_eq!(geocheck[0]["kind"], "regional");
        assert_eq!(geocheck[0]["preset"], "netflix");
        assert!(geocheck.iter().any(|t| t["id"] == "chatgpt"));
        assert!(geocheck.iter().any(|t| t["id"] == "telegram" && t["kind"] == "http"));

        let default = parsed["default"].as_array().expect("default array");
        assert_eq!(default.len(), 7);
        assert_eq!(default[0]["id"], "cloudflare");
        assert_eq!(default[0]["expected"], "204");
        assert!(default.iter().any(|t| t["id"] == "github"));
    }
}
