use qzyrium_core::backup::{export_backup_json, export_diagnostics_zip, import_backup_json, redact_diagnostic_text};
use qzyrium_core::converter::{
    compute_hwid_header, compute_subscription_health, convert_subscription,
    is_probable_subscription_url, parse_clash_deep_link, parse_metadata, parse_proxy_uri,
};
use qzyrium_core::geo::{guess_country_from_name, lookup_country_center};
use qzyrium_core::rule_editor::{
    RULE_DEFINITIONS, merge_rule_overrides, parse_base_rules_from_yaml, parse_yaml_to_visual_rules,
    resolve_effective_rules, serialize_rules_to_yaml, to_custom_rules, validate_rule_payload,
};
use qzyrium_core::service_check::{
    default_service_check_targets, matches_service_http_status, validate_service_check_targets,
};
use qzyrium_core::{
    ActiveConfigBuilder, AddProfileDto, CustomLocalizationPack, CustomLocalizationStore,
    CustomRuleItem, CustomThemePack, LogMessage, LogSource, ProfileManager, QuotaHealth,
    SettingService, ThemeStore,
};
use reqwest::header::{HeaderMap, HeaderValue};
use serde_json::json;
use std::collections::HashMap;
use tempfile::tempdir;

#[test]
fn test_rule_editor_33_types_validation_and_overrides() {
    assert_eq!(RULE_DEFINITIONS.len(), 33);

    // Validation
    assert!(validate_rule_payload("DOMAIN-SUFFIX", "example.com").is_ok());
    assert!(validate_rule_payload("DOMAIN-SUFFIX", "https://bad url").is_err());
    assert!(validate_rule_payload("IP-CIDR", "192.168.1.0/24").is_ok());
    assert!(validate_rule_payload("IP-CIDR", "not-a-cidr").is_err());
    assert!(validate_rule_payload("IP-CIDR6", "2620:0:2d0:200::7/32").is_ok());
    assert!(validate_rule_payload("DST-PORT", "80/443/8000-8080").is_ok());
    assert!(validate_rule_payload("DST-PORT", "99999").is_err());
    assert!(validate_rule_payload("NETWORK", "udp").is_ok());
    assert!(validate_rule_payload("NETWORK", "icmp").is_err());
    assert!(validate_rule_payload("AND", "((DOMAIN,a.com),(NETWORK,UDP))").is_ok());
    assert!(validate_rule_payload("AND", "((DOMAIN,a.com))").is_err());
    assert!(validate_rule_payload("MATCH", "").is_ok());

    // Non-destructive overrides + YAML round-trip
    let base_yaml = "rules:\n  - DOMAIN-SUFFIX,google.com,PROXY\n  - MATCH,DIRECT\n";
    let base = parse_base_rules_from_yaml(base_yaml);
    assert_eq!(base.len(), 2);

    let custom = vec![CustomRuleItem {
        id: "r1".into(),
        rule_type: "PROCESS-NAME".into(),
        payload: "chrome.exe".into(),
        proxy: "DIRECT".into(),
        additional_params: vec![],
        position: Some("top".into()),
        offset: Some(0),
        source_rule: None,
        source_occurrence: None,
        replacement_rule: None,
        is_deleted: false,
        enabled: true,
        validation_error: None,
    }];

    let merged = merge_rule_overrides(&base, &custom);
    assert_eq!(merged.len(), 3);
    assert_eq!(merged[0].rule_type, "PROCESS-NAME");

    let yaml = serialize_rules_to_yaml(&merged);
    let reparsed = parse_yaml_to_visual_rules(&yaml, &base).expect("reparse yaml");
    let overrides_back = to_custom_rules(&reparsed);
    assert!(overrides_back.iter().any(|r| r.payload == "chrome.exe"));

    let effective = resolve_effective_rules(
        &["DOMAIN-SUFFIX,google.com,PROXY".into(), "MATCH,DIRECT".into()],
        &custom,
    );
    assert_eq!(effective[0], "PROCESS-NAME,chrome.exe,DIRECT");
    assert_eq!(effective.last().unwrap(), "MATCH,DIRECT");
}

#[test]
fn test_active_config_builder_full_synthesis() {
    let settings = json!({
        "kernel": {
            "mixedPort": 7899,
            "controllerPort": 9099,
            "controllerSecret": "my_sec",
            "mode": "rule",
            "logLevel": "debug",
            "allowLan": true,
            "ipv6": true,
            "inheritMixedPort": false,
            "inheritLogLevel": false,
            "coreDownloadMirror": "https://mirror.example",
            "mirrorRuleProviders": true,
            "tun": {
                "enable": true,
                "stack": "gvisor",
                "autoRoute": true,
                "strictRoute": true,
                "dnsHijack": ["any:53"],
                "resilientDns": true,
                "fallbackDns": ["77.88.8.8"],
                "mtu": 9000
            },
            "sniffer": {
                "enable": true,
                "parse-pure-ip": true
            }
        }
    });
    let profile_yaml = r#"
proxies: []
rule-providers:
  ads:
    type: http
    url: https://raw.githubusercontent.com/example/ads.yaml
rules:
  - MATCH,DIRECT
"#;
    let custom_rules = vec![CustomRuleItem {
        id: "c1".into(),
        rule_type: "DOMAIN".into(),
        payload: "example.org".into(),
        proxy: "REJECT".into(),
        position: Some("top".into()),
        offset: Some(0),
        enabled: true,
        ..Default::default()
    }];

    let builder = ActiveConfigBuilder::from_settings(settings);
    let eff = builder.resolve_effective_core(profile_yaml);
    assert_eq!(eff.mixed_port, 7899);
    assert_eq!(eff.mixed_port_source, "override");

    let rendered = builder
        .render_with_rules(profile_yaml, &custom_rules)
        .expect("render config");
    assert!(rendered.contains("mixed-port: 7899"));
    assert!(rendered.contains("127.0.0.1:9099"));
    assert!(rendered.contains("tcp://any:53"));
    assert!(rendered.contains("77.88.8.8"));
    assert!(rendered.contains("https://mirror.example/https://raw.githubusercontent.com/example/ads.yaml"));
    assert!(rendered.contains("DOMAIN,example.org,REJECT"));
}

#[test]
fn test_subscription_protocols_metadata_and_heuristics() {
    // Hysteria2, TUIC, WireGuard, VLESS Reality+WS
    assert!(parse_proxy_uri("hysteria2://pw@example.com:443?sni=example.com&obfs=salamander&obfs-password=abc#Hy2Node").is_some());
    assert!(parse_proxy_uri("tuic://11111111-1111-1111-1111-111111111111:secret@example.com:443?congestion_control=bbr#TuicNode").is_some());
    assert!(parse_proxy_uri("wireguard://privkey@1.2.3.4:51820?publickey=pub&address=10.0.0.2/32&mtu=1420#WGNode").is_some());
    let vless = parse_proxy_uri("vless://11111111-1111-1111-1111-111111111111@example.com:443?security=reality&pbk=pubkey&sid=1234&flow=xtls-rprx-vision&type=ws&path=/ws&host=cdn.example.com#DE-Node").unwrap();
    assert_eq!(vless["flow"], "xtls-rprx-vision");
    assert_eq!(vless["network"], "ws");

    // Conversion deduplication
    let conv = convert_subscription(
        "trojan://pass@1.1.1.1:443#NodeA\ntrojan://pass@2.2.2.2:443#NodeA\n",
    )
    .expect("convert");
    assert!(conv.contains("NodeA (2)"));

    // Deep link & clipboard heuristics
    let dl = parse_clash_deep_link("clash://install-config?url=https%3A%2F%2Fsub.example.com%2Fapi&name=MySub");
    assert_eq!(dl, Some(("https://sub.example.com/api".into(), Some("MySub".into()))));
    assert!(is_probable_subscription_url("https://sub.example.com/sub/abc123"));
    assert!(!is_probable_subscription_url("http://localhost:8080/sub"));
    assert!(!is_probable_subscription_url("https://google.com/search?q=rust"));

    // Metadata headers
    let mut headers = HeaderMap::new();
    headers.insert("subscription-userinfo", HeaderValue::from_static("upload=100; download=900; total=1000; expire=1999999999"));
    headers.insert("profile-update-interval", HeaderValue::from_static("12"));
    headers.insert("announce", HeaderValue::from_static("Maintenance%20tonight"));
    headers.insert("x-hwid-max-devices-reached", HeaderValue::from_static("true"));
    let meta = parse_metadata(&headers);
    assert_eq!(meta.server_interval, Some(720));
    assert_eq!(meta.announce.as_deref(), Some("Maintenance tonight"));
    assert_eq!(meta.device_status.as_deref(), Some("limit"));

    let health = compute_subscription_health(meta.user_info.as_ref().unwrap(), 0);
    assert_eq!(health.quota_state, Some(QuotaHealth::Exhausted));

    let h1 = compute_hwid_header("https://sub.example.com/a", "salt1");
    let h2 = compute_hwid_header("https://sub.example.com/b", "salt1");
    assert_eq!(h1, h2);
    assert_eq!(h1.len(), 64);
}

#[test]
fn test_geo_and_service_check() {
    assert_eq!(guess_country_from_name("🇩🇪 Frankfurt 01").as_deref(), Some("DE"));
    assert_eq!(guess_country_from_name("Amsterdam NL").as_deref(), Some("NL"));
    assert!(lookup_country_center("DE").is_some());
    assert!(lookup_country_center("US").is_some());

    let defaults = default_service_check_targets();
    assert!(validate_service_check_targets(&defaults).is_ok());
    assert!(matches_service_http_status("200-399", 302));
    assert!(matches_service_http_status("200/204", 204));
    assert!(!matches_service_http_status("204", 403));
}

#[tokio::test]
async fn test_backup_diagnostics_themes_and_localizations() {
    let dir = tempdir().expect("tempdir");
    let settings = SettingService::new(dir.path());
    let profiles = ProfileManager::new(dir.path());

    settings
        .update_value(json!({ "general": { "language": "en" } }))
        .await
        .expect("update settings");

    profiles
        .add_profile(AddProfileDto {
            name: Some("BackupTest".into()),
            profile_type: "local".into(),
            content: Some("proxies: []\nrules:\n  - MATCH,DIRECT\n".into()),
            ..Default::default()
        })
        .await
        .expect("add profile");

    // Theme store round-trip
    let theme_store = ThemeStore::new(dir.path());
    let mut tokens = HashMap::new();
    tokens.insert("--primary".into(), "#38bdf8".into());
    theme_store
        .save(&CustomThemePack {
            id: "test-theme".into(),
            name: "Test Theme".into(),
            base: "dark".into(),
            tokens,
        })
        .expect("save theme");
    assert_eq!(theme_store.load_all().len(), 1);

    // Custom localization store round-trip
    let loc_store = CustomLocalizationStore::new(dir.path());
    loc_store
        .save(&CustomLocalizationPack {
            id: "custom-en".into(),
            name: "Custom EN".into(),
            base_language: "en".into(),
            overrides: HashMap::new(),
        })
        .expect("save loc");
    assert_eq!(loc_store.load_all().len(), 1);

    // Backup export + import into fresh directory
    let backup_json = export_backup_json(&settings, &profiles, dir.path())
        .await
        .expect("export backup");

    let dir2 = tempdir().expect("tempdir2");
    let settings2 = SettingService::new(dir2.path());
    let profiles2 = ProfileManager::new(dir2.path());
    import_backup_json(&backup_json, &settings2, &profiles2, dir2.path())
        .await
        .expect("import backup");

    assert_eq!(settings2.get_value().await["general"]["language"], "en");
    assert_eq!(profiles2.get_profiles().await.len(), 1);
    assert_eq!(ThemeStore::new(dir2.path()).load_all().len(), 1);

    // Diagnostics zip + secret redaction
    let redacted = redact_diagnostic_text("ok line\nAuthorization: Bearer topsecret\n");
    assert!(redacted.contains("[REDACTED LINE]"));
    assert!(!redacted.contains("topsecret"));

    let diag_zip = dir.path().join("diag.zip");
    let s_val = settings.get_value().await;
    export_diagnostics_zip(
        &diag_zip,
        &s_val,
        "v1.19.0",
        false,
        &[LogMessage {
            log_type: "info".into(),
            payload: "test log".into(),
            time: "2026-12-12 00:00:00".into(),
            source: LogSource::Mihomo,
            timestamp_ms: 0,
        }],
        &[],
    )
    .expect("export diagnostics");
    assert!(diag_zip.exists());
}
