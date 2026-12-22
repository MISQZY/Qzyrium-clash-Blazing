//! C-ABI FFI surface for iOS (`XCFramework` / Swift `NEPacketTunnelProvider`) and macOS.

use crate::bridge::{
    bridge_build_config, bridge_build_config_with_settings,
    bridge_build_config_with_settings_result, bridge_check_app_update, bridge_check_app_update_ex,
    bridge_classify_service_check, bridge_collect_proxy_groups_from_yaml,
    bridge_convert_subscription, bridge_core_version, bridge_decrypt_backup_json,
    bridge_download_and_sanitize_background, bridge_download_geo_file_result,
    bridge_encrypt_backup_json, bridge_fetch_direct_origin, bridge_fetch_profile_logo,
    bridge_fetch_subscription, bridge_is_blocked_ip, bridge_localize_core_error,
    bridge_merge_rule_overrides, bridge_normalize_mobile_backup_json_result,
    bridge_parse_base_rules_from_yaml, bridge_parse_clash_deep_link, bridge_parse_mihomo_log_line,
    bridge_parse_offline_proxies, bridge_parse_subscription_metadata,
    bridge_parse_yaml_to_visual_rules, bridge_resolve_effective_rules,
    bridge_resolve_effective_rules_checked, bridge_resolve_globe_locations,
    bridge_resolve_theme_palette, bridge_run_service_checks_result, bridge_sample_theme_template,
    bridge_sanitize_settings_json, bridge_serialize_rules_to_yaml, bridge_service_check_presets,
    bridge_to_custom_rules, bridge_validate_custom_theme_result,
    bridge_validate_external_url_result, bridge_validate_rule,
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
    let sanitized = if value.as_bytes().contains(&0) {
        value.replace('\0', "")
    } else {
        value
    };
    CString::new(sanitized)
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
/// NUL-terminated C string pointer (stripping any interior NUL bytes; null on panic or `None`).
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

/// Declarative table macro generating `#[no_mangle] pub unsafe extern "C"` C-string shims.
macro_rules! define_c_str_fns {
    (@arg req, $arg:ident) => {
        c_req_str!($arg)
    };
    (@arg opt, $arg:ident) => {
        c_opt_str!($arg)
    };
    (@arg opt, $arg:ident, $default:expr) => {
        c_opt_str!($arg, $default)
    };
    (@ret Result, $call:expr) => {
        ($call).ok()
    };
    (@ret String, $call:expr) => {
        Some($call)
    };
    (@ret StaticStr, $call:expr) => {
        Some($call.to_string())
    };
    (@fn $c_name:ident () => $ret_kind:ident $bridge:ident) => {
        #[no_mangle]
        pub extern "C" fn $c_name() -> *mut c_char {
            c_catch_ptr!({
                define_c_str_fns!(@ret $ret_kind, $bridge())
            })
        }
    };
    (@fn $c_name:ident ( $( $mode:ident $arg:ident $(= $default:expr)? ),+ $(,)? ) => $ret_kind:ident $bridge:ident) => {
        /// # Safety
        /// All non-null pointers must point to valid NUL-terminated UTF-8 strings.
        #[no_mangle]
        pub unsafe extern "C" fn $c_name(
            $( $arg: *const c_char ),+
        ) -> *mut c_char {
            c_catch_ptr!({
                $( let $arg = define_c_str_fns!(@arg $mode, $arg $(, $default)?); )+
                define_c_str_fns!(@ret $ret_kind, $bridge( $( $arg ),+ ))
            })
        }
    };
    ($(
        $c_name:ident ( $( $mode:ident $arg:ident $(= $default:expr)? ),* $(,)? )
            => $ret_kind:ident $bridge:ident ;
    )*) => {
        $(
            define_c_str_fns!(@fn $c_name ( $( $mode $arg $(= $default)? ),* ) => $ret_kind $bridge);
        )*
    };
}

define_c_str_fns! {
    qzyrium_convert_subscription(req raw)
        => Result bridge_convert_subscription;
    qzyrium_build_config_with_settings(
        req profile_yaml,
        opt settings_json,
        opt custom_rules_json = "[]",
    ) => Result bridge_build_config_with_settings;
    qzyrium_build_config_with_settings_result(
        opt profile_yaml,
        opt settings_json,
        opt custom_rules_json = "[]",
    ) => String bridge_build_config_with_settings_result;
    qzyrium_parse_offline_proxies(
        opt profile_yaml,
        opt run_dir,
        opt selected_json = "{}",
    ) => String bridge_parse_offline_proxies;
    qzyrium_parse_clash_deep_link(opt uri)
        => String bridge_parse_clash_deep_link;
    qzyrium_validate_rule(opt rule_type, opt payload)
        => String bridge_validate_rule;
    qzyrium_resolve_effective_rules(
        opt base_rules_json = "[]",
        opt custom_rules_json = "[]",
    ) => String bridge_resolve_effective_rules;
    qzyrium_resolve_effective_rules_checked(
        opt base_rules_json = "[]",
        opt custom_rules_json = "[]",
    ) => String bridge_resolve_effective_rules_checked;
    qzyrium_parse_base_rules_from_yaml(opt profile_yaml)
        => String bridge_parse_base_rules_from_yaml;
    qzyrium_merge_rule_overrides(
        opt base_rules_json = "[]",
        opt custom_rules_json = "[]",
    ) => String bridge_merge_rule_overrides;
    qzyrium_to_custom_rules(opt visual_rules_json = "[]")
        => String bridge_to_custom_rules;
    qzyrium_serialize_rules_to_yaml(opt visual_rules_json = "[]")
        => String bridge_serialize_rules_to_yaml;
    qzyrium_parse_yaml_to_visual_rules(
        opt yaml_text,
        opt base_rules_json = "[]",
    ) => String bridge_parse_yaml_to_visual_rules;
    qzyrium_collect_proxy_groups_from_yaml(opt profile_yaml)
        => String bridge_collect_proxy_groups_from_yaml;
    qzyrium_validate_custom_theme(opt raw_json)
        => String bridge_validate_custom_theme_result;
    qzyrium_parse_subscription_metadata(
        opt headers_json = "{}",
        opt yaml_content,
    ) => String bridge_parse_subscription_metadata;
    qzyrium_check_app_update(
        opt target = "ios",
        opt current_version = "0.0.0",
    ) => String bridge_check_app_update;
    qzyrium_check_app_update_ex(
        opt target = "ios",
        opt current_version = "0.0.0",
        opt preferred_abis_csv,
        opt fallback_proxy,
    ) => String bridge_check_app_update_ex;
    qzyrium_encrypt_backup_json(
        req plaintext_json,
        opt password,
    ) => String bridge_encrypt_backup_json;
    qzyrium_decrypt_backup_json(
        req raw_json,
        opt password,
    ) => String bridge_decrypt_backup_json;
    qzyrium_download_geo_file(
        opt file_name,
        opt dest_dir,
        opt mirror_prefix,
        opt fallback_proxy,
    ) => String bridge_download_geo_file_result;
    qzyrium_core_version()
        => StaticStr bridge_core_version;
    qzyrium_sample_theme_template()
        => String bridge_sample_theme_template;
    qzyrium_service_check_presets()
        => String bridge_service_check_presets;
    qzyrium_parse_mihomo_log_line(opt raw)
        => String bridge_parse_mihomo_log_line;
    qzyrium_normalize_mobile_backup_json(
        opt raw_json,
    ) => String bridge_normalize_mobile_backup_json_result;
    qzyrium_localize_core_error(
        opt raw,
        opt locale = "en",
    ) => String bridge_localize_core_error;
    qzyrium_fetch_direct_origin()
        => String bridge_fetch_direct_origin;
    qzyrium_fetch_subscription(
        opt url,
        opt user_agent,
        opt hwid_salt,
        opt proxy_url,
    ) => String bridge_fetch_subscription;
    qzyrium_fetch_profile_logo(
        opt url,
        opt cache_dir,
    ) => String bridge_fetch_profile_logo;
    qzyrium_download_and_sanitize_background(
        opt url,
        opt cache_dir,
        opt fallback_proxy,
    ) => String bridge_download_and_sanitize_background;
    qzyrium_sanitize_settings_json(
        opt raw_json,
    ) => String bridge_sanitize_settings_json;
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
/// Pass null or an unchanged pointer returned by this library exactly once.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_free_string(s: *mut c_char) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if !s.is_null() {
            let _ = unsafe { CString::from_raw(s) };
        }
    }));
}

/// # Safety
/// All non-null pointers must point to valid NUL-terminated UTF-8 strings.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_classify_service_check(
    target_json: *const c_char,
    status_code: u16,
    body: *const c_char,
    final_url: *const c_char,
    region_hint: *const c_char,
) -> *mut c_char {
    c_catch_ptr!({
        let target = c_opt_str!(target_json, "{}");
        let body_s = c_opt_str!(body);
        let url_s = c_opt_str!(final_url);
        let region_s = c_opt_str!(region_hint);
        Some(bridge_classify_service_check(
            target,
            status_code,
            body_s,
            url_s,
            region_s,
        ))
    })
}

/// # Safety
/// All non-null pointers must point to valid NUL-terminated UTF-8 strings.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn qzyrium_resolve_globe_locations(
    profile_yaml: *const c_char,
    run_dir: *const c_char,
    groups_json: *const c_char,
    nodes_json: *const c_char,
    connections_json: *const c_char,
    origin_json: *const c_char,
    fallback_country: *const c_char,
    mode: *const c_char,
    core_running: bool,
) -> *mut c_char {
    c_catch_ptr!({
        let yaml = c_opt_str!(profile_yaml);
        let dir = c_opt_str!(run_dir);
        let groups = c_opt_str!(groups_json, "[]");
        let nodes = c_opt_str!(nodes_json, "{}");
        let conns = c_opt_str!(connections_json, "[]");
        let origin = c_opt_str!(origin_json);
        let country = c_opt_str!(fallback_country);
        let mode_str = c_opt_str!(mode, "rule");
        Some(bridge_resolve_globe_locations(
            yaml,
            dir,
            groups,
            nodes,
            conns,
            origin,
            country,
            mode_str,
            core_running,
        ))
    })
}

/// # Safety
/// `url` must be null or a valid NUL-terminated UTF-8 C string.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_validate_external_url(
    url: *const c_char,
    allow_http: bool,
) -> *mut c_char {
    c_catch_ptr!({
        let raw_url = c_opt_str!(url);
        Some(bridge_validate_external_url_result(raw_url, allow_http))
    })
}

/// # Safety
/// `ip` must be null or a valid NUL-terminated UTF-8 C string.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_is_blocked_ip(ip: *const c_char) -> bool {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match unsafe {
        ptr_to_str(ip)
    } {
        Ok(Some(s)) => bridge_is_blocked_ip(s),
        _ => true,
    }))
    .unwrap_or(true)
}

/// # Safety
/// All non-null pointers must point to valid NUL-terminated UTF-8 strings.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_resolve_theme_palette(
    preference: *const c_char,
    is_system_dark: bool,
    custom_pack_json: *const c_char,
) -> *mut c_char {
    c_catch_ptr!({
        let pref = c_opt_str!(preference, "dark");
        let custom = c_opt_str!(custom_pack_json);
        Some(bridge_resolve_theme_palette(pref, is_system_dark, custom))
    })
}

/// # Safety
/// All non-null pointers must point to valid NUL-terminated UTF-8 strings.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_run_service_checks(
    mixed_port: u16,
    node_name: *const c_char,
    targets_json: *const c_char,
) -> *mut c_char {
    c_catch_ptr!({
        let node = c_opt_str!(node_name);
        let targets = c_opt_str!(targets_json);
        Some(bridge_run_service_checks_result(mixed_port, node, targets))
    })
}

/// # Safety
/// All non-null pointers must point to valid NUL-terminated UTF-8 strings.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_convert_subscription_with_options(
    input: *const c_char,
    include_auto_group: bool,
    auto_interval_secs: u64,
    auto_max_candidates: usize,
) -> *mut c_char {
    c_catch_ptr!({
        let raw = c_req_str!(input);
        crate::bridge::bridge_convert_subscription_with_options(
            raw,
            include_auto_group,
            auto_interval_secs,
            auto_max_candidates,
        )
        .ok()
    })
}

/// # Safety
/// All non-null pointers must point to valid NUL-terminated UTF-8 strings.
#[no_mangle]
pub unsafe extern "C" fn qzyrium_fetch_subscription_with_options(
    url: *const c_char,
    user_agent: *const c_char,
    hwid_salt: *const c_char,
    proxy_url: *const c_char,
    include_auto_group: bool,
    auto_interval_secs: u64,
    auto_max_candidates: usize,
) -> *mut c_char {
    c_catch_ptr!({
        let u = c_opt_str!(url);
        let ua = c_opt_str!(user_agent);
        let salt = c_opt_str!(hwid_salt);
        let proxy = c_opt_str!(proxy_url);
        Some(crate::bridge::bridge_fetch_subscription_with_options(
            u,
            ua,
            salt,
            proxy,
            include_auto_group,
            auto_interval_secs,
            auto_max_candidates,
        ))
    })
}
