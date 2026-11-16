use qzyrium_clash_lib::profile::subscription_converter::{convert_subscription, parse_proxy_uri};
use serde_json::Value;

#[test]
fn uri_conversion_matches_the_electron_reference() {
    let fixtures: Value = serde_json::from_str(include_str!("fixtures/subscription-converter.json")).unwrap();
    for fixture in fixtures["proxies"].as_array().unwrap() {
        let uri = fixture["uri"].as_str().unwrap();
        assert_eq!(parse_proxy_uri(uri).unwrap_or(Value::Null), fixture["expected"], "URI: {}", uri);
    }
    for fixture in fixtures["configs"].as_array().unwrap() {
        let config = convert_subscription(fixture["source"].as_str().unwrap()).unwrap();
        let config: Value = serde_yaml::from_str(&config).unwrap();
        assert_eq!(config, fixture["expected"], "converted configuration differs from Electron");
    }
}

#[test]
fn malformed_documents_and_ports_are_rejected() {
    for invalid in ["", "<html>Unauthorized</html>", "this is not a subscription", "proxies: [", "- a\n- b"] {
        assert!(convert_subscription(invalid).is_err());
    }
    assert!(parse_proxy_uri("ss://aes-256-gcm:password@example.com").is_none());
    assert!(parse_proxy_uri("vless://uuid@example.com:65536").is_none());
    let https = parse_proxy_uri("https://user:secret@example.com#HTTPS").unwrap();
    assert_eq!(https["port"],443);
    assert_eq!(https["tls"],true);
}
