use qzyrium_mobile::{
    qzyrium_build_config, qzyrium_build_config_with_settings, qzyrium_convert_subscription,
    qzyrium_core_version, qzyrium_free_string, qzyrium_parse_clash_deep_link,
    qzyrium_parse_offline_proxies, qzyrium_resolve_effective_rules, qzyrium_validate_rule,
};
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
