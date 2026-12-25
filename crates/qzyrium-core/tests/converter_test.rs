use qzyrium_core::{
    convert_subscription, convert_subscription_with_options, parse_proxy_uri, ActiveConfigBuilder,
    SubscriptionConvertOptions,
};

#[test]
fn test_parse_vless_uri() {
    let uri = "vless://b0e00810-7212-4f36-a3ec-fec0b021d7b3@example.com:443?encryption=none&security=reality&sni=example.com&fp=chrome&pbk=test_pubkey&sid=test_sid&type=tcp&headerType=none#TestVLESS";
    let node = parse_proxy_uri(uri).expect("Should parse VLESS URI");
    assert_eq!(node["type"], "vless");
    assert_eq!(node["server"], "example.com");
    assert_eq!(node["port"], 443);
    assert_eq!(node["name"], "TestVLESS");
    assert_eq!(node["tls"], true);
}

#[test]
fn test_parse_ss_uri() {
    let uri = "ss://YWVzLTI1Ni1nY206cGFzc3dvcmQ@192.168.1.1:8388#TestSS";
    let node = parse_proxy_uri(uri).expect("Should parse SS URI");
    assert_eq!(node["type"], "ss");
    assert_eq!(node["server"], "192.168.1.1");
    assert_eq!(node["port"], 8388);
    assert_eq!(node["name"], "TestSS");
}

#[test]
fn test_subscription_conversion() {
    let list = "vless://b0e00810-7212-4f36-a3ec-fec0b021d7b3@node1.com:443?type=tcp#Node1\nvless://b0e00810-7212-4f36-a3ec-fec0b021d7b3@node2.com:443?type=tcp#Node2";
    let yaml = convert_subscription(list).expect("Should convert proxy list to Clash YAML");
    assert!(yaml.contains("proxies:"));
    assert!(yaml.contains("proxy-groups:"));
    assert!(yaml.contains("Node1"));
    assert!(yaml.contains("Node2"));
}

#[test]
fn test_active_config_builder() {
    let builder = ActiveConfigBuilder::new(7895, 9095, Some("secret123".into()), true);
    let sample_yaml = "proxies:\n  - name: Dummy\n    type: direct\n";
    let rendered = builder.render(sample_yaml).expect("Should render config");
    assert!(rendered.contains("mixed-port: 7895"));
    assert!(rendered.contains("external-controller: 127.0.0.1:9095"));
    assert!(rendered.contains("secret: secret123"));
    assert!(rendered.contains("tun:"));
}

#[test]
fn test_subscription_conversion_manual_and_auto_options() {
    let list = "vless://b0e00810-7212-4f36-a3ec-fec0b021d7b3@node1.com:443?type=tcp#N1\n\
                vless://b0e00810-7212-4f36-a3ec-fec0b021d7b3@node2.com:443?type=tcp#N2\n\
                vless://b0e00810-7212-4f36-a3ec-fec0b021d7b3@node3.com:443?type=tcp#N3";

    let manual_yaml = convert_subscription_with_options(
        list,
        &SubscriptionConvertOptions {
            include_auto_group: false,
            ..Default::default()
        },
    )
    .expect("manual conversion");
    let manual_doc: serde_json::Value = serde_yaml::from_str(&manual_yaml).unwrap();
    let manual_groups = manual_doc["proxy-groups"].as_array().unwrap();
    assert_eq!(manual_groups.len(), 1);
    assert_eq!(manual_groups[0]["name"], "PROXY");
    assert_eq!(manual_groups[0]["type"], "select");
    assert_eq!(
        manual_groups[0]["proxies"],
        serde_json::json!(["N1", "N2", "N3"])
    );

    let auto_yaml = convert_subscription_with_options(
        list,
        &SubscriptionConvertOptions {
            include_auto_group: true,
            auto_interval_secs: 1800,
            auto_max_candidates: Some(2),
        },
    )
    .expect("auto conversion");
    let auto_doc: serde_json::Value = serde_yaml::from_str(&auto_yaml).unwrap();
    let auto_groups = auto_doc["proxy-groups"].as_array().unwrap();
    assert_eq!(auto_groups.len(), 2);
    assert_eq!(
        auto_groups[0]["proxies"],
        serde_json::json!(["AUTO", "N1", "N2", "N3"])
    );
    assert_eq!(auto_groups[1]["type"], "url-test");
    assert_eq!(auto_groups[1]["interval"], 1800);
    assert_eq!(auto_groups[1]["lazy"], true);
    assert_eq!(auto_groups[1]["proxies"], serde_json::json!(["N1", "N2"]));

    // Existing Clash YAML must be returned verbatim regardless of options.
    let raw_clash = "proxies:\n  - name: KeepMe\n    type: direct\nrules:\n  - MATCH,KeepMe\n";
    let passthrough = convert_subscription_with_options(
        raw_clash,
        &SubscriptionConvertOptions {
            include_auto_group: false,
            auto_interval_secs: 3600,
            auto_max_candidates: Some(1),
        },
    )
    .unwrap();
    assert_eq!(passthrough, raw_clash);
}
