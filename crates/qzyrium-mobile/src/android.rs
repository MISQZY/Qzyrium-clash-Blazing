//! Android JNI bridge for `com.qzyrium.vpn.NativeCore`.
//!
//! All core logic lives in host-testable `bridge_*` functions backed by `qzyrium-core`,
//! while `#[cfg(target_os = "android")]` exposes thin JNI entry points.

use qzyrium_core::converter::{parse_clash_deep_link, parse_offline_proxies};
use qzyrium_core::rule_editor::{resolve_effective_rules, validate_rule_payload};
use qzyrium_core::updater::{check_app_update, AppReleaseTarget};
use qzyrium_core::{convert_subscription, ActiveConfigBuilder, CustomRuleItem};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;

#[cfg(target_os = "android")]
use jni::objects::{JClass, JString};
#[cfg(target_os = "android")]
use jni::sys::{jint, jstring};
#[cfg(target_os = "android")]
use jni::JNIEnv;

pub fn checked_ports(mixed: i32, controller: i32) -> Option<(u16, u16)> {
    let ports = (u16::try_from(mixed).ok()?, u16::try_from(controller).ok()?);
    (ports.0 != 0 && ports.1 != 0).then_some(ports)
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
    let builder = ActiveConfigBuilder::new(mixed, controller, None, true);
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
        serde_json::from_str(settings_json).map_err(|e| format!("Invalid settings JSON: {e}"))?
    };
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

pub fn bridge_parse_offline_proxies(
    profile_yaml: &str,
    run_dir: &str,
    selected_json: &str,
) -> String {
    let selected: HashMap<String, String> = serde_json::from_str(selected_json).unwrap_or_default();
    let dir = Path::new(if run_dir.trim().is_empty() { "." } else { run_dir });
    let (groups, nodes) = parse_offline_proxies(profile_yaml, dir, &selected);
    serde_json::to_string(&json!({
        "groups": groups,
        "nodes": nodes,
    }))
    .unwrap_or_else(|_| r#"{"groups":[],"nodes":{}}"#.to_string())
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
    let base: Vec<String> = serde_json::from_str(base_rules_json).unwrap_or_default();
    let custom: Vec<CustomRuleItem> = serde_json::from_str(custom_rules_json).unwrap_or_default();
    let effective = resolve_effective_rules(&base, &custom);
    serde_json::to_string(&effective).unwrap_or_else(|_| "[]".to_string())
}

pub fn bridge_core_version() -> &'static str {
    qzyrium_core::core_version()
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
    let rt = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            return serde_json::to_string(&json!({
                "ok": false,
                "error": e.to_string(),
            }))
            .unwrap_or_else(|_| r#"{"ok":false,"error":"Runtime init failed"}"#.to_string());
        }
    };
    match rt.block_on(check_app_update(release_target, current_version)) {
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
            "error": e.to_string(),
        }))
        .unwrap_or_else(|_| r#"{"ok":false,"error":"Update check failed"}"#.to_string()),
    }
}

#[cfg(target_os = "android")]
fn jstr_or_empty(env: &mut JNIEnv, input: &JString) -> Option<String> {
    env.get_string(input).ok().map(Into::into)
}

#[cfg(target_os = "android")]
fn to_jstring(env: &mut JNIEnv, s: &str) -> jstring {
    match env.new_string(s) {
        Ok(out) => out.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

#[cfg(target_os = "android")]
/// # Safety
/// The JVM must supply a valid JNI environment and local references for this call.
#[no_mangle]
pub unsafe extern "C" fn Java_com_qzyrium_vpn_NativeCore_convertSubscription(
    mut env: JNIEnv,
    _: JClass,
    input: JString,
) -> jstring {
    let Some(input_str) = jstr_or_empty(&mut env, &input) else {
        return std::ptr::null_mut();
    };
    match bridge_convert_subscription(&input_str) {
        Ok(converted) => to_jstring(&mut env, &converted),
        Err(_) => std::ptr::null_mut(),
    }
}

#[cfg(target_os = "android")]
/// # Safety
/// The JVM must supply a valid JNI environment and local references for this call.
#[no_mangle]
pub unsafe extern "C" fn Java_com_qzyrium_vpn_NativeCore_buildConfig(
    mut env: JNIEnv,
    _: JClass,
    profile_yaml: JString,
    mixed_port: jint,
    controller_port: jint,
) -> jstring {
    let Some(yaml_str) = jstr_or_empty(&mut env, &profile_yaml) else {
        return std::ptr::null_mut();
    };
    match bridge_build_config(&yaml_str, mixed_port, controller_port) {
        Ok(rendered) => to_jstring(&mut env, &rendered),
        Err(_) => std::ptr::null_mut(),
    }
}

#[cfg(target_os = "android")]
/// # Safety
/// The JVM must supply a valid JNI environment and local references for this call.
#[no_mangle]
pub unsafe extern "C" fn Java_com_qzyrium_vpn_NativeCore_buildConfigWithSettings(
    mut env: JNIEnv,
    _: JClass,
    profile_yaml: JString,
    settings_json: JString,
    custom_rules_json: JString,
) -> jstring {
    let Some(yaml_str) = jstr_or_empty(&mut env, &profile_yaml) else {
        return std::ptr::null_mut();
    };
    let settings_str = jstr_or_empty(&mut env, &settings_json).unwrap_or_default();
    let rules_str = jstr_or_empty(&mut env, &custom_rules_json).unwrap_or_default();
    match bridge_build_config_with_settings(&yaml_str, &settings_str, &rules_str) {
        Ok(rendered) => to_jstring(&mut env, &rendered),
        Err(_) => std::ptr::null_mut(),
    }
}

#[cfg(target_os = "android")]
/// # Safety
/// The JVM must supply a valid JNI environment and local references for this call.
#[no_mangle]
pub unsafe extern "C" fn Java_com_qzyrium_vpn_NativeCore_parseOfflineProxies(
    mut env: JNIEnv,
    _: JClass,
    profile_yaml: JString,
    run_dir: JString,
    selected_json: JString,
) -> jstring {
    let yaml_str = jstr_or_empty(&mut env, &profile_yaml).unwrap_or_default();
    let run_str = jstr_or_empty(&mut env, &run_dir).unwrap_or_default();
    let sel_str = jstr_or_empty(&mut env, &selected_json).unwrap_or_default();
    let res = bridge_parse_offline_proxies(&yaml_str, &run_str, &sel_str);
    to_jstring(&mut env, &res)
}

#[cfg(target_os = "android")]
/// # Safety
/// The JVM must supply a valid JNI environment and local references for this call.
#[no_mangle]
pub unsafe extern "C" fn Java_com_qzyrium_vpn_NativeCore_parseClashDeepLink(
    mut env: JNIEnv,
    _: JClass,
    uri: JString,
) -> jstring {
    let uri_str = jstr_or_empty(&mut env, &uri).unwrap_or_default();
    let res = bridge_parse_clash_deep_link(&uri_str);
    to_jstring(&mut env, &res)
}

#[cfg(target_os = "android")]
/// # Safety
/// The JVM must supply a valid JNI environment and local references for this call.
#[no_mangle]
pub unsafe extern "C" fn Java_com_qzyrium_vpn_NativeCore_validateRule(
    mut env: JNIEnv,
    _: JClass,
    rule_type: JString,
    payload: JString,
) -> jstring {
    let rt = jstr_or_empty(&mut env, &rule_type).unwrap_or_default();
    let pl = jstr_or_empty(&mut env, &payload).unwrap_or_default();
    let res = bridge_validate_rule(&rt, &pl);
    to_jstring(&mut env, &res)
}

#[cfg(target_os = "android")]
/// # Safety
/// The JVM must supply a valid JNI environment and local references for this call.
#[no_mangle]
pub unsafe extern "C" fn Java_com_qzyrium_vpn_NativeCore_resolveEffectiveRules(
    mut env: JNIEnv,
    _: JClass,
    base_rules_json: JString,
    custom_rules_json: JString,
) -> jstring {
    let base = jstr_or_empty(&mut env, &base_rules_json).unwrap_or_default();
    let custom = jstr_or_empty(&mut env, &custom_rules_json).unwrap_or_default();
    let res = bridge_resolve_effective_rules(&base, &custom);
    to_jstring(&mut env, &res)
}

#[cfg(target_os = "android")]
/// # Safety
/// The JVM must supply a valid JNI environment and local references for this call.
#[no_mangle]
pub unsafe extern "C" fn Java_com_qzyrium_vpn_NativeCore_coreVersion(
    mut env: JNIEnv,
    _: JClass,
) -> jstring {
    to_jstring(&mut env, bridge_core_version())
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
    }
}
