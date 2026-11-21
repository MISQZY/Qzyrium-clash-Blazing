use qzyrium_mobile::{qzyrium_build_config, qzyrium_convert_subscription, qzyrium_free_string};
use std::ffi::{CStr, CString};

#[test]
fn test_c_abi_subscription_conversion() {
    let input = CString::new("ss://YWVzLTI1Ni1nY206cGFzc3dvcmQ@1.1.1.1:8388#Node1").unwrap();
    unsafe {
        let result_ptr = qzyrium_convert_subscription(input.as_ptr());
        assert!(!result_ptr.is_null());

        let result_str = CStr::from_ptr(result_ptr).to_str().unwrap();
        assert!(result_str.contains("proxies:"));
        assert!(result_str.contains("Node1"));

        qzyrium_free_string(result_ptr);
    }
}

#[test]
fn test_c_abi_build_config() {
    let yaml = CString::new("proxies:\n  - name: Test\n    type: direct\n").unwrap();
    unsafe {
        let result_ptr = qzyrium_build_config(yaml.as_ptr(), 7895, 9095);
        assert!(!result_ptr.is_null());

        let result_str = CStr::from_ptr(result_ptr).to_str().unwrap();
        assert!(result_str.contains("mixed-port: 7895"));
        assert!(result_str.contains("tun:"));

        qzyrium_free_string(result_ptr);
    }
}
