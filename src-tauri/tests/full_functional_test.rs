use qzyrium_clash_lib::core::config_builder::{parse_offline_proxies, ActiveConfigBuilder};
use qzyrium_clash_lib::core::process::{CoreState, MihomoProcessManager};
use qzyrium_clash_lib::core::MihomoApiClient;
use qzyrium_clash_lib::profile::{AddProfileDto, CustomRuleItem, ProfileRepository};
use qzyrium_clash_lib::settings::SettingService;
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[tokio::test]
async fn test_profile_lifecycle_and_offline_proxies() {
    let tmp_dir = tempfile::tempdir().expect("create temp dir");
    let repo = ProfileRepository::new(tmp_dir.path().to_path_buf());

    // 1. Add profile with realistic proxy configurations
    let raw_yaml = r#"
port: 7890
socks-port: 7891
mode: rule
log-level: info
proxies:
  - name: "Tokyo-01"
    type: ss
    server: 1.2.3.4
    port: 8388
    cipher: aes-256-gcm
    password: "password"
  - name: "Frankfurt-02"
    type: vmess
    server: 5.6.7.8
    port: 443
    uuid: "a1b2c3d4-e5f6-7a8b-9c0d-1e2f3a4b5c6d"
    alterId: 0
    cipher: auto
proxy-groups:
  - name: "PROXY"
    type: select
    proxies:
      - "Tokyo-01"
      - "Frankfurt-02"
      - DIRECT
rules:
  - MATCH,DIRECT
"#;

    let dto = AddProfileDto {
        name: Some("Test Profile".to_string()),
        url: None,
        profile_type: "local".to_string(),
        content: Some(raw_yaml.to_string()),
        send_hwid: None,
        update_via_proxy: None,
    };

    let profile = repo.add(dto).await.expect("profile created");
    assert_eq!(profile.name, "Test Profile");

    // Save YAML content
    repo.save_raw_config(&profile.id, raw_yaml)
        .await
        .expect("save raw yaml");

    // Set active
    repo.set_active(&profile.id).await.expect("set active");
    let active = repo.get_active().await.expect("get active");
    assert_eq!(active.id, profile.id);

    // Save custom rules
    let custom_rules = vec![
        CustomRuleItem {
            id: "rule-1".to_string(),
            rule_type: "DOMAIN-SUFFIX".to_string(),
            payload: "google.com".to_string(),
            target: "PROXY".to_string(),
            enabled: true,
            ..Default::default()
        },
        CustomRuleItem {
            id: "rule-2".to_string(),
            rule_type: "GEOIP".to_string(),
            payload: "RU".to_string(),
            target: "DIRECT".to_string(),
            enabled: true,
            ..Default::default()
        },
    ];
    repo.save_custom_rules(&profile.id, custom_rules.clone())
        .await
        .expect("save custom rules");

    let saved_rules = repo
        .get_custom_rules(&profile.id)
        .await
        .expect("get custom rules");
    assert_eq!(saved_rules.len(), 2);
    assert_eq!(saved_rules[0].payload, "google.com");

    // 2. Parse offline proxies
    let offline = parse_offline_proxies(raw_yaml);
    let map = offline.as_object().expect("offline proxies map");

    // Check individual nodes
    assert!(map.contains_key("Tokyo-01"));
    assert_eq!(map["Tokyo-01"]["type"], "SS");

    assert!(map.contains_key("Frankfurt-02"));
    assert_eq!(map["Frankfurt-02"]["type"], "VMESS");

    // Check built-in nodes
    assert!(map.contains_key("DIRECT"));
    assert!(map.contains_key("REJECT"));
    assert!(map.contains_key("GLOBAL"));

    // Check proxy group
    assert!(map.contains_key("PROXY"));
    assert_eq!(map["PROXY"]["type"], "select");
    assert_eq!(map["PROXY"]["now"], "Tokyo-01");
    let all = map["PROXY"]["all"].as_array().expect("all nodes array");
    assert_eq!(all.len(), 3);
}

#[tokio::test]
async fn test_settings_service_and_config_generation() {
    let tmp_dir = tempfile::tempdir().expect("create temp dir");
    let service = SettingService::new(tmp_dir.path());

    let (mixed, controller, secret, tun) = service.get_core_ports().await;
    assert_eq!(mixed, 7895);
    assert_eq!(controller, 9095);
    assert_eq!(secret, None);
    assert_eq!(tun, false);

    // Patch ports and tun
    let patch = serde_json::json!({
        "kernel": {
            "mixedPort": 18888,
            "controllerPort": 19999,
            "controllerSecret": "custom-secret",
            "tun": {
                "enable": true
            }
        },
        "general": {
            "autoCloseConnection": true
        }
    });

    service.update_value(patch).await.expect("update settings");

    let (mixed2, controller2, secret2, tun2) = service.get_core_ports().await;
    assert_eq!(mixed2, 18888);
    assert_eq!(controller2, 19999);
    assert_eq!(secret2, Some("custom-secret".to_string()));
    assert_eq!(tun2, true);

    // Build config with TUN = true -> Fake-IP DNS must be injected
    let config_path = tmp_dir.path().join("active-config.yaml");
    let builder = ActiveConfigBuilder::new(mixed2, controller2, secret2.clone(), tun2);

    let base_yaml = "mode: rule\nproxies: []\nrules: [MATCH,DIRECT]\n";
    builder
        .build_and_write(base_yaml, &config_path)
        .expect("write active config");

    let active_content = std::fs::read_to_string(&config_path).expect("read active config");
    assert!(active_content.contains("mixed-port: 18888"));
    assert!(active_content.contains("secret: custom-secret"));
    assert!(active_content.contains("fake-ip-range: 198.18.0.1/16"));
    assert!(active_content.contains("auto-route: true"));

    // Build config with TUN = false
    let builder_notun = ActiveConfigBuilder::new(mixed2, controller2, secret2, false);
    builder_notun
        .build_and_write(base_yaml, &config_path)
        .expect("write active config");

    let notun_content = std::fs::read_to_string(&config_path).expect("read active config");
    assert!(!notun_content.contains("tun:"));
    assert!(!notun_content.contains("fake-ip-range"));
}

#[tokio::test]
async fn test_mihomo_process_lifecycle_and_non_blocking_disconnect() {
    // Resolve mihomo executable
    let candidate_paths = [
        PathBuf::from("resources").join("sidecar").join("mihomo.exe"),
        PathBuf::from("..").join("resources").join("sidecar").join("mihomo.exe"),
        PathBuf::from(r"D:\Projects\Electron\QzyriumVPNRust\resources\sidecar\mihomo.exe"),
    ];

    let binary_path = candidate_paths.into_iter().find(|p| p.exists());
    if binary_path.is_none() {
        println!("[SKIP] Mihomo executable not found, skipping real core process test");
        return;
    }
    let binary_path = binary_path.unwrap();

    let tmp_dir = tempfile::tempdir().expect("create temp dir");
    let data_dir = tmp_dir.path().to_path_buf();

    // Copy geo files if available
    let geo_sources = [
        PathBuf::from("resources").join("files"),
        PathBuf::from("..").join("resources").join("files"),
        PathBuf::from(r"D:\Projects\Electron\QzyriumVPNRust\resources\files"),
    ];
    if let Some(geo_dir) = geo_sources.into_iter().find(|p| p.exists()) {
        for file in &["country.mmdb", "geosite.dat", "geoip.dat"] {
            let src = geo_dir.join(file);
            let dst = data_dir.join(file);
            if src.exists() {
                let _ = std::fs::copy(src, dst);
            }
        }
    }

    let mixed_port = 27895;
    let controller_port = 29095;
    let secret = Some("test_e2e_secret".to_string());

    let config_path = data_dir.join("active-config.yaml");
    let builder = ActiveConfigBuilder::new(mixed_port, controller_port, secret.clone(), false);
    let base_yaml = r#"
mode: rule
log-level: info
proxies: []
rules:
  - MATCH,DIRECT
"#;
    builder
        .build_and_write(base_yaml, &config_path)
        .expect("write test config");

    let process_mgr = MihomoProcessManager::new();
    let mut state_rx = process_mgr.subscribe_state();

    // Concurrent starts must create exactly one process/session.
    let (first, second) = tokio::join!(
        process_mgr.start(binary_path.clone(), config_path.clone(), data_dir.clone()),
        process_mgr.start(binary_path.clone(), config_path.clone(), data_dir.clone())
    );
    first.expect("first start");
    second.expect("second start");

    assert_eq!(process_mgr.get_state().await, CoreState::Running);

    // Verify REST API responds
    let api_client = MihomoApiClient::new(controller_port, secret);
    let mut api_ready = false;
    for _ in 0..20 {
        tokio::time::sleep(Duration::from_millis(200)).await;
        if let Ok(configs) = api_client.get_configs().await {
            if configs.get("port").is_some() || configs.get("mixed-port").is_some() {
                api_ready = true;
                break;
            }
        }
    }
    assert!(api_ready, "Mihomo REST API did not become ready in 4 seconds");

    // Perform disconnect and measure stop time (must not deadlock!)
    let start_stop = Instant::now();
    let (first, second) = tokio::join!(process_mgr.stop(), process_mgr.stop());
    first.expect("first stop");
    second.expect("second stop");
    let stop_duration = start_stop.elapsed();

    println!("Process stopped cleanly in {:?}", stop_duration);
    assert!(
        stop_duration < Duration::from_millis(2500),
        "Stop took too long ({:?}), possible deadlock or hang!",
        stop_duration
    );

    // Verify state transitioned to Stopped
    let final_state = process_mgr.get_state().await;
    assert_eq!(final_state, CoreState::Stopped);

    // Also verify state subscriber received Stopped
    let mut saw_stopped = false;
    while let Ok(st) = state_rx.try_recv() {
        if st == CoreState::Stopped {
            saw_stopped = true;
            break;
        }
    }
    assert!(saw_stopped, "State subscriber should receive CoreState::Stopped");
    assert!(process_mgr.get_failure().await.is_none());
    assert!(process_mgr.get_session_started_at().await.is_none());

    // Restart must not race with bookkeeping from the previous supervisor.
    process_mgr.start(binary_path, config_path, data_dir).await.expect("restart");
    process_mgr.stop().await.expect("stop restarted core");
    assert!(process_mgr.get_failure().await.is_none());
}

#[test]
fn test_theme_store_lifecycle() {
    let tmp_dir = tempfile::tempdir().expect("create temp dir");
    let store = qzyrium_clash_lib::theme::ThemeStore::new(tmp_dir.path());

    let (initial_themes, skipped) = store.list_themes();
    assert!(initial_themes.is_empty());
    assert!(skipped.is_empty());

    let pack = serde_json::json!({
        "id": "dracula-pack",
        "name": "Dracula Pack",
        "author": "MISQZY",
        "themes": []
    });

    let themes_after_save = store.save_theme(pack).expect("save theme");
    assert_eq!(themes_after_save.len(), 1);
    assert_eq!(themes_after_save[0]["id"], "dracula-pack");

    let themes_after_delete = store.delete_theme("dracula-pack").expect("delete theme");
    assert!(themes_after_delete.is_empty());
}

#[test]
fn test_core_service_version_detection() {
    let sample_raw = "Mihomo Meta v1.19.33 windows amd64 with go1.26.10 Wed Oct 21 16:44:37 UTC 2026";
    let ver = qzyrium_clash_lib::core::CoreService::parse_version_string(sample_raw);
    assert_eq!(ver, "1.19.33");
}
