use qzyrium_clash_lib::core::config_builder::ActiveConfigBuilder;
use qzyrium_clash_lib::settings::SettingService;
use serde_json::{json, Value};

async fn settings() -> Value {
    let dir = tempfile::tempdir().unwrap();
    SettingService::new(dir.path()).get_value().await
}

#[tokio::test]
async fn overrides_and_inheritance_match_effective_values() {
    let mut cfg = settings().await;
    cfg["kernel"]["inheritMixedPort"] = json!(true);
    cfg["kernel"]["inheritLogLevel"] = json!(true);
    cfg["kernel"]["mode"] = json!("global");
    cfg["kernel"]["allowLan"] = json!(true);
    cfg["kernel"]["options"] = json!({ "port": 8100, "ipv6": false });
    cfg["kernel"]["dns"] = json!({ "nameserver": ["9.9.9.9"] });
    cfg["kernel"]["resources"] = json!({ "geox-url": { "geoip": "local.dat" } });
    let builder = ActiveConfigBuilder::from_settings(cfg);
    let profile = "mixed-port: 8123\nport: 8888\nlog-level: debug\nsecret: subscription-secret\ndns:\n  enable: true\n  enhanced-mode: redir-host\ngeox-url:\n  geosite: site.dat\n";
    let effective = builder.effective_values(profile).unwrap();
    assert_eq!(effective["ports"]["mixed-port"], json!({ "value": 8123, "source": "profile" }));
    assert_eq!(effective["ports"]["port"], json!({ "value": 8100, "source": "override" }));
    assert_eq!(effective["ports"]["socks-port"], json!({ "value": 0, "source": "default" }));
    assert_eq!(effective["logLevel"], json!({ "value": "debug", "source": "profile" }));
    let doc: Value = serde_yaml::from_str(&builder.render(profile).unwrap()).unwrap();
    assert_eq!(doc["mode"], "global");
    assert_eq!(doc["allow-lan"], true);
    assert_eq!(doc["secret"], "");
    assert_eq!(doc["port"], 8100);
    assert_eq!(doc["dns"]["enhanced-mode"], "redir-host");
    assert_eq!(doc["dns"]["nameserver"], json!(["9.9.9.9"]));
    assert_eq!(doc["geox-url"], json!({"geoip": "local.dat", "geosite": "site.dat"}));
}

#[tokio::test]
async fn tun_preserves_dns_and_profile_options() {
    let mut cfg = settings().await;
    cfg["kernel"]["tun"]["enable"] = json!(true);
    cfg["kernel"]["tun"]["stack"] = json!("system");
    cfg["kernel"]["tun"]["autoRoute"] = json!(false);
    cfg["kernel"]["tun"]["strictRoute"] = json!(true);
    cfg["kernel"]["tun"]["options"] = json!({ "mtu": 1400 });
    let builder = ActiveConfigBuilder::from_settings(cfg.clone());
    let profile = "dns:\n  enable: true\n  enhanced-mode: redir-host\n  nameserver: [9.9.9.9]\ntun:\n  device: CustomDevice\n";
    let doc: Value = serde_yaml::from_str(&builder.render(profile).unwrap()).unwrap();
    assert_eq!(doc["dns"]["enhanced-mode"], "redir-host");
    assert_eq!(doc["tun"]["device"], "CustomDevice");
    assert_eq!(doc["tun"]["mtu"], 1400);
    assert_eq!(doc["tun"]["stack"], "system");
    assert_eq!(doc["tun"]["auto-route"], false);
    assert_eq!(doc["tun"]["strict-route"], true);
    assert_eq!(doc["tun"]["dns-hijack"], json!(["any:53"]));
    cfg["kernel"]["tun"]["enable"] = json!(false);
    let disabled = ActiveConfigBuilder::from_settings(cfg).render(profile).unwrap();
    let doc: Value = serde_yaml::from_str(&disabled).unwrap();
    assert_eq!(doc["tun"]["enable"], false);
    assert_eq!(doc["tun"]["device"], "CustomDevice");
}

#[tokio::test]
async fn invalid_profiles_do_not_replace_last_config() {
    let builder = ActiveConfigBuilder::from_settings(settings().await);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("active.yaml");
    std::fs::write(&path, "previous configuration").unwrap();
    for invalid in ["proxies: [", "- list", "null", "port: 7895", "socks-port: 9095"] {
        assert!(builder.build_and_write(invalid, &path).is_err(), "must reject {invalid}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "previous configuration");
    }
    builder.build_and_write("", &path).unwrap();
    let doc: Value = serde_yaml::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(doc["rules"], json!(["MATCH,DIRECT"]));
}
