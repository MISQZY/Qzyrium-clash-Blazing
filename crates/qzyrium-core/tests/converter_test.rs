use qzyrium_core::{convert_subscription, parse_proxy_uri, ActiveConfigBuilder};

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
