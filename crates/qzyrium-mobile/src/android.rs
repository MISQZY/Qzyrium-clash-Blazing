//! Android JNI bridge for `com.qzyrium.vpn.NativeCore`.
//!
//! All core logic lives in host-testable `bridge_*` functions backed by `qzyrium-core`,
//! while `#[cfg(target_os = "android")]` exposes thin JNI entry points.

use qzyrium_core::converter::{parse_clash_deep_link, parse_offline_proxies};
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
use qzyrium_core::updater::{check_app_update_isolated, AppReleaseTarget, AppUpdateStatus};
use qzyrium_core::{convert_subscription, ActiveConfigBuilder, CustomRuleItem};
use serde_json::{json, Value};
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

#[cfg(target_os = "android")]
use jni::objects::{JClass, JString};
#[cfg(target_os = "android")]
use jni::sys::{jboolean, jint, jstring};
#[cfg(target_os = "android")]
use jni::JNIEnv;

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
    let (mixed, controller) =
        checked_ports(mixed_port, controller_port).ok_or_else(|| "Invalid port range".to_string())?;
    let secret = qzyrium_core::settings::generate_controller_secret();
    let builder = ActiveConfigBuilder::new(mixed, controller, Some(secret), false);
    builder.render(profile_yaml).map_err(|e| e.to_string())
}

pub fn bridge_build_config_with_settings(
    profile_yaml: &str,
    settings_json: &str,
    custom_rules_json: &str,
) -> Result<String, String> {
    let settings: Value = if settings_json.trim().is_empty() {
        qzyrium_core::settings::default_app_config_json()
    } else {
        let parsed: Value = serde_json::from_str(settings_json)
            .map_err(|e| format!("Invalid settings JSON: {e}"))?;
        if !parsed.is_object() {
            return Err("Invalid settings JSON: Settings must be an object".to_string());
        }
        let mut merged = qzyrium_core::settings::default_app_config_json();
        qzyrium_core::settings::deep_merge(&mut merged, &parsed);
        merged
    };
    qzyrium_core::settings::validate_settings_value(&settings)
        .map_err(|e| format!("Invalid settings: {e}"))?;
    let custom_rules: Vec<CustomRuleItem> = if custom_rules_json.trim().is_empty() {
        Vec::new()
    } else {
        serde_json::from_str(custom_rules_json)
            .map_err(|e| format!("Invalid customRules JSON: {e}"))?
    };
    let builder = ActiveConfigBuilder::from_settings(settings);
    builder
        .render_with_rules(profile_yaml, &custom_rules)
        .map_err(|e| e.to_string())
}

pub fn bridge_build_config_with_settings_result(
    profile_yaml: &str,
    settings_json: &str,
    custom_rules_json: &str,
) -> String {
    match bridge_build_config_with_settings(profile_yaml, settings_json, custom_rules_json) {
        Ok(yaml) => serde_json::to_string(&json!({
            "ok": true,
            "yaml": yaml,
        }))
        .unwrap_or_else(|_| r#"{"ok":false,"error":"Serialization failed"}"#.to_string()),
        Err(err) => serde_json::to_string(&json!({
            "ok": false,
            "error": err,
        }))
        .unwrap_or_else(|_| r#"{"ok":false,"error":"Config build failed"}"#.to_string()),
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

pub fn bridge_resolve_effective_rules(base_rules_json: &str, custom_rules_json: &str) -> String {
    let base: Vec<String> = if base_rules_json.trim().is_empty() {
        Vec::new()
    } else {
        serde_json::from_str(base_rules_json).unwrap_or_default()
    };
    let custom: Vec<CustomRuleItem> = if custom_rules_json.trim().is_empty() {
        Vec::new()
    } else {
        serde_json::from_str(custom_rules_json).unwrap_or_default()
    };
    let effective = resolve_effective_rules(&base, &custom);
    serde_json::to_string(&effective).unwrap_or_else(|_| "[]".to_string())
}

pub fn bridge_resolve_effective_rules_checked(
    base_rules_json: &str,
    custom_rules_json: &str,
) -> String {
    let base: Vec<String> = if base_rules_json.trim().is_empty() {
        Vec::new()
    } else {
        match serde_json::from_str(base_rules_json) {
            Ok(v) => v,
            Err(e) => {
                return serde_json::to_string(&json!({
                    "ok": false,
                    "error": format!("Invalid baseRules JSON: {e}"),
                }))
                .unwrap_or_else(|_| r#"{"ok":false,"error":"Invalid baseRules JSON"}"#.to_string());
            }
        }
    };
    let custom: Vec<CustomRuleItem> = if custom_rules_json.trim().is_empty() {
        Vec::new()
    } else {
        match serde_json::from_str(custom_rules_json) {
            Ok(v) => v,
            Err(e) => {
                return serde_json::to_string(&json!({
                    "ok": false,
                    "error": format!("Invalid customRules JSON: {e}"),
                }))
                .unwrap_or_else(|_| {
                    r#"{"ok":false,"error":"Invalid customRules JSON"}"#.to_string()
                });
            }
        }
    };
    let effective = resolve_effective_rules(&base, &custom);
    serde_json::to_string(&json!({
        "ok": true,
        "rules": effective,
    }))
    .unwrap_or_else(|_| r#"{"ok":false,"error":"Serialization failed"}"#.to_string())
}

pub fn bridge_parse_base_rules_from_yaml(profile_yaml: &str) -> String {
    let rules = parse_base_rules_from_yaml(profile_yaml);
    serde_json::to_string(&rules).unwrap_or_else(|_| "[]".to_string())
}

pub fn bridge_merge_rule_overrides(base_rules_json: &str, custom_rules_json: &str) -> String {
    let base: Vec<VisualRuleItem> = if base_rules_json.trim().is_empty() {
        Vec::new()
    } else {
        match serde_json::from_str(base_rules_json) {
            Ok(v) => v,
            Err(e) => {
                return serde_json::to_string(&json!({
                    "ok": false,
                    "error": format!("Invalid baseRules JSON: {e}"),
                }))
                .unwrap_or_else(|_| r#"{"ok":false,"error":"Invalid baseRules JSON"}"#.to_string());
            }
        }
    };
    let overrides: Vec<CustomRuleItem> = if custom_rules_json.trim().is_empty() {
        Vec::new()
    } else {
        match serde_json::from_str(custom_rules_json) {
            Ok(v) => v,
            Err(e) => {
                return serde_json::to_string(&json!({
                    "ok": false,
                    "error": format!("Invalid customRules JSON: {e}"),
                }))
                .unwrap_or_else(|_| {
                    r#"{"ok":false,"error":"Invalid customRules JSON"}"#.to_string()
                });
            }
        }
    };
    let merged = merge_rule_overrides(&base, &overrides);
    serde_json::to_string(&json!({
        "ok": true,
        "rules": merged,
    }))
    .unwrap_or_else(|_| r#"{"ok":false,"error":"Serialization failed"}"#.to_string())
}

pub fn bridge_to_custom_rules(visual_rules_json: &str) -> String {
    let rules: Vec<VisualRuleItem> = if visual_rules_json.trim().is_empty() {
        Vec::new()
    } else {
        match serde_json::from_str(visual_rules_json) {
            Ok(v) => v,
            Err(e) => {
                return serde_json::to_string(&json!({
                    "ok": false,
                    "error": format!("Invalid visualRules JSON: {e}"),
                }))
                .unwrap_or_else(|_| {
                    r#"{"ok":false,"error":"Invalid visualRules JSON"}"#.to_string()
                });
            }
        }
    };
    let overrides = to_custom_rules(&rules);
    serde_json::to_string(&json!({
        "ok": true,
        "rules": overrides,
    }))
    .unwrap_or_else(|_| r#"{"ok":false,"error":"Serialization failed"}"#.to_string())
}

pub fn bridge_serialize_rules_to_yaml(visual_rules_json: &str) -> String {
    let rules: Vec<VisualRuleItem> = if visual_rules_json.trim().is_empty() {
        Vec::new()
    } else {
        match serde_json::from_str(visual_rules_json) {
            Ok(v) => v,
            Err(e) => {
                return serde_json::to_string(&json!({
                    "ok": false,
                    "error": format!("Invalid visualRules JSON: {e}"),
                }))
                .unwrap_or_else(|_| {
                    r#"{"ok":false,"error":"Invalid visualRules JSON"}"#.to_string()
                });
            }
        }
    };
    serde_json::to_string(&json!({
        "ok": true,
        "yaml": serialize_rules_to_yaml(&rules),
    }))
    .unwrap_or_else(|_| r#"{"ok":false,"error":"Serialization failed"}"#.to_string())
}

pub fn bridge_parse_yaml_to_visual_rules(yaml_text: &str, base_rules_json: &str) -> String {
    let base: Vec<VisualRuleItem> = if base_rules_json.trim().is_empty() {
        Vec::new()
    } else {
        match serde_json::from_str(base_rules_json) {
            Ok(v) => v,
            Err(e) => {
                return serde_json::to_string(&json!({
                    "ok": false,
                    "error": format!("Invalid baseRules JSON: {e}"),
                }))
                .unwrap_or_else(|_| r#"{"ok":false,"error":"Invalid baseRules JSON"}"#.to_string());
            }
        }
    };
    match parse_yaml_to_visual_rules(yaml_text, &base) {
        Ok(rules) => serde_json::to_string(&json!({
            "ok": true,
            "rules": rules,
        }))
        .unwrap_or_else(|_| r#"{"ok":false,"error":"Serialization failed"}"#.to_string()),
        Err(err) => serde_json::to_string(&json!({
            "ok": false,
            "error": err,
        }))
        .unwrap_or_else(|_| r#"{"ok":false,"error":"Invalid YAML"}"#.to_string()),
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

fn run_isolated_update_check(
    release_target: AppReleaseTarget,
    current_version: &str,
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
                check_app_update_isolated(release_target, &version),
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

pub fn bridge_check_app_update(target: &str, current_version: &str) -> String {
    let release_target = match target.trim().to_ascii_lowercase().as_str() {
        "desktop" => AppReleaseTarget::Desktop,
        "android" => AppReleaseTarget::Android,
        "ios" => AppReleaseTarget::Ios,
        other => {
            return serde_json::to_string(&json!({
                "ok": false,
                "error": format!("Unsupported update target: {other}"),
            }))
            .unwrap_or_else(|_| r#"{"ok":false,"error":"Unsupported update target"}"#.to_string());
        }
    };
    match run_isolated_update_check(release_target, current_version) {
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
        .unwrap_or_else(|_| r#"{"ok":false,"error":"Serialization failed"}"#.to_string()),
        Err(e) => serde_json::to_string(&json!({
            "ok": false,
            "error": e,
        }))
        .unwrap_or_else(|_| r#"{"ok":false,"error":"Update check failed"}"#.to_string()),
    }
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

    let geoip = if run_dir.trim().is_empty() {
        None
    } else {
        let base = Path::new(run_dir);
        let p1 = base.join("Country.mmdb");
        let p2 = base.join("country.mmdb");
        if p1.exists() {
            Some(LocalGeoIp::open_cached(&p1))
        } else if p2.exists() {
            Some(LocalGeoIp::open_cached(&p2))
        } else {
            None
        }
    };

    let server_map = cached_server_map(profile_yaml);

    let mut groups: Vec<ProxyGroup> = Vec::new();
    if let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(groups_json) {
        groups.reserve(arr.len());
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
    }

    let mut nodes: HashMap<String, ProxyNode> = HashMap::new();
    if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(nodes_json) {
        nodes.reserve(map.len());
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
    }

    let mut chain_counts: HashMap<Vec<String>, usize> = HashMap::new();
    if let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(connections_json) {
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
    }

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

#[cfg(target_os = "android")]
fn jstr_checked(env: &mut JNIEnv, input: &JString) -> Result<Option<String>, ()> {
    if input.is_null() {
        return Ok(None);
    }
    match env.get_string(input) {
        Ok(s) => Ok(Some(s.into())),
        Err(_) => {
            if env.exception_check().unwrap_or(false) {
                return Err(());
            }
            Err(())
        }
    }
}

#[cfg(target_os = "android")]
fn to_jstring(env: &mut JNIEnv, s: &str) -> jstring {
    if env.exception_check().unwrap_or(false) {
        return std::ptr::null_mut();
    }
    match env.new_string(s) {
        Ok(out) => out.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

#[cfg(target_os = "android")]
/// # Safety
/// The JVM must supply a valid JNI environment and local references for this call.
#[no_mangle]
pub unsafe extern "system" fn Java_com_qzyrium_vpn_NativeCore_convertSubscription(
    mut env: JNIEnv,
    _: JClass,
    input: JString,
) -> jstring {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Ok(Some(input_str)) = jstr_checked(&mut env, &input) else {
            return std::ptr::null_mut();
        };
        match bridge_convert_subscription(&input_str) {
            Ok(converted) => to_jstring(&mut env, &converted),
            Err(_) => std::ptr::null_mut(),
        }
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[cfg(target_os = "android")]
/// # Safety
/// The JVM must supply a valid JNI environment and local references for this call.
#[no_mangle]
pub unsafe extern "system" fn Java_com_qzyrium_vpn_NativeCore_buildConfig(
    mut env: JNIEnv,
    _: JClass,
    profile_yaml: JString,
    mixed_port: jint,
    controller_port: jint,
) -> jstring {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Ok(Some(yaml_str)) = jstr_checked(&mut env, &profile_yaml) else {
            return std::ptr::null_mut();
        };
        match bridge_build_config(&yaml_str, mixed_port, controller_port) {
            Ok(rendered) => to_jstring(&mut env, &rendered),
            Err(_) => std::ptr::null_mut(),
        }
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[cfg(target_os = "android")]
/// # Safety
/// The JVM must supply a valid JNI environment and local references for this call.
#[no_mangle]
pub unsafe extern "system" fn Java_com_qzyrium_vpn_NativeCore_buildConfigWithSettings(
    mut env: JNIEnv,
    _: JClass,
    profile_yaml: JString,
    settings_json: JString,
    custom_rules_json: JString,
) -> jstring {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Ok(Some(yaml_str)) = jstr_checked(&mut env, &profile_yaml) else {
            return std::ptr::null_mut();
        };
        let Ok(settings_opt) = jstr_checked(&mut env, &settings_json) else {
            return std::ptr::null_mut();
        };
        let Ok(rules_opt) = jstr_checked(&mut env, &custom_rules_json) else {
            return std::ptr::null_mut();
        };
        let settings_str = settings_opt.unwrap_or_default();
        let rules_str = rules_opt.unwrap_or_default();
        match bridge_build_config_with_settings(&yaml_str, &settings_str, &rules_str) {
            Ok(rendered) => to_jstring(&mut env, &rendered),
            Err(_) => std::ptr::null_mut(),
        }
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[cfg(target_os = "android")]
/// # Safety
/// The JVM must supply a valid JNI environment and local references for this call.
#[no_mangle]
pub unsafe extern "system" fn Java_com_qzyrium_vpn_NativeCore_parseOfflineProxies(
    mut env: JNIEnv,
    _: JClass,
    profile_yaml: JString,
    run_dir: JString,
    selected_json: JString,
) -> jstring {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Ok(yaml_opt) = jstr_checked(&mut env, &profile_yaml) else {
            return std::ptr::null_mut();
        };
        let Ok(run_opt) = jstr_checked(&mut env, &run_dir) else {
            return std::ptr::null_mut();
        };
        let Ok(sel_opt) = jstr_checked(&mut env, &selected_json) else {
            return std::ptr::null_mut();
        };
        let res = bridge_parse_offline_proxies(
            yaml_opt.as_deref().unwrap_or(""),
            run_opt.as_deref().unwrap_or(""),
            sel_opt.as_deref().unwrap_or(""),
        );
        to_jstring(&mut env, &res)
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[cfg(target_os = "android")]
/// # Safety
/// The JVM must supply a valid JNI environment and local references for this call.
#[no_mangle]
pub unsafe extern "system" fn Java_com_qzyrium_vpn_NativeCore_parseClashDeepLink(
    mut env: JNIEnv,
    _: JClass,
    uri: JString,
) -> jstring {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Ok(uri_opt) = jstr_checked(&mut env, &uri) else {
            return std::ptr::null_mut();
        };
        let res = bridge_parse_clash_deep_link(uri_opt.as_deref().unwrap_or(""));
        to_jstring(&mut env, &res)
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[cfg(target_os = "android")]
/// # Safety
/// The JVM must supply a valid JNI environment and local references for this call.
#[no_mangle]
pub unsafe extern "system" fn Java_com_qzyrium_vpn_NativeCore_validateRule(
    mut env: JNIEnv,
    _: JClass,
    rule_type: JString,
    payload: JString,
) -> jstring {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Ok(rt_opt) = jstr_checked(&mut env, &rule_type) else {
            return std::ptr::null_mut();
        };
        let Ok(pl_opt) = jstr_checked(&mut env, &payload) else {
            return std::ptr::null_mut();
        };
        let res = bridge_validate_rule(
            rt_opt.as_deref().unwrap_or(""),
            pl_opt.as_deref().unwrap_or(""),
        );
        to_jstring(&mut env, &res)
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[cfg(target_os = "android")]
/// # Safety
/// The JVM must supply a valid JNI environment and local references for this call.
#[no_mangle]
pub unsafe extern "system" fn Java_com_qzyrium_vpn_NativeCore_resolveEffectiveRules(
    mut env: JNIEnv,
    _: JClass,
    base_rules_json: JString,
    custom_rules_json: JString,
) -> jstring {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Ok(base_opt) = jstr_checked(&mut env, &base_rules_json) else {
            return std::ptr::null_mut();
        };
        let Ok(custom_opt) = jstr_checked(&mut env, &custom_rules_json) else {
            return std::ptr::null_mut();
        };
        let res = bridge_resolve_effective_rules(
            base_opt.as_deref().unwrap_or(""),
            custom_opt.as_deref().unwrap_or(""),
        );
        to_jstring(&mut env, &res)
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[cfg(target_os = "android")]
/// # Safety
/// The JVM must supply a valid JNI environment and local references for this call.
#[no_mangle]
pub unsafe extern "system" fn Java_com_qzyrium_vpn_NativeCore_coreVersion(
    mut env: JNIEnv,
    _: JClass,
) -> jstring {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        to_jstring(&mut env, bridge_core_version())
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[cfg(target_os = "android")]
/// # Safety
/// The JVM must supply a valid JNI environment and local references for this call.
#[no_mangle]
pub unsafe extern "system" fn Java_com_qzyrium_vpn_NativeCore_parseMihomoLogLine(
    mut env: JNIEnv,
    _: JClass,
    line: JString,
) -> jstring {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Ok(line_opt) = jstr_checked(&mut env, &line) else {
            return std::ptr::null_mut();
        };
        let res = bridge_parse_mihomo_log_line(line_opt.as_deref().unwrap_or(""));
        to_jstring(&mut env, &res)
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[cfg(target_os = "android")]
/// # Safety
/// The JVM must supply a valid JNI environment and local references for this call.
#[no_mangle]
pub unsafe extern "system" fn Java_com_qzyrium_vpn_NativeCore_checkAppUpdate(
    mut env: JNIEnv,
    _: JClass,
    target: JString,
    current_version: JString,
) -> jstring {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Ok(target_opt) = jstr_checked(&mut env, &target) else {
            return std::ptr::null_mut();
        };
        let Ok(ver_opt) = jstr_checked(&mut env, &current_version) else {
            return std::ptr::null_mut();
        };
        let res = bridge_check_app_update(
            target_opt.as_deref().unwrap_or("android"),
            ver_opt.as_deref().unwrap_or("0.0.0"),
        );
        to_jstring(&mut env, &res)
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[cfg(target_os = "android")]
/// # Safety
/// The JVM must supply a valid JNI environment and local references for this call.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "system" fn Java_com_qzyrium_vpn_NativeCore_resolveGlobeLocations(
    mut env: JNIEnv,
    _: JClass,
    profile_yaml: JString,
    run_dir: JString,
    groups_json: JString,
    nodes_json: JString,
    connections_json: JString,
    origin_json: JString,
    fallback_country: JString,
    mode: JString,
    core_running: jboolean,
) -> jstring {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Ok(yaml_opt) = jstr_checked(&mut env, &profile_yaml) else {
            return std::ptr::null_mut();
        };
        let Ok(run_opt) = jstr_checked(&mut env, &run_dir) else {
            return std::ptr::null_mut();
        };
        let Ok(groups_opt) = jstr_checked(&mut env, &groups_json) else {
            return std::ptr::null_mut();
        };
        let Ok(nodes_opt) = jstr_checked(&mut env, &nodes_json) else {
            return std::ptr::null_mut();
        };
        let Ok(conns_opt) = jstr_checked(&mut env, &connections_json) else {
            return std::ptr::null_mut();
        };
        let Ok(origin_opt) = jstr_checked(&mut env, &origin_json) else {
            return std::ptr::null_mut();
        };
        let Ok(country_opt) = jstr_checked(&mut env, &fallback_country) else {
            return std::ptr::null_mut();
        };
        let Ok(mode_opt) = jstr_checked(&mut env, &mode) else {
            return std::ptr::null_mut();
        };
        let res = bridge_resolve_globe_locations(
            yaml_opt.as_deref().unwrap_or(""),
            run_opt.as_deref().unwrap_or(""),
            groups_opt.as_deref().unwrap_or("[]"),
            nodes_opt.as_deref().unwrap_or("{}"),
            conns_opt.as_deref().unwrap_or("[]"),
            origin_opt.as_deref().unwrap_or(""),
            country_opt.as_deref().unwrap_or(""),
            mode_opt.as_deref().unwrap_or("rule"),
            core_running != 0,
        );
        to_jstring(&mut env, &res)
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[cfg(target_os = "android")]
/// # Safety
/// The JVM must supply a valid JNI environment and local references for this call.
#[no_mangle]
pub unsafe extern "system" fn Java_com_qzyrium_vpn_NativeCore_buildConfigWithSettingsResult(
    mut env: JNIEnv,
    _: JClass,
    profile_yaml: JString,
    settings_json: JString,
    custom_rules_json: JString,
) -> jstring {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Ok(yaml_opt) = jstr_checked(&mut env, &profile_yaml) else {
            return std::ptr::null_mut();
        };
        let Ok(settings_opt) = jstr_checked(&mut env, &settings_json) else {
            return std::ptr::null_mut();
        };
        let Ok(rules_opt) = jstr_checked(&mut env, &custom_rules_json) else {
            return std::ptr::null_mut();
        };
        let res = bridge_build_config_with_settings_result(
            yaml_opt.as_deref().unwrap_or(""),
            settings_opt.as_deref().unwrap_or(""),
            rules_opt.as_deref().unwrap_or(""),
        );
        to_jstring(&mut env, &res)
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[cfg(target_os = "android")]
/// # Safety
/// The JVM must supply a valid JNI environment and local references for this call.
#[no_mangle]
pub unsafe extern "system" fn Java_com_qzyrium_vpn_NativeCore_resolveEffectiveRulesChecked(
    mut env: JNIEnv,
    _: JClass,
    base_rules_json: JString,
    custom_rules_json: JString,
) -> jstring {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Ok(base_opt) = jstr_checked(&mut env, &base_rules_json) else {
            return std::ptr::null_mut();
        };
        let Ok(custom_opt) = jstr_checked(&mut env, &custom_rules_json) else {
            return std::ptr::null_mut();
        };
        let res = bridge_resolve_effective_rules_checked(
            base_opt.as_deref().unwrap_or(""),
            custom_opt.as_deref().unwrap_or(""),
        );
        to_jstring(&mut env, &res)
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[cfg(target_os = "android")]
/// # Safety
/// The JVM must supply a valid JNI environment and local references for this call.
#[no_mangle]
pub unsafe extern "system" fn Java_com_qzyrium_vpn_NativeCore_parseBaseRulesFromYaml(
    mut env: JNIEnv,
    _: JClass,
    profile_yaml: JString,
) -> jstring {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Ok(yaml_opt) = jstr_checked(&mut env, &profile_yaml) else {
            return std::ptr::null_mut();
        };
        let res = bridge_parse_base_rules_from_yaml(yaml_opt.as_deref().unwrap_or(""));
        to_jstring(&mut env, &res)
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[cfg(target_os = "android")]
/// # Safety
/// The JVM must supply a valid JNI environment and local references for this call.
#[no_mangle]
pub unsafe extern "system" fn Java_com_qzyrium_vpn_NativeCore_mergeRuleOverrides(
    mut env: JNIEnv,
    _: JClass,
    base_rules_json: JString,
    custom_rules_json: JString,
) -> jstring {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Ok(base_opt) = jstr_checked(&mut env, &base_rules_json) else {
            return std::ptr::null_mut();
        };
        let Ok(custom_opt) = jstr_checked(&mut env, &custom_rules_json) else {
            return std::ptr::null_mut();
        };
        let res = bridge_merge_rule_overrides(
            base_opt.as_deref().unwrap_or(""),
            custom_opt.as_deref().unwrap_or(""),
        );
        to_jstring(&mut env, &res)
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[cfg(target_os = "android")]
/// # Safety
/// The JVM must supply a valid JNI environment and local references for this call.
#[no_mangle]
pub unsafe extern "system" fn Java_com_qzyrium_vpn_NativeCore_toCustomRules(
    mut env: JNIEnv,
    _: JClass,
    visual_rules_json: JString,
) -> jstring {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Ok(vis_opt) = jstr_checked(&mut env, &visual_rules_json) else {
            return std::ptr::null_mut();
        };
        let res = bridge_to_custom_rules(vis_opt.as_deref().unwrap_or(""));
        to_jstring(&mut env, &res)
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[cfg(target_os = "android")]
/// # Safety
/// The JVM must supply a valid JNI environment and local references for this call.
#[no_mangle]
pub unsafe extern "system" fn Java_com_qzyrium_vpn_NativeCore_serializeRulesToYaml(
    mut env: JNIEnv,
    _: JClass,
    visual_rules_json: JString,
) -> jstring {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Ok(vis_opt) = jstr_checked(&mut env, &visual_rules_json) else {
            return std::ptr::null_mut();
        };
        let res = bridge_serialize_rules_to_yaml(vis_opt.as_deref().unwrap_or(""));
        to_jstring(&mut env, &res)
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[cfg(target_os = "android")]
/// # Safety
/// The JVM must supply a valid JNI environment and local references for this call.
#[no_mangle]
pub unsafe extern "system" fn Java_com_qzyrium_vpn_NativeCore_parseYamlToVisualRules(
    mut env: JNIEnv,
    _: JClass,
    yaml_text: JString,
    base_rules_json: JString,
) -> jstring {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Ok(yaml_opt) = jstr_checked(&mut env, &yaml_text) else {
            return std::ptr::null_mut();
        };
        let Ok(base_opt) = jstr_checked(&mut env, &base_rules_json) else {
            return std::ptr::null_mut();
        };
        let res = bridge_parse_yaml_to_visual_rules(
            yaml_opt.as_deref().unwrap_or(""),
            base_opt.as_deref().unwrap_or(""),
        );
        to_jstring(&mut env, &res)
    }))
    .unwrap_or(std::ptr::null_mut())
}

#[cfg(target_os = "android")]
/// # Safety
/// The JVM must supply a valid JNI environment and local references for this call.
#[no_mangle]
pub unsafe extern "system" fn Java_com_qzyrium_vpn_NativeCore_collectProxyGroupsFromYaml(
    mut env: JNIEnv,
    _: JClass,
    profile_yaml: JString,
) -> jstring {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Ok(yaml_opt) = jstr_checked(&mut env, &profile_yaml) else {
            return std::ptr::null_mut();
        };
        let res = bridge_collect_proxy_groups_from_yaml(yaml_opt.as_deref().unwrap_or(""));
        to_jstring(&mut env, &res)
    }))
    .unwrap_or(std::ptr::null_mut())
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
        assert!(parts.iter().any(|p| p["kind"] == "destination" && p["text"] == "example.com:443"));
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
}
