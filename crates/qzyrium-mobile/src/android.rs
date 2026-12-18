//! Android JNI bridge for `com.qzyrium.vpn.NativeCore`.
//!
//! All core logic lives in host-testable `bridge_*` functions in [`crate::bridge`]
//! (re-exported here for backwards compatibility), while `#[cfg(target_os = "android")]`
//! exposes thin JNI entry points.

pub use crate::bridge::*;

#[cfg(target_os = "android")]
use jni::objects::{JClass, JString};
#[cfg(target_os = "android")]
use jni::sys::{jboolean, jint, jstring};
#[cfg(target_os = "android")]
use jni::JNIEnv;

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
fn catch_jni_string<'local>(
    env: &mut JNIEnv<'local>,
    f: impl FnOnce(&mut JNIEnv<'local>) -> Option<String>,
) -> jstring {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match f(env) {
        Some(s) => to_jstring(env, &s),
        None => std::ptr::null_mut(),
    }))
    .unwrap_or(std::ptr::null_mut())
}

/// Catches panics across the JNI boundary and converts an `Option<String>` into a `jstring`
/// (returning null on panic, `None`, or JNI string allocation error).
#[cfg(target_os = "android")]
macro_rules! jni_catch_string {
    ($env:ident, { $($body:tt)* }) => {
        catch_jni_string(&mut $env, |$env| {
            let _ = &$env;
            $($body)*
        })
    };
}

/// Extracts a required non-null `JString`, returning `None` (null `jstring`) on null or JNI error.
#[cfg(target_os = "android")]
macro_rules! jni_req_str {
    ($env:expr, $arg:expr) => {
        match jstr_checked($env, &$arg) {
            Ok(Some(s)) => s,
            _ => return None,
        }
    };
}

/// Extracts an optional `JString` with a default fallback on null, returning `None` on JNI error.
#[cfg(target_os = "android")]
macro_rules! jni_str_arg {
    ($env:expr, $arg:expr) => {
        jni_str_arg!($env, $arg, "")
    };
    ($env:expr, $arg:expr, $default:expr) => {
        match jstr_checked($env, &$arg) {
            Ok(Some(s)) => std::borrow::Cow::Owned(s),
            Ok(None) => std::borrow::Cow::Borrowed($default),
            Err(()) => return None,
        }
    };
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
    jni_catch_string!(env, {
        let input_str = jni_req_str!(env, input);
        bridge_convert_subscription(&input_str).ok()
    })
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
    jni_catch_string!(env, {
        let yaml_str = jni_req_str!(env, profile_yaml);
        bridge_build_config(&yaml_str, mixed_port, controller_port).ok()
    })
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
    jni_catch_string!(env, {
        let yaml_str = jni_req_str!(env, profile_yaml);
        let settings_str = jni_str_arg!(env, settings_json);
        let rules_str = jni_str_arg!(env, custom_rules_json);
        bridge_build_config_with_settings(&yaml_str, &settings_str, &rules_str).ok()
    })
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
    jni_catch_string!(env, {
        let yaml = jni_str_arg!(env, profile_yaml);
        let dir = jni_str_arg!(env, run_dir);
        let selected = jni_str_arg!(env, selected_json);
        Some(bridge_parse_offline_proxies(&yaml, &dir, &selected))
    })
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
    jni_catch_string!(env, {
        let uri_str = jni_str_arg!(env, uri);
        Some(bridge_parse_clash_deep_link(&uri_str))
    })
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
    jni_catch_string!(env, {
        let rt = jni_str_arg!(env, rule_type);
        let pl = jni_str_arg!(env, payload);
        Some(bridge_validate_rule(&rt, &pl))
    })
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
    jni_catch_string!(env, {
        let base = jni_str_arg!(env, base_rules_json);
        let custom = jni_str_arg!(env, custom_rules_json);
        Some(bridge_resolve_effective_rules(&base, &custom))
    })
}

#[cfg(target_os = "android")]
/// # Safety
/// The JVM must supply a valid JNI environment and local references for this call.
#[no_mangle]
pub unsafe extern "system" fn Java_com_qzyrium_vpn_NativeCore_coreVersion(
    mut env: JNIEnv,
    _: JClass,
) -> jstring {
    jni_catch_string!(env, { Some(bridge_core_version().to_owned()) })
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
    jni_catch_string!(env, {
        let line_str = jni_str_arg!(env, line);
        Some(bridge_parse_mihomo_log_line(&line_str))
    })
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
    jni_catch_string!(env, {
        let tgt = jni_str_arg!(env, target, "android");
        let ver = jni_str_arg!(env, current_version, "0.0.0");
        Some(bridge_check_app_update(&tgt, &ver))
    })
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
    jni_catch_string!(env, {
        let yaml = jni_str_arg!(env, profile_yaml);
        let dir = jni_str_arg!(env, run_dir);
        let groups = jni_str_arg!(env, groups_json, "[]");
        let nodes = jni_str_arg!(env, nodes_json, "{}");
        let conns = jni_str_arg!(env, connections_json, "[]");
        let origin = jni_str_arg!(env, origin_json);
        let country = jni_str_arg!(env, fallback_country);
        let mode_str = jni_str_arg!(env, mode, "rule");
        Some(bridge_resolve_globe_locations(
            &yaml,
            &dir,
            &groups,
            &nodes,
            &conns,
            &origin,
            &country,
            &mode_str,
            core_running != 0,
        ))
    })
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
    jni_catch_string!(env, {
        let yaml = jni_str_arg!(env, profile_yaml);
        let settings = jni_str_arg!(env, settings_json);
        let rules = jni_str_arg!(env, custom_rules_json);
        Some(bridge_build_config_with_settings_result(
            &yaml, &settings, &rules,
        ))
    })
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
    jni_catch_string!(env, {
        let base = jni_str_arg!(env, base_rules_json);
        let custom = jni_str_arg!(env, custom_rules_json);
        Some(bridge_resolve_effective_rules_checked(&base, &custom))
    })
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
    jni_catch_string!(env, {
        let yaml = jni_str_arg!(env, profile_yaml);
        Some(bridge_parse_base_rules_from_yaml(&yaml))
    })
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
    jni_catch_string!(env, {
        let base = jni_str_arg!(env, base_rules_json);
        let custom = jni_str_arg!(env, custom_rules_json);
        Some(bridge_merge_rule_overrides(&base, &custom))
    })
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
    jni_catch_string!(env, {
        let vis = jni_str_arg!(env, visual_rules_json);
        Some(bridge_to_custom_rules(&vis))
    })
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
    jni_catch_string!(env, {
        let vis = jni_str_arg!(env, visual_rules_json);
        Some(bridge_serialize_rules_to_yaml(&vis))
    })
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
    jni_catch_string!(env, {
        let yaml = jni_str_arg!(env, yaml_text);
        let base = jni_str_arg!(env, base_rules_json);
        Some(bridge_parse_yaml_to_visual_rules(&yaml, &base))
    })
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
    jni_catch_string!(env, {
        let yaml = jni_str_arg!(env, profile_yaml);
        Some(bridge_collect_proxy_groups_from_yaml(&yaml))
    })
}
