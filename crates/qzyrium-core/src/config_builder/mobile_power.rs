use serde_json::{json, Value as Json};

pub(super) fn apply_mobile_power_save(settings: &Json, doc: &mut Json) {
    let mobile_power_save = settings["kernel"]["mobilePowerSave"]
        .as_bool()
        .unwrap_or(false);
    if mobile_power_save {
        // Non-root Android cannot inspect other apps' /proc sockets; `strict` causes
        // per-connection netlink/procfs scans that burn CPU & battery for zero benefit.
        doc["find-process-mode"] = json!("off");
        doc["geodata-loader"] = json!("memconservative");
        doc["geo-auto-update"] = json!(false);
        // Clamp aggressive desktop keep-alive intervals even when already set by a remote
        // profile YAML (e.g. 15-30s probes keep LTE/5G radios stuck in high-power RRC tail).
        let keep_alive_idle = doc
            .get("keep-alive-idle")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        if keep_alive_idle < 600 {
            doc["keep-alive-idle"] = json!(600);
        }
        let keep_alive_interval = doc
            .get("keep-alive-interval")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        if keep_alive_interval < 60 {
            doc["keep-alive-interval"] = json!(60);
        }
        // Force-disable Happy-Eyeballs parallel TCP dialing on mobile so every outbound dial
        // does not multiply cellular radio wakeups, TLS handshakes, and sockets.
        doc["tcp-concurrent"] = json!(false);
        // Prevent remote profiles from re-enabling TCP keep-alive probes on mobile radios.
        doc["disable-keep-alive"] = json!(true);
        // Use Mihomo's succinct domain trie matcher to shrink Go heap & GC cycles for GEOSITE rules.
        doc["geosite-matcher"] = json!("succinct");
        // HevTunBridge mapdns / Direct TUN fake-ip handles mappings in RAM on Android, and Qzyrium
        // already persists selectedGroupProxies in settings.json; disable cache.db bbolt flash writes.
        if let Some(prof) = doc.as_object_mut().and_then(|m| {
            m.entry("profile".to_string())
                .or_insert_with(|| json!({}))
                .as_object_mut()
        }) {
            prof.insert("store-fake-ip".to_string(), json!(false));
            prof.insert("store-selected".to_string(), json!(false));
        }
        // Enforce lazy health-checks and >= configured interval (default 600s) on auto-testing
        // groups/providers so Mihomo never wakes the cellular radio every 60-300s while idle in Doze.
        let min_auto_interval = settings["kernel"]["mobileAutoTestIntervalSec"]
            .as_u64()
            .unwrap_or(600)
            .clamp(300, 86_400);
        let max_auto_nodes = settings["kernel"]["mobileAutoTestMaxNodes"]
            .as_u64()
            .unwrap_or(0)
            .min(500) as usize;
        let all_group_names: std::collections::HashSet<String> = doc
            .get("proxy-groups")
            .and_then(|v| v.as_array())
            .map(|groups| {
                groups
                    .iter()
                    .filter_map(|g| g.get("name").and_then(|n| n.as_str()).map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        if let Some(groups) = doc.get_mut("proxy-groups").and_then(|v| v.as_array_mut()) {
            for g in groups {
                let Some(obj) = g.as_object_mut() else {
                    continue;
                };
                let gtype = obj
                    .get("type")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if matches!(gtype.as_str(), "url-test" | "fallback" | "load-balance" | "smart") {
                    obj.insert("lazy".to_string(), json!(true));
                    let interval = obj
                        .get("interval")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(300);
                    if interval < min_auto_interval {
                        obj.insert("interval".to_string(), json!(min_auto_interval));
                    }
                    // When explicitly configured, cap inline leaf candidates of url-test groups
                    // (without `use` providers) while preserving group references and builtins.
                    let has_use_providers = obj
                        .get("use")
                        .and_then(|v| v.as_array())
                        .is_some_and(|a| !a.is_empty());
                    if max_auto_nodes > 0
                        && matches!(gtype.as_str(), "url-test" | "smart")
                        && !has_use_providers
                    {
                        if let Some(proxies) =
                            obj.get_mut("proxies").and_then(|v| v.as_array_mut())
                        {
                            let mut kept: Vec<Json> = Vec::with_capacity(proxies.len());
                            let mut leaf_count = 0usize;
                            for entry in proxies.iter() {
                                let name = entry.as_str().unwrap_or("");
                                let is_ref_or_builtin = all_group_names.contains(name)
                                    || crate::models::BUILTIN_OUTBOUNDS
                                        .iter()
                                        .any(|b| b.eq_ignore_ascii_case(name));
                                if is_ref_or_builtin {
                                    kept.push(entry.clone());
                                } else if leaf_count < max_auto_nodes {
                                    kept.push(entry.clone());
                                    leaf_count += 1;
                                }
                            }
                            if kept.is_empty() && !proxies.is_empty() {
                                kept.push(proxies[0].clone());
                            }
                            *proxies = kept;
                        }
                    }
                }
            }
        }
        for section in ["proxy-providers", "rule-providers"] {
            if let Some(providers) = doc.get_mut(section).and_then(|v| v.as_object_mut()) {
                for (_name, prov) in providers.iter_mut() {
                    let Some(obj) = prov.as_object_mut() else {
                        continue;
                    };
                    if let Some(interval) = obj.get("interval").and_then(|v| v.as_u64()) {
                        if interval > 0 && interval < 21600 {
                            obj.insert("interval".to_string(), json!(21600));
                        }
                    }
                    if section == "proxy-providers" {
                        if let Some(hc) =
                            obj.get_mut("health-check").and_then(|v| v.as_object_mut())
                        {
                            hc.insert("lazy".to_string(), json!(true));
                            if let Some(interval) = hc.get("interval").and_then(|v| v.as_u64()) {
                                if interval > 0 && interval < min_auto_interval {
                                    hc.insert("interval".to_string(), json!(min_auto_interval));
                                }
                            }
                        }
                    }
                }
            }
        }
    } else {
        if doc.get("find-process-mode").is_none() {
            doc["find-process-mode"] = json!("strict");
        }
        if doc.get("geodata-loader").is_none() {
            doc["geodata-loader"] = json!("memconservative");
        }
    }
    if settings["general"]["lowMemoryMode"]
        .as_bool()
        .unwrap_or(false)
    {
        doc["geodata-mode"] = json!(false);
    }
}

#[cfg(test)]
mod tests {
    use super::super::ActiveConfigBuilder;
    use serde_json::{json, Value as Json};

    #[test]
    fn mobile_power_save_tunes_keepalive_and_lazy_healthchecks() {
        let yaml = r#"
find-process-mode: strict
proxies:
  - name: DE-1
    type: ss
    server: 1.1.1.1
    port: 443
    cipher: aes-256-gcm
    password: secret
tcp-concurrent: true
keep-alive-idle: 15
keep-alive-interval: 30
dns:
  enable: true
  listen: 0.0.0.0:53
  ipv6: true
proxy-groups:
  - name: Auto
    type: url-test
    url: http://www.gstatic.com/generate_204
    interval: 60
    lazy: false
    proxies:
      - DE-1
proxy-providers:
  sub:
    type: http
    url: https://example.com/sub.yaml
    interval: 600
    health-check:
      enable: true
      interval: 120
      lazy: false
rule-providers:
  ads:
    type: http
    behavior: domain
    url: https://example.com/ads.yaml
    interval: 1800
rules:
  - MATCH,Auto
"#;
        let settings = json!({
            "kernel": {
                "mixedPort": 7895,
                "controllerPort": 9095,
                "controllerSecret": "abc",
                "mode": "rule",
                "logLevel": "warning",
                "mobilePowerSave": true,
                "tun": { "enable": false }
            }
        });
        let rendered = ActiveConfigBuilder::from_settings(settings)
            .render(yaml)
            .expect("render mobile config");
        let parsed: Json = serde_yaml::from_str(&rendered).expect("parse rendered yaml");
        assert_eq!(parsed["find-process-mode"], "off");
        assert_eq!(parsed["keep-alive-idle"], 600);
        assert_eq!(parsed["keep-alive-interval"], 60);
        assert_eq!(parsed["tcp-concurrent"], false);
        assert_eq!(parsed["disable-keep-alive"], true);
        assert_eq!(parsed["geosite-matcher"], "succinct");
        assert_eq!(parsed["geo-auto-update"], false);
        assert_eq!(parsed["profile"]["store-fake-ip"], false);
        assert_eq!(parsed["profile"]["store-selected"], false);
        assert_eq!(parsed["proxy-groups"][0]["lazy"], true);
        assert_eq!(parsed["proxy-groups"][0]["interval"], 600);
        assert_eq!(parsed["proxy-providers"]["sub"]["interval"], 21600);
        assert_eq!(
            parsed["proxy-providers"]["sub"]["health-check"]["lazy"],
            true
        );
        assert_eq!(
            parsed["proxy-providers"]["sub"]["health-check"]["interval"],
            600
        );
        assert_eq!(parsed["rule-providers"]["ads"]["interval"], 21600);
        assert!(parsed["dns"].get("listen").is_none());
        assert_eq!(parsed["dns"]["ipv6"], false);
        assert_eq!(parsed["sniffer"]["enable"], true);
    }

    #[test]
    fn mobile_power_save_respects_custom_auto_interval_and_candidate_cap() {
        let yaml = r#"
proxies:
  - { name: N1, type: ss, server: 1.1.1.1, port: 443, cipher: aes-256-gcm, password: p }
  - { name: N2, type: ss, server: 1.1.1.2, port: 443, cipher: aes-256-gcm, password: p }
  - { name: N3, type: ss, server: 1.1.1.3, port: 443, cipher: aes-256-gcm, password: p }
proxy-groups:
  - name: Manual
    type: select
    proxies: [N1, N2, N3]
  - name: Auto
    type: url-test
    url: https://www.gstatic.com/generate_204
    interval: 300
    proxies: [Manual, DIRECT, N1, N2, N3]
rules:
  - MATCH,Auto
"#;
        let settings = json!({
            "kernel": {
                "mixedPort": 7895,
                "controllerPort": 9095,
                "controllerSecret": "abc",
                "mode": "rule",
                "logLevel": "warning",
                "mobilePowerSave": true,
                "mobileAutoTestIntervalSec": 1800,
                "mobileAutoTestMaxNodes": 2,
                "tun": { "enable": false }
            }
        });
        let rendered = ActiveConfigBuilder::from_settings(settings)
            .render(yaml)
            .expect("render mobile config");
        let parsed: Json = serde_yaml::from_str(&rendered).expect("parse rendered yaml");
        assert_eq!(parsed["proxy-groups"][1]["lazy"], true);
        assert_eq!(parsed["proxy-groups"][1]["interval"], 1800);
        assert_eq!(
            parsed["proxy-groups"][1]["proxies"],
            json!(["Manual", "DIRECT", "N1", "N2"])
        );
    }
}
