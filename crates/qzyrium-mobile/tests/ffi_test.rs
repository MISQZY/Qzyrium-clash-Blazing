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

#[test]
fn test_mobile_rule_editor_and_error_reporting_ffi() {
    use qzyrium_mobile::android::{
        bridge_build_config_with_settings_result, bridge_collect_proxy_groups_from_yaml,
        bridge_merge_rule_overrides, bridge_parse_base_rules_from_yaml,
        bridge_parse_yaml_to_visual_rules, bridge_resolve_effective_rules_checked,
        bridge_serialize_rules_to_yaml, bridge_to_custom_rules, bridge_validate_rule,
    };
    use qzyrium_mobile::{
        qzyrium_build_config_with_settings_result, qzyrium_collect_proxy_groups_from_yaml,
        qzyrium_merge_rule_overrides, qzyrium_parse_base_rules_from_yaml,
        qzyrium_parse_yaml_to_visual_rules, qzyrium_resolve_effective_rules_checked,
        qzyrium_serialize_rules_to_yaml, qzyrium_to_custom_rules,
    };

    // Validation catches empty/unknown rule types and supports SUB-RULE
    let empty_rt: Value = serde_json::from_str(&bridge_validate_rule("", "foo")).unwrap();
    assert_eq!(empty_rt["valid"], false);
    let sub_ok: Value =
        serde_json::from_str(&bridge_validate_rule("SUB-RULE", "(NETWORK,tcp)")).unwrap();
    assert_eq!(sub_ok["valid"], true);

    // Checked resolve_effective_rules reports malformed JSON instead of silently dropping rules
    let bad_custom: Value =
        serde_json::from_str(&bridge_resolve_effective_rules_checked(r#"["MATCH,DIRECT"]"#, "not-json"))
            .unwrap();
    assert_eq!(bad_custom["ok"], false);
    assert!(bad_custom["error"].as_str().unwrap().contains("customRules"));

    // Checked build_config reports YAML/rule errors explicitly
    let bad_cfg: Value =
        serde_json::from_str(&bridge_build_config_with_settings_result("", "", "[]")).unwrap();
    assert_eq!(bad_cfg["ok"], false);
    assert!(!bad_cfg["error"].as_str().unwrap().is_empty());

    // Full visual <-> YAML rule editor round-trip via mobile bridge + C-ABI
    let profile_yaml = "proxies: []\nproxy-groups:\n  - name: PROXY\n    type: select\n    proxies: [DIRECT]\nrules:\n  - DOMAIN-SUFFIX, google.com, PROXY\n  - MATCH, PROXY\n";
    let base_json = bridge_parse_base_rules_from_yaml(profile_yaml);
    let custom_json = r#"[{"type":"DOMAIN","payload":"example.org","proxy":"DIRECT","position":"top","offset":0,"enabled":true}]"#;
    let merged: Value =
        serde_json::from_str(&bridge_merge_rule_overrides(&base_json, custom_json)).unwrap();
    assert_eq!(merged["ok"], true);
    let merged_rules_json = serde_json::to_string(&merged["rules"]).unwrap();

    let yaml_out: Value =
        serde_json::from_str(&bridge_serialize_rules_to_yaml(&merged_rules_json)).unwrap();
    assert_eq!(yaml_out["ok"], true);
    let yaml_str = yaml_out["yaml"].as_str().unwrap();
    assert!(yaml_str.contains("DOMAIN,example.org,DIRECT"));

    let reparsed: Value =
        serde_json::from_str(&bridge_parse_yaml_to_visual_rules(yaml_str, &base_json)).unwrap();
    assert_eq!(reparsed["ok"], true);
    let reparsed_json = serde_json::to_string(&reparsed["rules"]).unwrap();

    let back_custom: Value = serde_json::from_str(&bridge_to_custom_rules(&reparsed_json)).unwrap();
    assert_eq!(back_custom["ok"], true);
    assert_eq!(back_custom["rules"].as_array().unwrap().len(), 1);

    let groups: Vec<String> =
        serde_json::from_str(&bridge_collect_proxy_groups_from_yaml(profile_yaml)).unwrap();
    assert!(groups.contains(&"PROXY".to_string()));
    assert!(groups.contains(&"GLOBAL".to_string()));

    // C-ABI smoke check for new exports + null safety
    let yaml_c = CString::new(profile_yaml).unwrap();
    unsafe {
        let p_base = qzyrium_parse_base_rules_from_yaml(yaml_c.as_ptr());
        assert!(!p_base.is_null());
        qzyrium_free_string(p_base);

        let p_grp = qzyrium_collect_proxy_groups_from_yaml(yaml_c.as_ptr());
        assert!(!p_grp.is_null());
        qzyrium_free_string(p_grp);

        for ptr_res in [
            qzyrium_build_config_with_settings_result(ptr::null(), ptr::null(), ptr::null()),
            qzyrium_resolve_effective_rules_checked(ptr::null(), ptr::null()),
            qzyrium_merge_rule_overrides(ptr::null(), ptr::null()),
            qzyrium_to_custom_rules(ptr::null()),
            qzyrium_serialize_rules_to_yaml(ptr::null()),
            qzyrium_parse_yaml_to_visual_rules(ptr::null(), ptr::null()),
        ] {
            assert!(!ptr_res.is_null());
            let parsed: Value = serde_json::from_str(CStr::from_ptr(ptr_res).to_str().unwrap()).unwrap();
            assert!(parsed.get("ok").is_some());
            qzyrium_free_string(ptr_res);
        }
    }
}

#[test]
fn test_c_abi_ios_parity_exports() {
    use qzyrium_mobile::{
        qzyrium_check_app_update_ex, qzyrium_classify_service_check,
        qzyrium_parse_subscription_metadata, qzyrium_resolve_globe_locations,
        qzyrium_sample_theme_template, qzyrium_service_check_presets,
        qzyrium_validate_custom_theme,
    };

    unsafe {
        let tpl = qzyrium_sample_theme_template();
        assert!(!tpl.is_null());
        let tpl_str = CStr::from_ptr(tpl).to_str().unwrap().to_string();
        qzyrium_free_string(tpl);

        let tpl_c = CString::new(tpl_str).unwrap();
        let val = qzyrium_validate_custom_theme(tpl_c.as_ptr());
        assert!(!val.is_null());
        let val_json: Value = serde_json::from_str(CStr::from_ptr(val).to_str().unwrap()).unwrap();
        assert_eq!(val_json["ok"], true);
        qzyrium_free_string(val);

        let meta = qzyrium_parse_subscription_metadata(ptr::null(), ptr::null());
        assert!(!meta.is_null());
        let meta_json: Value = serde_json::from_str(CStr::from_ptr(meta).to_str().unwrap()).unwrap();
        assert!(meta_json.is_object());
        qzyrium_free_string(meta);

        let presets = qzyrium_service_check_presets();
        assert!(!presets.is_null());
        let presets_json: Value =
            serde_json::from_str(CStr::from_ptr(presets).to_str().unwrap()).unwrap();
        assert!(!presets_json["geocheck"].as_array().unwrap().is_empty());
        assert!(!presets_json["default"].as_array().unwrap().is_empty());
        qzyrium_free_string(presets);

        let target_c = CString::new(
            r#"{"id":"cloudflare","name":"Cloudflare","url":"https://cp.cloudflare.com/generate_204","expected":"204","kind":"http"}"#,
        )
        .unwrap();
        let empty = CString::new("").unwrap();
        let cls = qzyrium_classify_service_check(
            target_c.as_ptr(),
            204,
            empty.as_ptr(),
            empty.as_ptr(),
            empty.as_ptr(),
        );
        assert!(!cls.is_null());
        let cls_json: Value = serde_json::from_str(CStr::from_ptr(cls).to_str().unwrap()).unwrap();
        assert_eq!(cls_json["status"], "available");
        qzyrium_free_string(cls);

        let country_c = CString::new("DE").unwrap();
        let globe = qzyrium_resolve_globe_locations(
            ptr::null(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            country_c.as_ptr(),
            ptr::null(),
            false,
        );
        assert!(!globe.is_null());
        let globe_json: Value =
            serde_json::from_str(CStr::from_ptr(globe).to_str().unwrap()).unwrap();
        assert_eq!(globe_json["origin"]["countryCode"], "DE");
        qzyrium_free_string(globe);

        let target_bad = CString::new("unsupported").unwrap();
        let ver_c = CString::new("0.1.0").unwrap();
        let upd = qzyrium_check_app_update_ex(
            target_bad.as_ptr(),
            ver_c.as_ptr(),
            ptr::null(),
            ptr::null(),
        );
        assert!(!upd.is_null());
        let upd_json: Value = serde_json::from_str(CStr::from_ptr(upd).to_str().unwrap()).unwrap();
        assert_eq!(upd_json["ok"], false);
        qzyrium_free_string(upd);

        let plain_c = CString::new(r#"{"format":"qzyrium-backup","version":1}"#).unwrap();
        let pass_c = CString::new("ffi-secret").unwrap();
        let enc_ptr = qzyrium_mobile::qzyrium_encrypt_backup_json(plain_c.as_ptr(), pass_c.as_ptr());
        assert!(!enc_ptr.is_null());
        let enc_json: Value =
            serde_json::from_str(CStr::from_ptr(enc_ptr).to_str().unwrap()).unwrap();
        assert_eq!(enc_json["ok"], true);
        let enc_payload_c = CString::new(enc_json["payload"].as_str().unwrap()).unwrap();
        qzyrium_free_string(enc_ptr);

        let dec_ptr =
            qzyrium_mobile::qzyrium_decrypt_backup_json(enc_payload_c.as_ptr(), pass_c.as_ptr());
        assert!(!dec_ptr.is_null());
        let dec_json: Value =
            serde_json::from_str(CStr::from_ptr(dec_ptr).to_str().unwrap()).unwrap();
        assert_eq!(dec_json["ok"], true);
        assert_eq!(
            dec_json["payload"].as_str().unwrap(),
            r#"{"format":"qzyrium-backup","version":1}"#
        );
        qzyrium_free_string(dec_ptr);
    }
}

#[test]
fn test_c_abi_unified_error_palette_and_remote_exports() {
    use qzyrium_mobile::{
        qzyrium_download_and_sanitize_background, qzyrium_fetch_direct_origin,
        qzyrium_fetch_profile_logo, qzyrium_fetch_subscription, qzyrium_localize_core_error,
        qzyrium_resolve_theme_palette, qzyrium_sanitize_settings_json,
    };

    // Confirm zero-arg async export is linked without performing network I/O in tests.
    let _direct_origin_fn: extern "C" fn() -> *mut std::os::raw::c_char =
        qzyrium_fetch_direct_origin;

    unsafe {
        let raw_err = CString::new("Payload is required").unwrap();
        let ru = CString::new("ru").unwrap();
        let en = CString::new("en").unwrap();

        let p_ru = qzyrium_localize_core_error(raw_err.as_ptr(), ru.as_ptr());
        assert!(!p_ru.is_null());
        assert_eq!(
            CStr::from_ptr(p_ru).to_str().unwrap(),
            "Укажите значение правила."
        );
        qzyrium_free_string(p_ru);

        let p_en = qzyrium_localize_core_error(raw_err.as_ptr(), en.as_ptr());
        assert!(!p_en.is_null());
        assert_eq!(
            CStr::from_ptr(p_en).to_str().unwrap(),
            "Payload is required"
        );
        qzyrium_free_string(p_en);

        let pref_dark = CString::new("dark").unwrap();
        let p_pal = qzyrium_resolve_theme_palette(pref_dark.as_ptr(), true, ptr::null());
        assert!(!p_pal.is_null());
        let pal_json: Value =
            serde_json::from_str(CStr::from_ptr(p_pal).to_str().unwrap()).unwrap();
        assert_eq!(pal_json["ok"], true);
        assert_eq!(pal_json["palette"]["mode"], "dark");
        let pal_routes = pal_json["palette"]["globeRoutes"].as_array().unwrap();
        assert!(pal_routes.len() >= 6 && pal_routes.len() < 12);
        let raw_green = qzyrium_core::themes::palette::globe_route_color(0, true).to_argb_u32();
        assert!(!pal_routes.iter().any(|v| v.as_u64() == Some(raw_green as u64)));
        qzyrium_free_string(p_pal);

        let raw_settings = CString::new(r#"{"kernel":{"mixedPort":7897}}"#).unwrap();
        let p_set = qzyrium_sanitize_settings_json(raw_settings.as_ptr());
        assert!(!p_set.is_null());
        let set_json: Value =
            serde_json::from_str(CStr::from_ptr(p_set).to_str().unwrap()).unwrap();
        assert_eq!(set_json["ok"], true);
        assert_eq!(set_json["settings"]["kernel"]["mixedPort"], 7897);
        qzyrium_free_string(p_set);

        for ptr_res in [
            qzyrium_fetch_subscription(ptr::null(), ptr::null(), ptr::null(), ptr::null()),
            qzyrium_fetch_profile_logo(ptr::null(), ptr::null()),
            qzyrium_download_and_sanitize_background(ptr::null(), ptr::null(), ptr::null()),
            qzyrium_sanitize_settings_json(ptr::null()),
        ] {
            assert!(!ptr_res.is_null());
            let parsed: Value =
                serde_json::from_str(CStr::from_ptr(ptr_res).to_str().unwrap()).unwrap();
            assert_eq!(parsed["ok"], false);
            qzyrium_free_string(ptr_res);
        }
    }
}
