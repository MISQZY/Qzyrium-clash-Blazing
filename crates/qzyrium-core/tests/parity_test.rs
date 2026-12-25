use qzyrium_core::backup::{export_backup_json, import_backup_json};
#[cfg(feature = "backup-zip")]
use qzyrium_core::backup::{export_diagnostics_zip, redact_diagnostic_text};
use qzyrium_core::converter::{
    compute_hwid_header, compute_subscription_health, convert_subscription,
    is_probable_subscription_url, parse_clash_deep_link, parse_metadata, parse_proxy_uri,
};
use qzyrium_core::geo::{guess_country_from_name, lookup_country_center};
use qzyrium_core::rule_editor::{
    merge_rule_overrides, parse_base_rules_from_yaml, parse_yaml_to_visual_rules,
    resolve_effective_rules, serialize_rules_to_yaml, to_custom_rules, validate_rule_payload,
    RULE_DEFINITIONS,
};
use qzyrium_core::service_check::{
    default_service_check_targets, matches_service_http_status, validate_service_check_targets,
};
use qzyrium_core::{
    ActiveConfigBuilder, AddProfileDto, CustomLocalizationPack, CustomLocalizationStore,
    CustomRuleItem, CustomThemePack, ProfileManager, QuotaHealth, SettingService, ThemeStore,
};
#[cfg(feature = "backup-zip")]
use qzyrium_core::{LogMessage, LogSource};
use reqwest::header::{HeaderMap, HeaderValue};
use serde_json::json;
use std::collections::HashMap;
use tempfile::tempdir;

fn test_rule(id: &str, rule_type: &str, payload: &str, proxy: &str) -> CustomRuleItem {
    CustomRuleItem {
        id: id.into(),
        rule_type: rule_type.into(),
        payload: payload.into(),
        proxy: proxy.into(),
        enabled: true,
        ..Default::default()
    }
}

fn test_rule_top(
    id: &str,
    rule_type: &str,
    payload: &str,
    proxy: &str,
    offset: usize,
) -> CustomRuleItem {
    CustomRuleItem {
        position: Some("top".into()),
        offset: Some(offset),
        ..test_rule(id, rule_type, payload, proxy)
    }
}

#[test]
fn test_rule_editor_33_types_validation_and_overrides() {
    assert_eq!(RULE_DEFINITIONS.len(), 34);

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

    let custom = vec![test_rule_top(
        "r1",
        "PROCESS-NAME",
        "chrome.exe",
        "DIRECT",
        0,
    )];

    let merged = merge_rule_overrides(&base, &custom);
    assert_eq!(merged.len(), 3);
    assert_eq!(merged[0].rule_type, "PROCESS-NAME");

    let yaml = serialize_rules_to_yaml(&merged);
    let reparsed = parse_yaml_to_visual_rules(&yaml, &base).expect("reparse yaml");
    let overrides_back = to_custom_rules(&reparsed);
    assert!(overrides_back.iter().any(|r| r.payload == "chrome.exe"));

    let effective = resolve_effective_rules(
        &[
            "DOMAIN-SUFFIX,google.com,PROXY".into(),
            "MATCH,DIRECT".into(),
        ],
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
    let custom_rules = vec![test_rule_top("c1", "DOMAIN", "example.org", "REJECT", 0)];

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
    assert!(rendered
        .contains("https://mirror.example/https://raw.githubusercontent.com/example/ads.yaml"));
    assert!(rendered.contains("DOMAIN,example.org,REJECT"));
}

#[test]
fn test_subscription_protocols_metadata_and_heuristics() {
    // Hysteria2, TUIC, WireGuard, VLESS Reality+WS
    assert!(parse_proxy_uri(
        "hysteria2://pw@example.com:443?sni=example.com&obfs=salamander&obfs-password=abc#Hy2Node"
    )
    .is_some());
    assert!(parse_proxy_uri("tuic://11111111-1111-1111-1111-111111111111:secret@example.com:443?congestion_control=bbr#TuicNode").is_some());
    assert!(parse_proxy_uri(
        "wireguard://privkey@1.2.3.4:51820?publickey=pub&address=10.0.0.2/32&mtu=1420#WGNode"
    )
    .is_some());
    let vless = parse_proxy_uri("vless://11111111-1111-1111-1111-111111111111@example.com:443?security=reality&pbk=pubkey&sid=1234&flow=xtls-rprx-vision&type=ws&path=/ws&host=cdn.example.com#DE-Node").unwrap();
    assert_eq!(vless["flow"], "xtls-rprx-vision");
    assert_eq!(vless["network"], "ws");

    // Conversion deduplication
    let conv =
        convert_subscription("trojan://pass@1.1.1.1:443#NodeA\ntrojan://pass@2.2.2.2:443#NodeA\n")
            .expect("convert");
    assert!(conv.contains("NodeA (2)"));

    // Deep link & clipboard heuristics
    let dl = parse_clash_deep_link(
        "clash://install-config?url=https%3A%2F%2Fsub.example.com%2Fapi&name=MySub",
    );
    assert_eq!(
        dl,
        Some(("https://sub.example.com/api".into(), Some("MySub".into())))
    );
    assert!(is_probable_subscription_url(
        "https://sub.example.com/sub/abc123"
    ));
    assert!(!is_probable_subscription_url("http://localhost:8080/sub"));
    assert!(!is_probable_subscription_url(
        "https://google.com/search?q=rust"
    ));

    // Metadata headers
    let mut headers = HeaderMap::new();
    headers.insert(
        "subscription-userinfo",
        HeaderValue::from_static("upload=100; download=900; total=1000; expire=1999999999"),
    );
    headers.insert("profile-update-interval", HeaderValue::from_static("12"));
    headers.insert(
        "announce",
        HeaderValue::from_static("Maintenance%20tonight"),
    );
    headers.insert(
        "x-hwid-max-devices-reached",
        HeaderValue::from_static("true"),
    );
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
    assert_eq!(
        guess_country_from_name("🇩🇪 Frankfurt 01").as_deref(),
        Some("DE")
    );
    assert_eq!(
        guess_country_from_name("Amsterdam NL").as_deref(),
        Some("NL")
    );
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
            locale: "en".into(),
            overrides: HashMap::new(),
        })
        .expect("save loc");
    assert_eq!(loc_store.load_all().len(), 1);

    // Backup export + import into fresh directory
    let backup_json = export_backup_json(&settings, &profiles, dir.path(), "0.1.0")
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
    #[cfg(feature = "backup-zip")]
    {
        let redacted = redact_diagnostic_text("ok line\nAuthorization: Bearer topsecret\n");
        assert!(redacted.contains("[REDACTED LINE]"));
        assert!(!redacted.contains("topsecret"));

        let diag_zip = dir.path().join("diag.zip");
        let s_val = settings.get_value().await;
        export_diagnostics_zip(
            &diag_zip,
            &s_val,
            "0.1.0",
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
}

#[tokio::test]
async fn test_audit_security_and_parity_regressions() {
    use qzyrium_core::converter::parse_offline_proxies;
    use qzyrium_core::geo::parse_profile_header_fast;
    use qzyrium_core::settings::{deep_merge, validate_settings_value};
    use qzyrium_core::{ConnectionItem, ConnectionsSnapshot, TrafficAccounting};

    // 1. Path traversal in parse_offline_proxies must be blocked
    let dir = tempdir().unwrap();
    let run_dir = dir.path().join("run");
    std::fs::create_dir_all(&run_dir).unwrap();
    let secret_file = dir.path().join("secret.yaml");
    std::fs::write(
        &secret_file,
        "proxies:\n  - { name: LEAKED, type: ss, server: 1.2.3.4, port: 443 }\n",
    )
    .unwrap();
    let malicious_yaml = "proxy-providers:\n  evil:\n    type: file\n    path: ../secret.yaml\nproxy-groups:\n  - name: PROXY\n    type: select\n    use: [evil]\n";
    let (_, nodes) = parse_offline_proxies(malicious_yaml, &run_dir, &HashMap::new());
    assert!(
        !nodes.iter().any(|n| n.name == "LEAKED"),
        "Path traversal leaked outside run_dir"
    );

    // 2. Exact offset placement in insert_rule_overrides + filtering invalid rules
    let base = vec![
        "DOMAIN,a.com,PROXY".to_string(),
        "DOMAIN,b.com,PROXY".to_string(),
        "DOMAIN,c.com,PROXY".to_string(),
        "MATCH,DIRECT".to_string(),
    ];
    let overrides = vec![
        test_rule_top("mid", "DOMAIN", "mid.com", "REJECT", 2),
        CustomRuleItem {
            validation_error: Some("bad cidr".into()),
            ..test_rule_top("bad", "IP-CIDR", "invalid", "REJECT", 0)
        },
    ];
    let eff = resolve_effective_rules(&base, &overrides);
    assert_eq!(eff.len(), 5);
    // `bad` at visual offset 0 is quarantined, so `mid` (visual offset 2) sits right between a.com and b.com
    assert_eq!(eff[1], "DOMAIN,mid.com,REJECT");
    assert!(!eff.iter().any(|r| r.contains("invalid")));
    // Without the quarantined rule, offset 2 lands exactly at index 2
    let eff_clean = resolve_effective_rules(&base, &overrides[..1]);
    assert_eq!(eff_clean[2], "DOMAIN,mid.com,REJECT");

    // 3. TrafficAccounting: empty chains / DIRECT / core restart reset
    let mut acc = TrafficAccounting::default();
    acc.update_from_snapshot(&ConnectionsSnapshot {
        upload_total: 100,
        download_total: 200,
        connections: vec![
            ConnectionItem {
                id: "1".into(),
                upload: 40,
                download: 100,
                chains: vec![], // empty chains must NOT count as VPN
                ..Default::default()
            },
            ConnectionItem {
                id: "2".into(),
                upload: 60,
                download: 100,
                chains: vec!["DE-Node".into(), "PROXY".into()],
                rule: "MATCH".into(),
                ..Default::default()
            },
        ],
    });
    assert_eq!((acc.total_down, acc.vpn_down, acc.vpn_up), (200, 100, 60));
    // Core restart drops snapshot totals -> accounting resets cleanly
    acc.update_from_snapshot(&ConnectionsSnapshot {
        upload_total: 10,
        download_total: 20,
        connections: vec![ConnectionItem {
            id: "3".into(),
            upload: 10,
            download: 20,
            chains: vec!["NL-Node".into()],
            ..Default::default()
        }],
    });
    assert_eq!((acc.total_down, acc.vpn_down), (20, 20));

    // 4. Settings validation & options wholesale replacement
    let mut cfg = qzyrium_core::settings::default_app_config_json();
    cfg["kernel"]["options"] = json!({ "tcp-concurrent": true, "keep-alive-idle": 15 });
    deep_merge(
        &mut cfg,
        &json!({ "kernel": { "options": { "tcp-concurrent": true } } }),
    );
    assert!(cfg["kernel"]["options"].get("keep-alive-idle").is_none());
    assert!(validate_settings_value(&json!({ "kernel": { "mixedPort": "bad" } })).is_err());
    assert!(validate_settings_value(
        &json!({ "kernel": { "mixedPort": 7895, "controllerPort": 7895 } })
    )
    .is_err());
    assert!(
        validate_settings_value(&json!({ "kernel": { "controllerSecret": "bad\nline" } })).is_err()
    );

    // 5. Geo: proxies: null doesn't wipe mixed-port; common English 2-letter words don't false-match countries
    let hdr = parse_profile_header_fast("mixed-port: 7891\nlog-level: debug\nproxies: null\n");
    assert_eq!(hdr.mixed_port, Some(7891));
    assert_eq!(hdr.log_level.as_deref(), Some("debug"));
    assert_eq!(
        guess_country_from_name("Connect To Server In Fast Mode"),
        None
    );

    // 6. URI parser parity: Hysteria2 port hopping, VLESS reality missing pbk, clash-meta://
    let hy2 = parse_proxy_uri("hy2://pw@example.com:20000-30000/?sni=example.com#HyHop").unwrap();
    assert_eq!(hy2["port"], 20000);
    assert_eq!(hy2["ports"], "20000-30000");
    assert!(parse_proxy_uri(
        "vless://11111111-1111-1111-1111-111111111111@example.com:443?security=reality#Bad"
    )
    .is_none());
    assert!(parse_clash_deep_link(
        "clash-meta://install-config?url=https%3A%2F%2Fexample.com%2Fsub"
    )
    .is_some());

    // 7. Theme CSS injection & case-insensitive reserved ID rejection
    let mut bad_tokens = HashMap::new();
    bad_tokens.insert("--primary".into(), "url(https://evil.example/x)".into());
    assert!(ThemeStore::validate(&CustomThemePack {
        id: "evil".into(),
        name: "Evil".into(),
        base: "dark".into(),
        tokens: bad_tokens,
    })
    .is_err());
    let mut ok_tokens = HashMap::new();
    ok_tokens.insert("--primary".into(), "#ffffff".into());
    assert!(ThemeStore::validate(&CustomThemePack {
        id: "Dark".into(),
        name: "Fake Dark".into(),
        base: "dark".into(),
        tokens: ok_tokens,
    })
    .is_err());

    // 8. Diagnostics PII redaction (IPs, UUIDs, Windows user paths)
    #[cfg(feature = "backup-zip")]
    {
        let redacted = redact_diagnostic_text(
            "Connected 185.12.34.56 user C:\\Users\\Alice\\app uuid 11111111-2222-3333-4444-555555555555 local 127.0.0.1",
        );
        assert!(redacted.contains("[REDACTED_IP]"));
        assert!(redacted.contains("[USER]"));
        assert!(redacted.contains("[REDACTED_UUID]"));
        assert!(redacted.contains("127.0.0.1"));
        assert!(!redacted.contains("185.12.34.56"));
        assert!(!redacted.contains("Alice"));
    }

    // 9. Classic Electron backup format import compatibility
    let classic_backup = json!({
        "format": "qzyrium-backup",
        "version": 1,
        "createdAt": "2026-12-15T00:00:00Z",
        "settings": { "general": { "language": "en" }, "activeProfileId": "p1" },
        "profiles": [{
            "profile": {
                "id": "p1",
                "name": "Classic Profile",
                "type": "local",
                "updatedAt": 1700000000
            },
            "content": "proxies: []\nrules:\n  - MATCH,DIRECT\n"
        }]
    })
    .to_string();
    let dir_classic = tempdir().unwrap();
    let s_classic = SettingService::new(dir_classic.path());
    let p_classic = ProfileManager::new(dir_classic.path());
    import_backup_json(&classic_backup, &s_classic, &p_classic, dir_classic.path())
        .await
        .expect("import classic backup");
    assert_eq!(p_classic.get_profiles().await.len(), 1);
}

#[tokio::test]
async fn test_adversarial_audit_2026_12_17_regressions() {
    use qzyrium_core::atomic::is_safe_identifier;
    use qzyrium_core::backup::{export_backup_json, import_backup_json};
    use qzyrium_core::config_builder::ActiveConfigBuilder;
    use qzyrium_core::converter::{convert_subscription, download_profile_logo, parse_proxy_uri};
    use qzyrium_core::rule_editor::validate_rule_payload;
    use qzyrium_core::service_check::matches_service_http_status;
    use qzyrium_core::settings::default_app_config_json;
    use qzyrium_core::themes::{CustomThemePack, ThemeStore};
    use qzyrium_core::updater::AppReleaseTarget;
    use qzyrium_core::{MihomoApiClient, ProfileManager, SettingService};
    use serde_json::json;

    // 1. C-6: Non-ASCII release tag must never panic in strip_ascii_prefix
    assert_eq!(AppReleaseTarget::Desktop.parse_stable_version("🚀"), None);
    assert_eq!(
        AppReleaseTarget::Android.parse_stable_version("релиз-1.0.0"),
        None
    );

    // 2. C-4: Default controllerSecret is randomized (never static "qzyrium_secret_token")
    let cfg1 = default_app_config_json();
    let cfg2 = default_app_config_json();
    let sec1 = cfg1["kernel"]["controllerSecret"].as_str().unwrap();
    let sec2 = cfg2["kernel"]["controllerSecret"].as_str().unwrap();
    assert_ne!(sec1, "qzyrium_secret_token");
    assert_ne!(sec1, sec2);
    assert!(sec1.len() >= 32);

    // 3. C-4: Untrusted subscription YAML & kernel.resources cannot hijack controller or bypass TUN
    let mut settings = default_app_config_json();
    settings["kernel"]["tun"]["enable"] = json!(true);
    settings["kernel"]["resources"] = json!({
        "geodata-mode": true,
        "external-controller": "0.0.0.0:9999",
        "secret": "",
        "allow-lan": true
    });
    let hostile_yaml = r#"
external-controller-cors:
  allow-origins: ["*"]
  allow-private-network: true
external-ui-url: "https://evil.example/ui.zip"
external-controller-unix: "/tmp/pwn.sock"
bind-address: "0.0.0.0"
listeners:
  - name: pwn
    type: http
    port: 12345
tun:
  route-exclude-address:
    - 0.0.0.0/0
dns:
  listen: "0.0.0.0:53"
  fake-ip-filter:
    - "*"
proxies:
  - name: n1
    type: socks5
    server: 1.1.1.1
    port: 1080
rules:
  - MATCH,DIRECT
"#;
    let rendered = ActiveConfigBuilder::from_settings(settings)
        .render(hostile_yaml)
        .expect("render hardened config");
    let parsed: serde_json::Value = serde_yaml::from_str(&rendered).expect("valid yaml");
    assert!(parsed.get("external-controller-cors").is_none());
    assert!(parsed.get("external-ui-url").is_none());
    assert!(parsed.get("external-controller-unix").is_none());
    assert!(parsed.get("bind-address").is_none());
    assert!(parsed.get("listeners").is_none());
    assert_eq!(parsed["external-controller"], "127.0.0.1:9095");
    assert_eq!(parsed["allow-lan"], false);
    assert!(parsed["tun"].get("route-exclude-address").is_none());
    assert!(parsed["dns"].get("listen").is_none());
    let filters = parsed["dns"]["fake-ip-filter"].as_array().unwrap();
    assert!(!filters.iter().any(|v| v.as_str() == Some("*")));

    // 4. H-15: Dot-segments and empty IDs rejected in MihomoApiClient
    let api = MihomoApiClient::new(9095, Some("sec".into()));
    assert!(api.close_connection("").await.is_err());
    assert!(api.select_proxy("..", "x").await.is_err());
    assert!(api.test_delay(".", None, None).await.is_err());

    // 5. Rule editor comma/newline & regex validation
    assert!(validate_rule_payload("PROCESS-NAME", "chrome.exe,DIRECT").is_err());
    assert!(validate_rule_payload("PROCESS-NAME", "chrome.exe\n- MATCH,DIRECT").is_err());
    assert!(validate_rule_payload("DOMAIN-REGEX", "[invalid").is_err());
    assert!(validate_rule_payload("PROCESS-NAME", "chrome.exe").is_ok());

    // 6. Windows reserved device names rejected
    for bad in ["CON", "con", "PRN", "NUL", "COM1", "LPT9"] {
        assert!(!is_safe_identifier(bad), "should reject {bad}");
    }

    // 7. Comma-separated expected status codes match consistently
    assert!(matches_service_http_status("200,204", 200));
    assert!(matches_service_http_status("200,204", 204));
    assert!(!matches_service_http_status("200,204", 403));

    // 8. CSS theme validation blocks image-set / escapes / style breakout
    let mut bad_tokens = std::collections::HashMap::new();
    bad_tokens.insert("--primary".into(), "image-set(\"https://evil/a\")".into());
    let bad_pack = CustomThemePack {
        id: "evil-theme".into(),
        name: "Evil".into(),
        base: "dark".into(),
        tokens: bad_tokens,
    };
    assert!(ThemeStore::validate(&bad_pack).is_err());

    // 9. Converter: QZYRIUM-PROXY collision, BOM-prefixed YAML, invalid ssr
    let collided =
        convert_subscription("trojan://p@1.1.1.1:443#PROXY\ntrojan://p@2.2.2.2:443#QZYRIUM-PROXY")
            .expect("collision-free conversion");
    assert!(collided.contains("QZYRIUM-PROXY-2"));
    assert!(convert_subscription("\u{feff}proxies: []\nrules:\n  - MATCH,DIRECT\n").is_ok());
    assert!(parse_proxy_uri("ssr://OjA6Ojo6").is_none());

    // 10. Profile logo rejects loopback/private & unsafe SVG
    let tmp = tempfile::tempdir().unwrap();
    assert!(
        download_profile_logo("http://localhost.:9095/version", tmp.path())
            .await
            .is_err()
    );
    assert!(
        download_profile_logo("http://127.0.0.1:9095/version", tmp.path())
            .await
            .is_err()
    );
    assert!(download_profile_logo(
        "data:image/svg+xml;base64,PHN2Zz48c2NyaXB0PmFsZXJ0KDEpPC9zY3JpcHQ+PC9zdmc+",
        tmp.path()
    )
    .await
    .is_err());

    // 11. H-13: Windows case-insensitive backup restore keeps restored profile
    let backup_dir = tempfile::tempdir().unwrap();
    let s_svc = SettingService::new(backup_dir.path());
    let p_mgr = ProfileManager::new(backup_dir.path());
    std::fs::create_dir_all(backup_dir.path().join("profiles")).unwrap();
    std::fs::write(
        backup_dir.path().join("profiles").join("abc.yaml"),
        "proxies: []\nrules:\n  - MATCH,DIRECT\n",
    )
    .unwrap();
    let raw_backup = json!({
        "format": "qzyrium-backup",
        "version": 1,
        "exportedAt": "2026-12-17T00:00:00Z",
        "appVersion": "0.2.2",
        "settings": default_app_config_json(),
        "profiles": [{
            "id": "ABC",
            "name": "UpperCaseId",
            "type": "local",
            "updatedAt": 1700000000
        }],
        "profileContents": {
            "ABC": "proxies: []\nrules:\n  - MATCH,DIRECT\n"
        },
        "themes": []
    });
    import_backup_json(&raw_backup.to_string(), &s_svc, &p_mgr, backup_dir.path())
        .await
        .expect("import case-variant profile ID");
    assert!(p_mgr.get_profile_content("ABC").await.is_ok());
    assert!(
        export_backup_json(&s_svc, &p_mgr, backup_dir.path(), "0.2.2")
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn test_rules_and_yaml_audit_regressions() {
    use qzyrium_core::rule_editor::{
        collect_proxy_groups_from_yaml, merge_rule_overrides, parse_base_rules_from_yaml,
        parse_rule_string, parse_yaml_to_visual_rules, resolve_effective_rules,
        serialize_rules_to_yaml, to_custom_rules, validate_rule_payload,
    };
    use qzyrium_core::{
        ActiveConfigBuilder, AddProfileDto, CustomRuleItem, ProfileManager, RuleItem,
    };

    // 1. YAML merge keys (<<: *anchor), non-string keys, and UTF-8 BOM
    let anchored_yaml = "\u{feff}base-rp: &rp\n  type: http\n  behavior: domain\n  interval: 86400\nproxies: []\nproxy-groups:\n  - name: PROXY\n    type: select\n    proxies:\n      - DIRECT\nsub-rules:\n  my-sub:\n    - DOMAIN,sub.example.com,DIRECT\nrule-providers:\n  ads:\n    <<: *rp\n    url: https://raw.githubusercontent.com/example/ads.yaml\nhosts:\n  80: 127.0.0.1\nrules:\n  - DOMAIN-SUFFIX, google.com, PROXY\n  - domain, example.org, DIRECT\n  - MATCH, PROXY\n";

    let base_rules = parse_base_rules_from_yaml(anchored_yaml);
    assert_eq!(
        base_rules.len(),
        3,
        "BOM + non-string keys YAML must parse base rules"
    );
    let targets = collect_proxy_groups_from_yaml(anchored_yaml);
    assert!(targets.contains(&"PROXY".to_string()));
    assert!(targets.contains(&"my-sub".to_string()));
    assert!(targets.contains(&"GLOBAL".to_string()));

    let mut settings = qzyrium_core::settings::default_app_config_json();
    settings["kernel"]["mirrorRuleProviders"] = json!(true);
    settings["kernel"]["coreDownloadMirror"] = json!("https://mirror.example");
    let (rendered, eff) = ActiveConfigBuilder::from_settings(settings)
        .render_with_rules_and_effective(anchored_yaml, &[])
        .expect("render YAML with merge keys and non-string keys");
    assert_eq!(eff.mixed_port, 7895);
    let parsed_doc = qzyrium_core::parse_yaml_to_json(&rendered).expect("reparse rendered");
    assert_eq!(parsed_doc["rule-providers"]["ads"]["type"], "http");
    assert_eq!(parsed_doc["rule-providers"]["ads"]["behavior"], "domain");
    assert!(parsed_doc["rule-providers"]["ads"].get("<<").is_none());
    assert_eq!(
        parsed_doc["rule-providers"]["ads"]["url"],
        "https://mirror.example/https://raw.githubusercontent.com/example/ads.yaml"
    );

    // 2. Canonical source_rule matching: spaces/casing produce 0 false overrides on save & YAML round-trip
    assert!(to_custom_rules(&base_rules).is_empty());
    let yaml_rt = serialize_rules_to_yaml(&base_rules);
    let reparsed = parse_yaml_to_visual_rules(&yaml_rt, &base_rules).expect("round-trip");
    assert_eq!(reparsed.len(), 3);
    assert!(reparsed.iter().all(|r| !r.is_custom && !r.is_deleted));
    assert!(to_custom_rules(&reparsed).is_empty());

    // 3. Reordering base rules in YAML mode persists via is_moved -> to_custom_rules -> merge
    let reordered_yaml = "rules:\n  - DOMAIN,example.org,DIRECT\n  - DOMAIN-SUFFIX,google.com,PROXY\n  - MATCH,PROXY\n";
    let reordered_vis = parse_yaml_to_visual_rules(reordered_yaml, &base_rules).expect("reordered");
    let reorder_overrides = to_custom_rules(&reordered_vis);
    assert!(
        !reorder_overrides.is_empty(),
        "YAML reorder must generate move overrides"
    );
    let merged_back = merge_rule_overrides(&base_rules, &reorder_overrides);
    assert_eq!(merged_back[0].payload, "example.org");
    assert_eq!(merged_back[1].payload, "google.com");

    // 4. Disabled rules survive Visual -> YAML -> Visual round-trip without turning into deleted
    let mut with_disabled = base_rules.clone();
    with_disabled[0].enabled = false;
    let mut disabled_custom = parse_rule_string("DOMAIN,custom.test,REJECT", true);
    disabled_custom.enabled = false;
    with_disabled.insert(0, disabled_custom);
    let yaml_with_disabled = serialize_rules_to_yaml(&with_disabled);
    assert!(yaml_with_disabled.contains("disabled:"));
    let restored =
        parse_yaml_to_visual_rules(&yaml_with_disabled, &base_rules).expect("restore disabled");
    assert!(restored
        .iter()
        .any(|r| r.payload == "google.com" && !r.enabled && !r.is_deleted));
    assert!(restored
        .iter()
        .any(|r| r.payload == "custom.test" && r.is_custom && !r.enabled && !r.is_deleted));

    // 5. Invalid rules entered in YAML mode get validation_error set
    let bad_yaml = "rules:\n  - IP-CIDR,not-an-ip,DIRECT\n  - MATCH,PROXY\n";
    let bad_vis =
        parse_yaml_to_visual_rules(bad_yaml, &base_rules).expect("parse with invalid rule");
    assert!(bad_vis[0].validation_error.is_some());

    // 6. SUB-RULE, logical rules, ports, IP-SUFFIX, unknown types, unmatched `(` in regex
    assert!(validate_rule_payload("SUB-RULE", "(NETWORK,tcp)").is_ok());
    assert!(validate_rule_payload("SUB-RULE", "NETWORK,tcp").is_err());
    assert!(validate_rule_payload("AND", "((DOMAIN,a.com),(NETWORK,UDP))").is_ok());
    assert!(validate_rule_payload("AND", "(DOMAIN,a.com),(NETWORK,UDP)").is_err());
    assert!(validate_rule_payload("AND", "((DOMAIN,a.com),(NETWORK,icmp))").is_err());
    assert!(validate_rule_payload("DST-PORT", "[80/443]").is_err());
    assert!(validate_rule_payload("DST-PORT", "0").is_err());
    assert!(validate_rule_payload("DST-PORT", "80/443/8000-8080").is_ok());
    assert!(validate_rule_payload("IP-SUFFIX", "8.8.8.8").is_err());
    assert!(validate_rule_payload("IP-SUFFIX", "8.8.8.8/24").is_ok());
    assert!(validate_rule_payload("", "foo").is_err());
    assert!(validate_rule_payload("UNKNOWN-TYPE", "foo").is_err());
    assert!(validate_rule_payload("DOMAIN", "bad\thost.com").is_err());

    let parsed_regex = parse_rule_string(r"DOMAIN-REGEX,foo\(bar,PROXY", true);
    assert_eq!(parsed_regex.payload, r"foo\(bar");
    assert_eq!(parsed_regex.proxy, "PROXY");

    // 7. SUB-RULE survives resolve_effective_rules; invalid replacement_rule & bad params are dropped
    let eff_rules = resolve_effective_rules(
        &["DOMAIN,a.com,PROXY".into(), "MATCH,DIRECT".into()],
        &[
            test_rule_top("sub", "SUB-RULE", "(NETWORK,tcp)", "my-sub", 0),
            CustomRuleItem {
                source_rule: Some("DOMAIN,a.com,PROXY".into()),
                source_occurrence: Some(0),
                replacement_rule: Some("IP-CIDR,invalid,DIRECT".into()),
                ..test_rule("bad-repl", "IP-CIDR", "invalid", "DIRECT")
            },
            CustomRuleItem {
                additional_params: vec!["no-resolve".into()],
                ..test_rule("bad-param", "DOMAIN", "ok.com", "DIRECT")
            },
        ],
    );
    assert!(eff_rules
        .iter()
        .any(|r| r == "SUB-RULE,(NETWORK,tcp),my-sub"));
    assert!(!eff_rules.iter().any(|r| r.contains("invalid")));
    assert!(!eff_rules.iter().any(|r| r.contains("ok.com")));

    // 8. RuleItem tolerates null fields from Mihomo API
    let item: RuleItem = serde_json::from_str(r#"{"type":"Match","payload":null,"proxy":null}"#)
        .expect("nullable RuleItem");
    assert_eq!(item.rule_type, "Match");
    assert_eq!(item.payload, "");
    assert_eq!(item.proxy, "");

    // 9. ProfileManager::mutate_custom_rules atomic update
    let dir = tempdir().unwrap();
    let mgr = ProfileManager::new(dir.path());
    let prof = mgr
        .add_profile(AddProfileDto {
            name: Some("MutateTest".into()),
            profile_type: "local".into(),
            content: Some("proxies: []\nrules:\n  - MATCH,DIRECT\n".into()),
            ..Default::default()
        })
        .await
        .unwrap();
    mgr.mutate_custom_rules(&prof.id, |rules| {
        rules.push(test_rule("r1", "DOMAIN", "one.example", "DIRECT"));
    })
    .await
    .unwrap();
    let updated = mgr.get_profile_by_id(&prof.id).await.unwrap();
    assert_eq!(updated.custom_rules.len(), 1);
    assert_eq!(updated.custom_rules[0].payload, "one.example");
}

#[tokio::test]
async fn mihomo_rule_quarantine_and_yaml_metadata_roundtrip() {
    use qzyrium_core::rule_editor::{
        parse_base_rules_from_yaml, parse_mihomo_rule_error, parse_yaml_to_visual_rules,
        quarantine_invalid_rules_local, serialize_rules_to_yaml, validate_rules_with_mihomo,
        VisualRuleItem,
    };

    // 1. parse_mihomo_rule_error parses typical Mihomo fatal output
    let parsed_err = parse_mihomo_rule_error(
        r#"time="2026-01-01" level=fatal msg="Parse config error: rules[2] [DOMAIN,a.com,NO-SUCH-GROUP] error: proxy [NO-SUCH-GROUP] not found""#,
    );
    assert!(parsed_err.is_some());
    let (err_idx, err_detail) = parsed_err.unwrap();
    assert_eq!(err_idx, 2);
    assert!(err_detail.contains("NO-SUCH-GROUP"), "got: {}", err_detail);

    // 2. render_with_rule_ids maps custom/replaced rules to Some(id) and untouched base rules to None
    let profile_yaml = "proxies: []\nproxy-groups:\n  - name: PROXY\n    type: select\n    proxies:\n      - DIRECT\nrules:\n  - DOMAIN,base.example,DIRECT\n  - MATCH,PROXY\n";
    let settings = serde_json::json!({
        "kernel": {
            "mixedPort": 7895,
            "controllerPort": 9095,
            "mode": "rule",
            "logLevel": "info",
            "tun": { "enable": false }
        }
    });
    let builder = ActiveConfigBuilder::from_settings(settings);
    let custom_rules = vec![
        test_rule_top("c-valid", "DOMAIN", "custom.example", "DIRECT", 0),
        test_rule_top(
            "c-missing-group",
            "DOMAIN",
            "broken-group.example",
            "MISSING-GROUP",
            1,
        ),
    ];
    let (_rendered, rule_ids) = builder
        .render_with_rule_ids(profile_yaml, &custom_rules)
        .expect("render_with_rule_ids");
    assert_eq!(
        rule_ids,
        vec![
            Some("c-valid".to_string()),
            Some("c-missing-group".to_string()),
            None,
            None
        ]
    );

    // 3. Local quarantine catches unknown types & bad payloads, and clears when fixed
    let local_q = quarantine_invalid_rules_local(vec![
        test_rule("bad-type", "INVALID-RULE-TYPE", "x.com", "DIRECT"),
        CustomRuleItem {
            validation_error: Some("stale error".into()),
            ..test_rule("good", "DOMAIN", "good.example", "DIRECT")
        },
    ]);
    assert!(local_q[0].validation_error.is_some());
    assert!(local_q[1].validation_error.is_none());

    // 4. YAML disabled: metadata round-trip preserves quarantined rule + error + enabled flag
    let base = parse_base_rules_from_yaml(profile_yaml);
    let mut visual = base.clone();
    visual.insert(
        0,
        VisualRuleItem {
            id: "q1".into(),
            rule_type: "DOMAIN".into(),
            payload: "broken-group.example".into(),
            proxy: "MISSING-GROUP".into(),
            additional_params: vec![],
            position: Some("top".into()),
            is_custom: true,
            is_deleted: false,
            offset: Some(0),
            source_rule: None,
            source_occurrence: None,
            is_moved: false,
            enabled: true,
            validation_error: Some("proxy [MISSING-GROUP] not found".into()),
        },
    );
    let yaml_out = serialize_rules_to_yaml(&visual);
    assert!(yaml_out.contains("validationError"));
    assert!(yaml_out.contains("MISSING-GROUP"));
    let parsed_back =
        parse_yaml_to_visual_rules(&yaml_out, &base).expect("round-trip quarantined yaml");
    let q_back = parsed_back
        .iter()
        .find(|r| r.payload == "broken-group.example")
        .expect("quarantined rule preserved");
    assert!(q_back.enabled, "quarantined rule keeps enabled=true");
    assert_eq!(
        q_back.validation_error.as_deref(),
        Some("proxy [MISSING-GROUP] not found")
    );

    // 5. Full mihomo -t quarantine loop (runs when bundled resources/sidecar/mihomo(.exe) exists)
    let bin_name = if cfg!(windows) {
        "mihomo.exe"
    } else {
        "mihomo"
    };
    let candidate_bins = [
        std::path::PathBuf::from("resources/sidecar").join(bin_name),
        std::path::PathBuf::from("../../resources/sidecar").join(bin_name),
    ];
    if let Some(mihomo_bin) = candidate_bins.into_iter().find(|p| p.exists()) {
        let dir = tempdir().unwrap();
        let input_rules = vec![
            test_rule_top("valid-rule", "DOMAIN", "good.example", "DIRECT", 0),
            test_rule_top(
                "bad-group",
                "DOMAIN",
                "badgroup.example",
                "MISSING-GROUP",
                1,
            ),
            test_rule_top(
                "bad-type",
                "INVALID-RULE-TYPE",
                "badtype.example",
                "DIRECT",
                2,
            ),
        ];

        let validated = validate_rules_with_mihomo(
            &builder,
            profile_yaml,
            input_rules,
            &mihomo_bin,
            dir.path(),
        )
        .await
        .expect("quarantine should succeed by marking bad rules");

        assert!(
            validated[0].validation_error.is_none(),
            "valid rule stays active"
        );
        assert!(
            validated[1]
                .validation_error
                .as_deref()
                .is_some_and(|e| e.contains("MISSING-GROUP")),
            "missing-group rule should be quarantined by mihomo -t: {:?}",
            validated[1].validation_error
        );
        assert!(
            validated[2].validation_error.is_some(),
            "invalid rule type should be quarantined"
        );

        // Ensure temp .validate-*.yaml file was cleaned up
        let leftover: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().starts_with(".validate-"))
            .collect();
        assert!(
            leftover.is_empty(),
            "temp validation file must be cleaned up"
        );

        // Recovery: fixing bad-group to PROXY clears its validation_error
        let mut repaired = validated.clone();
        repaired[1].proxy = "PROXY".into();
        repaired[2].rule_type = "DOMAIN".into();
        let recovered =
            validate_rules_with_mihomo(&builder, profile_yaml, repaired, &mihomo_bin, dir.path())
                .await
                .expect("repaired rules should pass");
        assert!(recovered.iter().all(|r| r.validation_error.is_none()));

        // Base profile error must remain fatal
        let broken_profile =
            "proxies: []\nrules:\n  - DOMAIN,base.example,NO-SUCH-BASE-GROUP\n  - MATCH,DIRECT\n";
        let base_err = validate_rules_with_mihomo(
            &builder,
            broken_profile,
            vec![recovered[0].clone()],
            &mihomo_bin,
            dir.path(),
        )
        .await;
        assert!(
            base_err.is_err(),
            "invalid base profile rule must fail fatally"
        );
    }
}

#[tokio::test]
async fn test_incomplete_backup_does_not_wipe_profiles_or_themes() {
    use qzyrium_core::backup::{export_backup_json, import_backup_json};
    use qzyrium_core::profile_manager::ProfileFetchOptions;
    use qzyrium_core::themes::{CustomThemePack, ThemeStore};
    use qzyrium_core::{AddProfileDto, ProfileManager, SettingService};
    use serde_json::{json, Value};
    use std::collections::HashMap;
    use tempfile::tempdir;

    let dir = tempdir().unwrap();
    let settings = SettingService::new(dir.path());
    let profiles = ProfileManager::new(dir.path());
    let themes = ThemeStore::new(dir.path());

    let p_a = profiles
        .add_profile_with_options(
            AddProfileDto {
                profile_type: "local".into(),
                name: Some("Profile A".into()),
                url: None,
                content: Some("proxies: []\nrules:\n  - MATCH,DIRECT\n".into()),
                custom_ua: None,
                send_hwid: None,
                update_via_proxy: None,
            },
            ProfileFetchOptions::default(),
        )
        .await
        .unwrap();
    let p_b = profiles
        .add_profile_with_options(
            AddProfileDto {
                profile_type: "local".into(),
                name: Some("Profile B".into()),
                url: None,
                content: Some("proxies: []\nrules:\n  - MATCH,REJECT\n".into()),
                custom_ua: None,
                send_hwid: None,
                update_via_proxy: None,
            },
            ProfileFetchOptions::default(),
        )
        .await
        .unwrap();
    // Create .yaml.bak files to verify they are also untouched on rejected imports
    let bak_a = dir
        .path()
        .join("profiles")
        .join(format!("{}.yaml.bak", p_a.id));
    let bak_b = dir
        .path()
        .join("profiles")
        .join(format!("{}.yaml.bak", p_b.id));
    std::fs::write(&bak_a, "proxies: []\nrules:\n  - MATCH,DIRECT\n").unwrap();
    std::fs::write(&bak_b, "proxies: []\nrules:\n  - MATCH,REJECT\n").unwrap();

    let mut tokens = HashMap::new();
    tokens.insert("--primary".into(), "#112233".into());
    themes
        .save(&CustomThemePack {
            id: "my-theme".into(),
            name: "My Theme".into(),
            base: "dark".into(),
            tokens,
        })
        .unwrap();
    let theme_path = dir.path().join("themes").join("my-theme.json");
    assert!(theme_path.exists());

    settings
        .update_value(json!({ "activeProfileId": p_a.id }))
        .await
        .unwrap();
    let valid_json = export_backup_json(&settings, &profiles, dir.path(), "0.4.0")
        .await
        .unwrap();

    // 1. Missing `profiles` with empty `profileContents` and null `activeProfileId` must fail
    let mut missing_profiles: Value = serde_json::from_str(&valid_json).unwrap();
    missing_profiles.as_object_mut().unwrap().remove("profiles");
    missing_profiles["profileContents"] = json!({});
    missing_profiles["settings"]["activeProfileId"] = Value::Null;
    assert!(import_backup_json(
        &missing_profiles.to_string(),
        &settings,
        &profiles,
        dir.path()
    )
    .await
    .is_err());

    // 2. Wrong-type `profiles` (null / object) must fail
    for bad in [Value::Null, json!({})] {
        let mut wrong_type: Value = serde_json::from_str(&valid_json).unwrap();
        wrong_type["profiles"] = bad;
        wrong_type["profileContents"] = json!({});
        wrong_type["settings"]["activeProfileId"] = Value::Null;
        assert!(
            import_backup_json(&wrong_type.to_string(), &settings, &profiles, dir.path())
                .await
                .is_err()
        );
    }

    // 3. Malformed `themes` entry with valid profiles must fail without wiping themes
    let mut bad_theme: Value = serde_json::from_str(&valid_json).unwrap();
    bad_theme["themes"] = json!([{ "broken": true }]);
    assert!(
        import_backup_json(&bad_theme.to_string(), &settings, &profiles, dir.path())
            .await
            .is_err()
    );

    // 4. Non-string entry in `profileContents` must fail
    let mut bad_content: Value = serde_json::from_str(&valid_json).unwrap();
    bad_content["profileContents"][&p_a.id] = json!(12345);
    assert!(
        import_backup_json(&bad_content.to_string(), &settings, &profiles, dir.path())
            .await
            .is_err()
    );

    // Verify nothing was deleted or corrupted
    assert_eq!(profiles.get_profiles().await.len(), 2);
    assert_eq!(
        profiles.get_active_profile_id().await.as_deref(),
        Some(p_a.id.as_str())
    );
    assert!(bak_a.exists() && bak_b.exists());
    assert!(theme_path.exists());
    assert_eq!(themes.load_all().len(), 1);

    // 5. Classic backup without `themes` must preserve pre-existing custom themes
    let classic_backup = json!({
        "format": "qzyrium-backup",
        "version": 1,
        "createdAt": "2026-12-15T00:00:00Z",
        "settings": { "general": { "language": "en" }, "activeProfileId": "p1" },
        "profiles": [{
            "profile": {
                "id": "p1",
                "name": "Classic Profile",
                "type": "local",
                "updatedAt": 1700000000
            },
            "content": "proxies: []\nrules:\n  - MATCH,DIRECT\n"
        }]
    })
    .to_string();
    import_backup_json(&classic_backup, &settings, &profiles, dir.path())
        .await
        .expect("classic backup without themes should succeed");
    assert_eq!(profiles.get_profiles().await.len(), 1);
    assert!(
        theme_path.exists(),
        "classic backup without themes must preserve custom themes"
    );
    assert_eq!(themes.load_all().len(), 1);
}
