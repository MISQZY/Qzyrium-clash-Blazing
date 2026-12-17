//! C-ABI FFI surface for iOS (`XCFramework` / Swift `NEPacketTunnelProvider`) and macOS.

use crate::android::{
    bridge_build_config, bridge_build_config_with_settings, bridge_check_app_update,
    bridge_convert_subscription, bridge_core_version, bridge_parse_clash_deep_link,
    bridge_parse_offline_proxies, bridge_resolve_effective_rules, bridge_validate_rule,
};
use std::ffi::{CStr, CString};
use std::os::raw::c_char;

unsafe fn ptr_to_str<'a>(ptr: *const c_char) -> Option<&'a str> {
    if ptr.is_null() {
        return None;
    }
    CStr::from_ptr(ptr).to_str().ok()
}

fn into_c_ptr(value: String) -> *mut c_char {
    CString::new(value)
        .map(CString::into_raw)
        .unwrap_or(std::ptr::null_mut())
}

/// # Safety
/// The input must be null or point to a readable NUL-terminated UTF-8 string.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_convert_subscription(raw: *const c_char) -> *mut c_char {
    let Some(s) = ptr_to_str(raw) else {
        return std::ptr::null_mut();
    };
    bridge_convert_subscription(s)
        .map(into_c_ptr)
        .unwrap_or(std::ptr::null_mut())
}

/// # Safety
/// The input must be null or point to a readable NUL-terminated UTF-8 string.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_build_config(
    profile_yaml: *const c_char,
    mixed_port: u16,
    controller_port: u16,
) -> *mut c_char {
    let Some(yaml) = ptr_to_str(profile_yaml) else {
        return std::ptr::null_mut();
    };
    bridge_build_config(yaml, i32::from(mixed_port), i32::from(controller_port))
        .map(into_c_ptr)
        .unwrap_or(std::ptr::null_mut())
}

/// # Safety
/// All non-null pointers must point to valid NUL-terminated UTF-8 strings.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_build_config_with_settings(
    profile_yaml: *const c_char,
    settings_json: *const c_char,
    custom_rules_json: *const c_char,
) -> *mut c_char {
    let Some(yaml) = ptr_to_str(profile_yaml) else {
        return std::ptr::null_mut();
    };
    let settings = ptr_to_str(settings_json).unwrap_or("");
    let rules = ptr_to_str(custom_rules_json).unwrap_or("[]");
    bridge_build_config_with_settings(yaml, settings, rules)
        .map(into_c_ptr)
        .unwrap_or(std::ptr::null_mut())
}

/// # Safety
/// All non-null pointers must point to valid NUL-terminated UTF-8 strings.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_parse_offline_proxies(
    profile_yaml: *const c_char,
    run_dir: *const c_char,
    selected_json: *const c_char,
) -> *mut c_char {
    let yaml = ptr_to_str(profile_yaml).unwrap_or("");
    let dir = ptr_to_str(run_dir).unwrap_or("");
    let selected = ptr_to_str(selected_json).unwrap_or("{}");
    into_c_ptr(bridge_parse_offline_proxies(yaml, dir, selected))
}

/// # Safety
/// The input must be null or point to a readable NUL-terminated UTF-8 string.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_parse_clash_deep_link(uri: *const c_char) -> *mut c_char {
    let uri_str = ptr_to_str(uri).unwrap_or("");
    into_c_ptr(bridge_parse_clash_deep_link(uri_str))
}

/// # Safety
/// All non-null pointers must point to valid NUL-terminated UTF-8 strings.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_validate_rule(
    rule_type: *const c_char,
    payload: *const c_char,
) -> *mut c_char {
    let rt = ptr_to_str(rule_type).unwrap_or("");
    let pl = ptr_to_str(payload).unwrap_or("");
    into_c_ptr(bridge_validate_rule(rt, pl))
}

/// # Safety
/// All non-null pointers must point to valid NUL-terminated UTF-8 strings.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_resolve_effective_rules(
    base_rules_json: *const c_char,
    custom_rules_json: *const c_char,
) -> *mut c_char {
    let base = ptr_to_str(base_rules_json).unwrap_or("[]");
    let custom = ptr_to_str(custom_rules_json).unwrap_or("[]");
    into_c_ptr(bridge_resolve_effective_rules(base, custom))
}

/// # Safety
/// Pass null or an unchanged pointer returned by this library exactly once.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_free_string(s: *mut c_char) {
    if !s.is_null() {
        let _ = CString::from_raw(s);
    }
}

#[no_mangle]
pub extern "C" fn qzyrium_core_version() -> *mut c_char {
    into_c_ptr(bridge_core_version().to_string())
}

/// # Safety
/// All non-null pointers must point to valid NUL-terminated UTF-8 strings.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_check_app_update(
    target: *const c_char,
    current_version: *const c_char,
) -> *mut c_char {
    let tgt = ptr_to_str(target).unwrap_or("ios");
    let cur = ptr_to_str(current_version).unwrap_or("0.0.0");
    into_c_ptr(bridge_check_app_update(tgt, cur))
}
