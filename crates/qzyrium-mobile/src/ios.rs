//! C-ABI FFI surface for iOS (`XCFramework` / Swift `NEPacketTunnelProvider`) and macOS.

use crate::bridge::{
    bridge_build_config, bridge_build_config_with_settings,
    bridge_build_config_with_settings_result, bridge_check_app_update,
    bridge_collect_proxy_groups_from_yaml, bridge_convert_subscription, bridge_core_version,
    bridge_merge_rule_overrides, bridge_parse_base_rules_from_yaml, bridge_parse_clash_deep_link,
    bridge_parse_offline_proxies, bridge_parse_yaml_to_visual_rules,
    bridge_resolve_effective_rules, bridge_resolve_effective_rules_checked,
    bridge_serialize_rules_to_yaml, bridge_to_custom_rules, bridge_validate_rule,
};
use std::ffi::{CStr, CString};
use std::os::raw::c_char;

/// Decodes a C string pointer into UTF-8:
/// - `Ok(None)` if `ptr` is null.
/// - `Ok(Some(s))` if `ptr` points to valid NUL-terminated UTF-8.
/// - `Err(())` if `ptr` is non-null but contains invalid UTF-8.
unsafe fn ptr_to_str<'a>(ptr: *const c_char) -> Result<Option<&'a str>, ()> {
    if ptr.is_null() {
        return Ok(None);
    }
    CStr::from_ptr(ptr).to_str().map(Some).map_err(|_| ())
}

fn into_c_ptr(value: String) -> *mut c_char {
    CString::new(value)
        .map(CString::into_raw)
        .unwrap_or(std::ptr::null_mut())
}

fn catch_c_ptr(f: impl FnOnce() -> Option<String>) -> *mut c_char {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
        .ok()
        .flatten()
        .map(into_c_ptr)
        .unwrap_or(std::ptr::null_mut())
}

/// Catches panics across the C-ABI boundary and converts an `Option<String>` into an owned
/// NUL-terminated C string pointer (or null on panic, `None`, or interior NUL).
macro_rules! c_catch_ptr {
    ($body:block) => {
        catch_c_ptr(|| $body)
    };
}

/// Extracts a required non-null UTF-8 C string, returning `None` (null pointer) on null or invalid UTF-8.
macro_rules! c_req_str {
    ($ptr:expr) => {
        match unsafe { ptr_to_str($ptr) } {
            Ok(Some(s)) => s,
            _ => return None,
        }
    };
}

/// Extracts an optional UTF-8 C string with a default fallback on null, returning `None` on invalid UTF-8.
macro_rules! c_opt_str {
    ($ptr:expr) => {
        c_opt_str!($ptr, "")
    };
    ($ptr:expr, $default:expr) => {
        match unsafe { ptr_to_str($ptr) } {
            Ok(Some(s)) => s,
            Ok(None) => $default,
            Err(()) => return None,
        }
    };
}

/// # Safety
/// The input must be null or point to a readable NUL-terminated UTF-8 string.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_convert_subscription(raw: *const c_char) -> *mut c_char {
    c_catch_ptr!({
        let s = c_req_str!(raw);
        bridge_convert_subscription(s).ok()
    })
}

/// # Safety
/// The input must be null or point to a readable NUL-terminated UTF-8 string.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_build_config(
    profile_yaml: *const c_char,
    mixed_port: u16,
    controller_port: u16,
) -> *mut c_char {
    c_catch_ptr!({
        let yaml = c_req_str!(profile_yaml);
        bridge_build_config(yaml, i32::from(mixed_port), i32::from(controller_port)).ok()
    })
}

/// # Safety
/// All non-null pointers must point to valid NUL-terminated UTF-8 strings.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_build_config_with_settings(
    profile_yaml: *const c_char,
    settings_json: *const c_char,
    custom_rules_json: *const c_char,
) -> *mut c_char {
    c_catch_ptr!({
        let yaml = c_req_str!(profile_yaml);
        let settings = c_opt_str!(settings_json);
        let rules = c_opt_str!(custom_rules_json, "[]");
        bridge_build_config_with_settings(yaml, settings, rules).ok()
    })
}

/// # Safety
/// All non-null pointers must point to valid NUL-terminated UTF-8 strings.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_parse_offline_proxies(
    profile_yaml: *const c_char,
    run_dir: *const c_char,
    selected_json: *const c_char,
) -> *mut c_char {
    c_catch_ptr!({
        let yaml = c_opt_str!(profile_yaml);
        let dir = c_opt_str!(run_dir);
        let selected = c_opt_str!(selected_json, "{}");
        Some(bridge_parse_offline_proxies(yaml, dir, selected))
    })
}

/// # Safety
/// The input must be null or point to a readable NUL-terminated UTF-8 string.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_parse_clash_deep_link(uri: *const c_char) -> *mut c_char {
    c_catch_ptr!({
        let uri_str = c_opt_str!(uri);
        Some(bridge_parse_clash_deep_link(uri_str))
    })
}

/// # Safety
/// All non-null pointers must point to valid NUL-terminated UTF-8 strings.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_validate_rule(
    rule_type: *const c_char,
    payload: *const c_char,
) -> *mut c_char {
    c_catch_ptr!({
        let rt = c_opt_str!(rule_type);
        let pl = c_opt_str!(payload);
        Some(bridge_validate_rule(rt, pl))
    })
}

/// # Safety
/// All non-null pointers must point to valid NUL-terminated UTF-8 strings.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_resolve_effective_rules(
    base_rules_json: *const c_char,
    custom_rules_json: *const c_char,
) -> *mut c_char {
    c_catch_ptr!({
        let base = c_opt_str!(base_rules_json, "[]");
        let custom = c_opt_str!(custom_rules_json, "[]");
        Some(bridge_resolve_effective_rules(base, custom))
    })
}

/// # Safety
/// Pass null or an unchanged pointer returned by this library exactly once.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_free_string(s: *mut c_char) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if !s.is_null() {
            let _ = unsafe { CString::from_raw(s) };
        }
    }));
}

#[no_mangle]
pub extern "C" fn qzyrium_core_version() -> *mut c_char {
    c_catch_ptr!({ Some(bridge_core_version().to_string()) })
}

/// # Safety
/// All non-null pointers must point to valid NUL-terminated UTF-8 strings.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_check_app_update(
    target: *const c_char,
    current_version: *const c_char,
) -> *mut c_char {
    c_catch_ptr!({
        let tgt = c_opt_str!(target, "ios");
        let cur = c_opt_str!(current_version, "0.0.0");
        Some(bridge_check_app_update(tgt, cur))
    })
}

/// # Safety
/// All non-null pointers must point to valid NUL-terminated UTF-8 strings.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_build_config_with_settings_result(
    profile_yaml: *const c_char,
    settings_json: *const c_char,
    custom_rules_json: *const c_char,
) -> *mut c_char {
    c_catch_ptr!({
        let yaml = c_opt_str!(profile_yaml);
        let settings = c_opt_str!(settings_json);
        let rules = c_opt_str!(custom_rules_json, "[]");
        Some(bridge_build_config_with_settings_result(
            yaml, settings, rules,
        ))
    })
}

/// # Safety
/// All non-null pointers must point to valid NUL-terminated UTF-8 strings.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_resolve_effective_rules_checked(
    base_rules_json: *const c_char,
    custom_rules_json: *const c_char,
) -> *mut c_char {
    c_catch_ptr!({
        let base = c_opt_str!(base_rules_json, "[]");
        let custom = c_opt_str!(custom_rules_json, "[]");
        Some(bridge_resolve_effective_rules_checked(base, custom))
    })
}

/// # Safety
/// The input must be null or point to a readable NUL-terminated UTF-8 string.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_parse_base_rules_from_yaml(
    profile_yaml: *const c_char,
) -> *mut c_char {
    c_catch_ptr!({
        let yaml = c_opt_str!(profile_yaml);
        Some(bridge_parse_base_rules_from_yaml(yaml))
    })
}

/// # Safety
/// All non-null pointers must point to valid NUL-terminated UTF-8 strings.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_merge_rule_overrides(
    base_rules_json: *const c_char,
    custom_rules_json: *const c_char,
) -> *mut c_char {
    c_catch_ptr!({
        let base = c_opt_str!(base_rules_json, "[]");
        let custom = c_opt_str!(custom_rules_json, "[]");
        Some(bridge_merge_rule_overrides(base, custom))
    })
}

/// # Safety
/// The input must be null or point to a readable NUL-terminated UTF-8 string.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_to_custom_rules(
    visual_rules_json: *const c_char,
) -> *mut c_char {
    c_catch_ptr!({
        let vis = c_opt_str!(visual_rules_json, "[]");
        Some(bridge_to_custom_rules(vis))
    })
}

/// # Safety
/// The input must be null or point to a readable NUL-terminated UTF-8 string.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_serialize_rules_to_yaml(
    visual_rules_json: *const c_char,
) -> *mut c_char {
    c_catch_ptr!({
        let vis = c_opt_str!(visual_rules_json, "[]");
        Some(bridge_serialize_rules_to_yaml(vis))
    })
}

/// # Safety
/// All non-null pointers must point to valid NUL-terminated UTF-8 strings.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_parse_yaml_to_visual_rules(
    yaml_text: *const c_char,
    base_rules_json: *const c_char,
) -> *mut c_char {
    c_catch_ptr!({
        let yaml = c_opt_str!(yaml_text);
        let base = c_opt_str!(base_rules_json, "[]");
        Some(bridge_parse_yaml_to_visual_rules(yaml, base))
    })
}

/// # Safety
/// The input must be null or point to a readable NUL-terminated UTF-8 string.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_collect_proxy_groups_from_yaml(
    profile_yaml: *const c_char,
) -> *mut c_char {
    c_catch_ptr!({
        let yaml = c_opt_str!(profile_yaml);
        Some(bridge_collect_proxy_groups_from_yaml(yaml))
    })
}
