//! C-ABI FFI surface for iOS (`XCFramework` / Swift `NEPacketTunnelProvider`) and macOS.

use crate::android::{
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

/// # Safety
/// The input must be null or point to a readable NUL-terminated UTF-8 string.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_convert_subscription(raw: *const c_char) -> *mut c_char {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Ok(Some(s)) = (unsafe { ptr_to_str(raw) }) else {
            return std::ptr::null_mut();
        };
        bridge_convert_subscription(s)
            .map(into_c_ptr)
            .unwrap_or(std::ptr::null_mut())
    }))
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
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Ok(Some(yaml)) = (unsafe { ptr_to_str(profile_yaml) }) else {
            return std::ptr::null_mut();
        };
        bridge_build_config(yaml, i32::from(mixed_port), i32::from(controller_port))
            .map(into_c_ptr)
            .unwrap_or(std::ptr::null_mut())
    }))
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
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Ok(Some(yaml)) = (unsafe { ptr_to_str(profile_yaml) }) else {
            return std::ptr::null_mut();
        };
        let Ok(settings_opt) = (unsafe { ptr_to_str(settings_json) }) else {
            return std::ptr::null_mut();
        };
        let Ok(rules_opt) = (unsafe { ptr_to_str(custom_rules_json) }) else {
            return std::ptr::null_mut();
        };
        let settings = settings_opt.unwrap_or("");
        let rules = rules_opt.unwrap_or("[]");
        bridge_build_config_with_settings(yaml, settings, rules)
            .map(into_c_ptr)
            .unwrap_or(std::ptr::null_mut())
    }))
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
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Ok(yaml_opt) = (unsafe { ptr_to_str(profile_yaml) }) else {
            return std::ptr::null_mut();
        };
        let Ok(dir_opt) = (unsafe { ptr_to_str(run_dir) }) else {
            return std::ptr::null_mut();
        };
        let Ok(selected_opt) = (unsafe { ptr_to_str(selected_json) }) else {
            return std::ptr::null_mut();
        };
        into_c_ptr(bridge_parse_offline_proxies(
            yaml_opt.unwrap_or(""),
            dir_opt.unwrap_or(""),
            selected_opt.unwrap_or("{}"),
        ))
    }))
    .unwrap_or(std::ptr::null_mut())
}

/// # Safety
/// The input must be null or point to a readable NUL-terminated UTF-8 string.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_parse_clash_deep_link(uri: *const c_char) -> *mut c_char {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Ok(uri_opt) = (unsafe { ptr_to_str(uri) }) else {
            return std::ptr::null_mut();
        };
        into_c_ptr(bridge_parse_clash_deep_link(uri_opt.unwrap_or("")))
    }))
    .unwrap_or(std::ptr::null_mut())
}

/// # Safety
/// All non-null pointers must point to valid NUL-terminated UTF-8 strings.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_validate_rule(
    rule_type: *const c_char,
    payload: *const c_char,
) -> *mut c_char {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Ok(rt_opt) = (unsafe { ptr_to_str(rule_type) }) else {
            return std::ptr::null_mut();
        };
        let Ok(pl_opt) = (unsafe { ptr_to_str(payload) }) else {
            return std::ptr::null_mut();
        };
        into_c_ptr(bridge_validate_rule(
            rt_opt.unwrap_or(""),
            pl_opt.unwrap_or(""),
        ))
    }))
    .unwrap_or(std::ptr::null_mut())
}

/// # Safety
/// All non-null pointers must point to valid NUL-terminated UTF-8 strings.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_resolve_effective_rules(
    base_rules_json: *const c_char,
    custom_rules_json: *const c_char,
) -> *mut c_char {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Ok(base_opt) = (unsafe { ptr_to_str(base_rules_json) }) else {
            return std::ptr::null_mut();
        };
        let Ok(custom_opt) = (unsafe { ptr_to_str(custom_rules_json) }) else {
            return std::ptr::null_mut();
        };
        into_c_ptr(bridge_resolve_effective_rules(
            base_opt.unwrap_or("[]"),
            custom_opt.unwrap_or("[]"),
        ))
    }))
    .unwrap_or(std::ptr::null_mut())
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
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        into_c_ptr(bridge_core_version().to_string())
    }))
    .unwrap_or(std::ptr::null_mut())
}

/// # Safety
/// All non-null pointers must point to valid NUL-terminated UTF-8 strings.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_check_app_update(
    target: *const c_char,
    current_version: *const c_char,
) -> *mut c_char {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Ok(tgt_opt) = (unsafe { ptr_to_str(target) }) else {
            return std::ptr::null_mut();
        };
        let Ok(cur_opt) = (unsafe { ptr_to_str(current_version) }) else {
            return std::ptr::null_mut();
        };
        into_c_ptr(bridge_check_app_update(
            tgt_opt.unwrap_or("ios"),
            cur_opt.unwrap_or("0.0.0"),
        ))
    }))
    .unwrap_or(std::ptr::null_mut())
}

/// # Safety
/// All non-null pointers must point to valid NUL-terminated UTF-8 strings.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_build_config_with_settings_result(
    profile_yaml: *const c_char,
    settings_json: *const c_char,
    custom_rules_json: *const c_char,
) -> *mut c_char {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Ok(yaml_opt) = (unsafe { ptr_to_str(profile_yaml) }) else {
            return std::ptr::null_mut();
        };
        let Ok(settings_opt) = (unsafe { ptr_to_str(settings_json) }) else {
            return std::ptr::null_mut();
        };
        let Ok(rules_opt) = (unsafe { ptr_to_str(custom_rules_json) }) else {
            return std::ptr::null_mut();
        };
        into_c_ptr(bridge_build_config_with_settings_result(
            yaml_opt.unwrap_or(""),
            settings_opt.unwrap_or(""),
            rules_opt.unwrap_or("[]"),
        ))
    }))
    .unwrap_or(std::ptr::null_mut())
}

/// # Safety
/// All non-null pointers must point to valid NUL-terminated UTF-8 strings.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_resolve_effective_rules_checked(
    base_rules_json: *const c_char,
    custom_rules_json: *const c_char,
) -> *mut c_char {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Ok(base_opt) = (unsafe { ptr_to_str(base_rules_json) }) else {
            return std::ptr::null_mut();
        };
        let Ok(custom_opt) = (unsafe { ptr_to_str(custom_rules_json) }) else {
            return std::ptr::null_mut();
        };
        into_c_ptr(bridge_resolve_effective_rules_checked(
            base_opt.unwrap_or("[]"),
            custom_opt.unwrap_or("[]"),
        ))
    }))
    .unwrap_or(std::ptr::null_mut())
}

/// # Safety
/// The input must be null or point to a readable NUL-terminated UTF-8 string.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_parse_base_rules_from_yaml(
    profile_yaml: *const c_char,
) -> *mut c_char {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Ok(yaml_opt) = (unsafe { ptr_to_str(profile_yaml) }) else {
            return std::ptr::null_mut();
        };
        into_c_ptr(bridge_parse_base_rules_from_yaml(yaml_opt.unwrap_or("")))
    }))
    .unwrap_or(std::ptr::null_mut())
}

/// # Safety
/// All non-null pointers must point to valid NUL-terminated UTF-8 strings.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_merge_rule_overrides(
    base_rules_json: *const c_char,
    custom_rules_json: *const c_char,
) -> *mut c_char {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Ok(base_opt) = (unsafe { ptr_to_str(base_rules_json) }) else {
            return std::ptr::null_mut();
        };
        let Ok(custom_opt) = (unsafe { ptr_to_str(custom_rules_json) }) else {
            return std::ptr::null_mut();
        };
        into_c_ptr(bridge_merge_rule_overrides(
            base_opt.unwrap_or("[]"),
            custom_opt.unwrap_or("[]"),
        ))
    }))
    .unwrap_or(std::ptr::null_mut())
}

/// # Safety
/// The input must be null or point to a readable NUL-terminated UTF-8 string.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_to_custom_rules(
    visual_rules_json: *const c_char,
) -> *mut c_char {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Ok(vis_opt) = (unsafe { ptr_to_str(visual_rules_json) }) else {
            return std::ptr::null_mut();
        };
        into_c_ptr(bridge_to_custom_rules(vis_opt.unwrap_or("[]")))
    }))
    .unwrap_or(std::ptr::null_mut())
}

/// # Safety
/// The input must be null or point to a readable NUL-terminated UTF-8 string.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_serialize_rules_to_yaml(
    visual_rules_json: *const c_char,
) -> *mut c_char {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Ok(vis_opt) = (unsafe { ptr_to_str(visual_rules_json) }) else {
            return std::ptr::null_mut();
        };
        into_c_ptr(bridge_serialize_rules_to_yaml(vis_opt.unwrap_or("[]")))
    }))
    .unwrap_or(std::ptr::null_mut())
}

/// # Safety
/// All non-null pointers must point to valid NUL-terminated UTF-8 strings.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_parse_yaml_to_visual_rules(
    yaml_text: *const c_char,
    base_rules_json: *const c_char,
) -> *mut c_char {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Ok(yaml_opt) = (unsafe { ptr_to_str(yaml_text) }) else {
            return std::ptr::null_mut();
        };
        let Ok(base_opt) = (unsafe { ptr_to_str(base_rules_json) }) else {
            return std::ptr::null_mut();
        };
        into_c_ptr(bridge_parse_yaml_to_visual_rules(
            yaml_opt.unwrap_or(""),
            base_opt.unwrap_or("[]"),
        ))
    }))
    .unwrap_or(std::ptr::null_mut())
}

/// # Safety
/// The input must be null or point to a readable NUL-terminated UTF-8 string.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_collect_proxy_groups_from_yaml(
    profile_yaml: *const c_char,
) -> *mut c_char {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Ok(yaml_opt) = (unsafe { ptr_to_str(profile_yaml) }) else {
            return std::ptr::null_mut();
        };
        into_c_ptr(bridge_collect_proxy_groups_from_yaml(
            yaml_opt.unwrap_or(""),
        ))
    }))
    .unwrap_or(std::ptr::null_mut())
}
