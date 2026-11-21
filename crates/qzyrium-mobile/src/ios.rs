use qzyrium_core::{convert_subscription, ActiveConfigBuilder};
use std::ffi::{CStr, CString};
use std::os::raw::c_char;

#[no_mangle]
pub unsafe extern "C" fn qzyrium_convert_subscription(raw: *const c_char) -> *mut c_char {
    if raw.is_null() {
        return std::ptr::null_mut();
    }
    let c_str = CStr::from_ptr(raw);
    let Ok(str_slice) = c_str.to_str() else {
        return std::ptr::null_mut();
    };

    match convert_subscription(str_slice) {
        Ok(converted) => match CString::new(converted) {
            Ok(c_string) => c_string.into_raw(),
            Err(_) => std::ptr::null_mut(),
        },
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn qzyrium_build_config(
    profile_yaml: *const c_char,
    mixed_port: u16,
    controller_port: u16,
) -> *mut c_char {
    if profile_yaml.is_null() {
        return std::ptr::null_mut();
    }
    let c_str = CStr::from_ptr(profile_yaml);
    let Ok(str_slice) = c_str.to_str() else {
        return std::ptr::null_mut();
    };

    let builder = ActiveConfigBuilder::new(mixed_port, controller_port, None, true);
    match builder.render(str_slice) {
        Ok(rendered) => match CString::new(rendered) {
            Ok(c_string) => c_string.into_raw(),
            Err(_) => std::ptr::null_mut(),
        },
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn qzyrium_free_string(s: *mut c_char) {
    if !s.is_null() {
        let _ = CString::from_raw(s);
    }
}

#[no_mangle]
pub extern "C" fn qzyrium_core_version() -> *mut c_char {
    CString::new(qzyrium_core::core_version())
        .map(CString::into_raw)
        .unwrap_or(std::ptr::null_mut())
}
