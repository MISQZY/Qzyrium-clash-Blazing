use qzyrium_mobile::android::{
    bridge_build_config, bridge_build_config_with_settings,
    bridge_build_config_with_settings_result, bridge_check_app_update,
    bridge_collect_proxy_groups_from_yaml, bridge_merge_rule_overrides,
    bridge_parse_base_rules_from_yaml, bridge_parse_offline_proxies,
    bridge_parse_yaml_to_visual_rules, bridge_resolve_effective_rules_checked,
    bridge_serialize_rules_to_yaml, bridge_to_custom_rules, bridge_validate_rule, checked_ports,
};
use qzyrium_mobile::bridge::{
    bridge_check_app_update_ex, bridge_classify_service_check, bridge_convert_subscription,
    bridge_core_version, bridge_decrypt_backup_json, bridge_download_and_sanitize_background,
    bridge_encrypt_backup_json, bridge_fetch_profile_logo, bridge_fetch_subscription,
    bridge_localize_core_error, bridge_parse_clash_deep_link, bridge_parse_subscription_metadata,
    bridge_resolve_effective_rules, bridge_resolve_globe_locations, bridge_resolve_theme_palette,
    bridge_sample_theme_template, bridge_sanitize_settings_json, bridge_service_check_presets,
    bridge_validate_custom_theme,
};
use serde_json::Value;

#[test]
fn test_bridge_subscription_conversion() {
    let result = bridge_convert_subscription("ss://YWVzLTI1Ni1nY206cGFzc3dvcmQ@1.1.1.1:8388#Node1")
        .expect("valid ss URI");
    assert!(result.contains("proxies:"));
    assert!(result.contains("Node1"));
}

#[test]
fn test_bridge_build_config() {
    let yaml = "proxies:\n  - name: Test\n    type: direct\n";
    let result = bridge_build_config(yaml, 7895, 9095).expect("valid config");
    assert!(result.contains("mixed-port: 7895"));
    assert!(result.contains("tun:"));
}

#[test]
fn test_bridge_extended_helpers() {
    let yaml = "proxies:\n  - name: EU-1\n    type: ss\n    server: 1.1.1.1\n    port: 443\n    cipher: aes-256-gcm\n    password: pass\nproxy-groups:\n  - name: PROXY\n    type: select\n    proxies:\n      - EU-1\nrules:\n  - MATCH,PROXY\n";
    let rules = r#"[{"id":"r1","type":"DOMAIN-SUFFIX","payload":"apple.com","proxy":"DIRECT","position":"top","enabled":true}]"#;
    let base_rules = r#"["MATCH,PROXY"]"#;

    let cfg = bridge_build_config_with_settings(yaml, "", rules).expect("valid settings config");
    assert!(cfg.contains("DOMAIN-SUFFIX,apple.com,DIRECT"));

    let off = bridge_parse_offline_proxies(yaml, "", "{}");
    assert!(off.contains("PROXY"));

    let dl = bridge_parse_clash_deep_link(
        "clash://install-config?url=https%3A%2F%2Fexample.com%2Fsub&name=Android",
    );
    assert!(dl.contains("Android"));

    let val = bridge_validate_rule("DOMAIN-SUFFIX", "apple.com");
    assert!(val.contains("true"));

    let eff = bridge_resolve_effective_rules(base_rules, rules);
    assert!(eff.contains("DOMAIN-SUFFIX,apple.com,DIRECT"));

    assert!(!bridge_core_version().is_empty());
}

#[test]
fn test_bridge_empty_inputs_and_schemas() {
    assert!(bridge_convert_subscription("").is_err());
    assert!(bridge_build_config("", 7895, 9095).is_err());
    assert!(bridge_build_config_with_settings("", "", "").is_err());

    let off_json: Value = serde_json::from_str(&bridge_parse_offline_proxies("", "", "")).unwrap();
    assert!(off_json["groups"].is_array());
    assert!(off_json["nodes"].is_array());
    assert_eq!(off_json["groups"].as_array().unwrap().len(), 0);
    assert_eq!(off_json["nodes"].as_array().unwrap().len(), 0);

    let dl_json: Value = serde_json::from_str(&bridge_parse_clash_deep_link("")).unwrap();
    assert_eq!(dl_json["ok"], false);

    let val_json: Value = serde_json::from_str(&bridge_validate_rule("", "")).unwrap();
    assert_eq!(val_json["valid"], false);

    assert_eq!(bridge_resolve_effective_rules("", ""), "[]");
}

#[test]
fn test_invalid_ports_and_secret_generation() {
    let yaml = "proxies:\n  - name: Test\n    type: direct\n";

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
    assert_ne!(
        cfg1, cfg2,
        "random controller secrets should differ per call"
    );

    // bridge_build_config_with_settings rejects invalid ports (0, 65536, colliding), empty secret, non-object.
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
fn test_mobile_rule_editor_and_error_reporting_bridge() {
    // Validation catches empty/unknown rule types and supports SUB-RULE
    let empty_rt: Value = serde_json::from_str(&bridge_validate_rule("", "foo")).unwrap();
    assert_eq!(empty_rt["valid"], false);
    let sub_ok: Value =
        serde_json::from_str(&bridge_validate_rule("SUB-RULE", "(NETWORK,tcp)")).unwrap();
    assert_eq!(sub_ok["valid"], true);

    // Checked resolve_effective_rules reports malformed JSON instead of silently dropping rules
    let bad_custom: Value = serde_json::from_str(&bridge_resolve_effective_rules_checked(
        r#"["MATCH,DIRECT"]"#,
        "not-json",
    ))
    .unwrap();
    assert_eq!(bad_custom["ok"], false);
    assert!(bad_custom["error"]
        .as_str()
        .unwrap()
        .contains("customRules"));

    // Checked build_config reports YAML/rule errors explicitly
    let bad_cfg: Value =
        serde_json::from_str(&bridge_build_config_with_settings_result("", "", "[]")).unwrap();
    assert_eq!(bad_cfg["ok"], false);
    assert!(!bad_cfg["error"].as_str().unwrap().is_empty());

    // Full visual <-> YAML rule editor round-trip via mobile bridge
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

    for raw in [
        bridge_build_config_with_settings_result("", "", ""),
        bridge_resolve_effective_rules_checked("", ""),
        bridge_merge_rule_overrides("", ""),
        bridge_to_custom_rules(""),
        bridge_serialize_rules_to_yaml(""),
        bridge_parse_yaml_to_visual_rules("", ""),
    ] {
        let parsed: Value = serde_json::from_str(&raw).unwrap();
        assert!(parsed.get("ok").is_some());
    }
}

#[test]
fn test_bridge_themes_service_check_globe_and_backups() {
    let tpl_str = bridge_sample_theme_template();
    let val_json: Value = serde_json::from_str(
        &bridge_validate_custom_theme(&tpl_str)
            .map(|s| format!(r#"{{"ok":true,"theme":{s}}}"#))
            .unwrap_or_else(|e| format!(r#"{{"ok":false,"error":{e:?}}}"#)),
    )
    .unwrap();
    assert_eq!(val_json["ok"], true);

    let meta_json: Value =
        serde_json::from_str(&bridge_parse_subscription_metadata("", "")).unwrap();
    assert!(meta_json.is_object());

    let presets_json: Value = serde_json::from_str(&bridge_service_check_presets()).unwrap();
    assert!(!presets_json["geocheck"].as_array().unwrap().is_empty());
    assert!(!presets_json["default"].as_array().unwrap().is_empty());

    let target = r#"{"id":"cloudflare","name":"Cloudflare","url":"https://cp.cloudflare.com/generate_204","expected":"204","kind":"http"}"#;
    let cls_json: Value =
        serde_json::from_str(&bridge_classify_service_check(target, 204, "", "", "")).unwrap();
    assert_eq!(cls_json["status"], "available");

    let globe_json: Value = serde_json::from_str(&bridge_resolve_globe_locations(
        "", "", "", "", "", "", "DE", "", false,
    ))
    .unwrap();
    assert_eq!(globe_json["origin"]["countryCode"], "DE");

    let upd_json: Value =
        serde_json::from_str(&bridge_check_app_update_ex("unsupported", "0.1.0", "", "")).unwrap();
    assert_eq!(upd_json["ok"], false);

    let plain = r#"{"format":"qzyrium-backup","version":1}"#;
    let enc_json: Value =
        serde_json::from_str(&bridge_encrypt_backup_json(plain, "bridge-secret")).unwrap();
    assert_eq!(enc_json["ok"], true);
    let enc_payload = enc_json["payload"].as_str().unwrap();

    let dec_json: Value =
        serde_json::from_str(&bridge_decrypt_backup_json(enc_payload, "bridge-secret")).unwrap();
    assert_eq!(dec_json["ok"], true);
    assert_eq!(dec_json["payload"].as_str().unwrap(), plain);
}

#[test]
fn test_bridge_unified_error_palette_and_remote_validation() {
    assert_eq!(
        bridge_localize_core_error("Payload is required", "ru"),
        "Укажите значение правила."
    );
    assert_eq!(
        bridge_localize_core_error("Payload is required", "en"),
        "Payload is required"
    );

    let pal_json: Value =
        serde_json::from_str(&bridge_resolve_theme_palette("dark", true, "")).unwrap();
    assert_eq!(pal_json["ok"], true);
    assert_eq!(pal_json["palette"]["mode"], "dark");
    let pal_routes = pal_json["palette"]["globeRoutes"].as_array().unwrap();
    assert!(pal_routes.len() >= 6 && pal_routes.len() < 12);
    let raw_green = qzyrium_core::themes::palette::globe_route_color(0, true).to_argb_u32();
    assert!(!pal_routes
        .iter()
        .any(|v| v.as_u64() == Some(raw_green as u64)));

    let set_json: Value = serde_json::from_str(&bridge_sanitize_settings_json(
        r#"{"kernel":{"mixedPort":7897}}"#,
    ))
    .unwrap();
    assert_eq!(set_json["ok"], true);
    assert_eq!(set_json["settings"]["kernel"]["mixedPort"], 7897);

    for raw in [
        bridge_fetch_subscription("", "", "", ""),
        bridge_fetch_profile_logo("", ""),
        bridge_download_and_sanitize_background("", "", ""),
        bridge_sanitize_settings_json(""),
    ] {
        let parsed: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(parsed["ok"], false);
    }
}
