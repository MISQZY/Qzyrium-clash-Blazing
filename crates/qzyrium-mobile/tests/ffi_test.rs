use qzyrium_mobile::android::{
    bridge_build_config, bridge_build_config_with_settings, bridge_check_app_update,
    bridge_parse_offline_proxies, checked_ports,
};
use qzyrium_mobile::{
    qzyrium_build_config, qzyrium_build_config_with_settings, qzyrium_check_app_update,
    qzyrium_convert_subscription, qzyrium_core_version, qzyrium_free_string,
    qzyrium_parse_clash_deep_link, qzyrium_parse_offline_proxies, qzyrium_resolve_effective_rules,
    qzyrium_validate_rule,
};
use serde_json::Value;
use std::ffi::{CStr, CString};
use std::os::raw::c_char;
use std::ptr;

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

#[test]
fn test_c_abi_extended_ios_bridge() {
    let yaml = CString::new(
        "proxies:\n  - name: EU-1\n    type: ss\n    server: 1.1.1.1\n    port: 443\n    cipher: aes-256-gcm\n    password: pass\nproxy-groups:\n  - name: PROXY\n    type: select\n    proxies:\n      - EU-1\nrules:\n  - MATCH,PROXY\n",
    )
    .unwrap();
    let empty = CString::new("").unwrap();
    let rules = CString::new(
        r#"[{"id":"r1","type":"DOMAIN-SUFFIX","payload":"apple.com","proxy":"DIRECT","position":"top","enabled":true}]"#,
    )
    .unwrap();
    let base_rules = CString::new(r#"["MATCH,PROXY"]"#).unwrap();
    let sel = CString::new("{}").unwrap();
    let dl = CString::new("clash://install-config?url=https%3A%2F%2Fexample.com%2Fsub&name=iOS")
        .unwrap();
    let rt = CString::new("DOMAIN-SUFFIX").unwrap();
    let pl = CString::new("apple.com").unwrap();

    unsafe {
        let cfg = qzyrium_build_config_with_settings(yaml.as_ptr(), empty.as_ptr(), rules.as_ptr());
        assert!(!cfg.is_null());
        assert!(CStr::from_ptr(cfg)
            .to_str()
            .unwrap()
            .contains("DOMAIN-SUFFIX,apple.com,DIRECT"));
        qzyrium_free_string(cfg);

        let off = qzyrium_parse_offline_proxies(yaml.as_ptr(), empty.as_ptr(), sel.as_ptr());
        assert!(!off.is_null());
        assert!(CStr::from_ptr(off).to_str().unwrap().contains("PROXY"));
        qzyrium_free_string(off);

        let parsed_dl = qzyrium_parse_clash_deep_link(dl.as_ptr());
        assert!(!parsed_dl.is_null());
        assert!(CStr::from_ptr(parsed_dl).to_str().unwrap().contains("iOS"));
        qzyrium_free_string(parsed_dl);

        let val = qzyrium_validate_rule(rt.as_ptr(), pl.as_ptr());
        assert!(!val.is_null());
        assert!(CStr::from_ptr(val).to_str().unwrap().contains("true"));
        qzyrium_free_string(val);

        let eff = qzyrium_resolve_effective_rules(base_rules.as_ptr(), rules.as_ptr());
        assert!(!eff.is_null());
        assert!(CStr::from_ptr(eff)
            .to_str()
            .unwrap()
            .contains("DOMAIN-SUFFIX,apple.com,DIRECT"));
        qzyrium_free_string(eff);

        let ver = qzyrium_core_version();
        assert!(!ver.is_null());
        assert!(!CStr::from_ptr(ver).to_str().unwrap().is_empty());
        qzyrium_free_string(ver);
    }
}

#[test]
fn test_c_abi_null_inputs_and_free_null() {
    unsafe {
        // Freeing NULL must be a safe no-op.
        qzyrium_free_string(ptr::null_mut());

        // Required string parameters fail closed on NULL.
        assert!(qzyrium_convert_subscription(ptr::null()).is_null());
        assert!(qzyrium_build_config(ptr::null(), 7895, 9095).is_null());
        assert!(
            qzyrium_build_config_with_settings(ptr::null(), ptr::null(), ptr::null()).is_null()
        );

        // Optional string parameters handle NULL without UB and emit valid JSON schemas.
        let off = qzyrium_parse_offline_proxies(ptr::null(), ptr::null(), ptr::null());
        assert!(!off.is_null());
        let off_json: Value = serde_json::from_str(CStr::from_ptr(off).to_str().unwrap()).unwrap();
        assert!(off_json["groups"].is_array());
        assert!(off_json["nodes"].is_array());
        assert_eq!(off_json["groups"].as_array().unwrap().len(), 0);
        assert_eq!(off_json["nodes"].as_array().unwrap().len(), 0);
        qzyrium_free_string(off);

        let dl = qzyrium_parse_clash_deep_link(ptr::null());
        assert!(!dl.is_null());
        let dl_json: Value = serde_json::from_str(CStr::from_ptr(dl).to_str().unwrap()).unwrap();
        assert_eq!(dl_json["ok"], false);
        qzyrium_free_string(dl);

        let val = qzyrium_validate_rule(ptr::null(), ptr::null());
        assert!(!val.is_null());
        let val_json: Value = serde_json::from_str(CStr::from_ptr(val).to_str().unwrap()).unwrap();
        assert_eq!(val_json["valid"], false);
        qzyrium_free_string(val);

        let eff = qzyrium_resolve_effective_rules(ptr::null(), ptr::null());
        assert!(!eff.is_null());
        assert_eq!(CStr::from_ptr(eff).to_str().unwrap(), "[]");
        qzyrium_free_string(eff);
    }
}

#[test]
fn test_c_abi_invalid_utf8_fails_closed() {
    // NUL-terminated buffer containing invalid UTF-8 bytes.
    let bad_bytes: [u8; 3] = [0xff, 0xfe, 0x00];
    let bad_ptr = bad_bytes.as_ptr() as *const c_char;
    let valid_yaml = CString::new("proxies:\n  - name: Test\n    type: direct\n").unwrap();
    let empty = CString::new("").unwrap();

    unsafe {
        assert!(qzyrium_convert_subscription(bad_ptr).is_null());
        assert!(qzyrium_build_config(bad_ptr, 7895, 9095).is_null());
        assert!(qzyrium_build_config_with_settings(bad_ptr, empty.as_ptr(), empty.as_ptr()).is_null());
        assert!(qzyrium_build_config_with_settings(valid_yaml.as_ptr(), bad_ptr, empty.as_ptr()).is_null());
        assert!(qzyrium_build_config_with_settings(valid_yaml.as_ptr(), empty.as_ptr(), bad_ptr).is_null());
        assert!(qzyrium_parse_offline_proxies(bad_ptr, empty.as_ptr(), empty.as_ptr()).is_null());
        assert!(qzyrium_parse_offline_proxies(valid_yaml.as_ptr(), bad_ptr, empty.as_ptr()).is_null());
        assert!(qzyrium_parse_offline_proxies(valid_yaml.as_ptr(), empty.as_ptr(), bad_ptr).is_null());
        assert!(qzyrium_parse_clash_deep_link(bad_ptr).is_null());
        assert!(qzyrium_validate_rule(bad_ptr, empty.as_ptr()).is_null());
        assert!(qzyrium_validate_rule(empty.as_ptr(), bad_ptr).is_null());
        assert!(qzyrium_resolve_effective_rules(bad_ptr, empty.as_ptr()).is_null());
        assert!(qzyrium_resolve_effective_rules(empty.as_ptr(), bad_ptr).is_null());
        assert!(qzyrium_check_app_update(bad_ptr, empty.as_ptr()).is_null());
        assert!(qzyrium_check_app_update(empty.as_ptr(), bad_ptr).is_null());
    }
}

#[test]
fn test_invalid_ports_and_secret_generation() {
    let yaml = "proxies:\n  - name: Test\n    type: direct\n";
    let yaml_c = CString::new(yaml).unwrap();
    let rules_c = CString::new("[]").unwrap();

    // checked_ports rejects 0, out-of-range, and port collisions.
    assert_eq!(checked_ports(0, 9095), None);
    assert_eq!(checked_ports(7895, 0), None);
    assert_eq!(checked_ports(65536, 9095), None);
    assert_eq!(checked_ports(7895, 65536), None);
    assert_eq!(checked_ports(9095, 9095), None);

    // bridge_build_config rejects invalid/colliding ports and never emits an empty secret.
    assert!(bridge_build_config(yaml, 0, 9095).is_err());
    assert!(bridge_build_config(yaml, 65536, 9095).is_err());
    assert!(bridge_build_config(yaml, 9095, 9095).is_err());

    let cfg1 = bridge_build_config(yaml, 7895, 9095).expect("valid config 1");
    let cfg2 = bridge_build_config(yaml, 7895, 9095).expect("valid config 2");
    assert!(!cfg1.contains("secret: ''"));
    assert!(!cfg1.contains("secret: \"\""));
    assert!(cfg1.contains("secret:"));
    assert_ne!(cfg1, cfg2, "random controller secrets should differ per call");

    // bridge_build_config_with_settings & C-ABI reject invalid ports (0, 65536, colliding).
    for bad_settings in [
        r#"{"kernel":{"mixedPort":0}}"#,
        r#"{"kernel":{"controllerPort":0}}"#,
        r#"{"kernel":{"mixedPort":65536}}"#,
        r#"{"kernel":{"controllerPort":65536}}"#,
        r#"{"kernel":{"mixedPort":9095,"controllerPort":9095}}"#,
        r#"{"kernel":{"controllerSecret":""}}"#,
        r#"[]"#,
    ] {
        assert!(
            bridge_build_config_with_settings(yaml, bad_settings, "[]").is_err(),
            "expected error for settings: {bad_settings}"
        );
        let s_c = CString::new(bad_settings).unwrap();
        unsafe {
            assert!(
                qzyrium_build_config_with_settings(yaml_c.as_ptr(), s_c.as_ptr(), rules_c.as_ptr())
                    .is_null(),
                "expected NULL for settings: {bad_settings}"
            );
        }
    }

    // C-ABI qzyrium_build_config rejects 0 and colliding ports.
    unsafe {
        assert!(qzyrium_build_config(yaml_c.as_ptr(), 0, 9095).is_null());
        assert!(qzyrium_build_config(yaml_c.as_ptr(), 7895, 0).is_null());
        assert!(qzyrium_build_config(yaml_c.as_ptr(), 8080, 8080).is_null());
    }
}

#[test]
fn test_offline_proxies_schema_and_empty_run_dir() {
    let raw = bridge_parse_offline_proxies("not: [valid: yaml", "", "{}");
    let parsed: Value = serde_json::from_str(&raw).expect("valid JSON");
    assert!(parsed["groups"].is_array());
    assert!(parsed["nodes"].is_array());
    assert_eq!(parsed["nodes"].as_array().unwrap().len(), 0);
}

#[test]
fn test_check_app_update_unsupported_target_inside_tokio_runtime() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let out = rt.block_on(async { bridge_check_app_update("unsupported", "0.1.0") });
    let parsed: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(parsed["ok"], false);
}
