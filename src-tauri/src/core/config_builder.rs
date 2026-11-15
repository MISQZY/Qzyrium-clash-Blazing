use anyhow::{Context, Result};
use serde_yaml::{Mapping, Value};
use std::fs;
use std::path::Path;

pub struct ActiveConfigBuilder {
    mixed_port: u16,
    controller_port: u16,
    secret: Option<String>,
    tun_enabled: bool,
}

impl ActiveConfigBuilder {
    pub fn new(mixed_port: u16, controller_port: u16, secret: Option<String>, tun_enabled: bool) -> Self {
        Self {
            mixed_port,
            controller_port,
            secret,
            tun_enabled,
        }
    }

    pub fn build_and_write(&self, profile_yaml: &str, output_path: &Path) -> Result<()> {
        let mut doc: Value = serde_yaml::from_str(profile_yaml)
            .unwrap_or_else(|_| Value::Mapping(Mapping::new()));

        let map = match doc {
            Value::Mapping(ref mut m) => m,
            _ => {
                doc = Value::Mapping(Mapping::new());
                match doc {
                    Value::Mapping(ref mut m) => m,
                    _ => unreachable!(),
                }
            }
        };

        // Inject core controller and networking ports
        map.insert(
            Value::String("mixed-port".to_string()),
            Value::Number(self.mixed_port.into()),
        );
        map.insert(
            Value::String("external-controller".to_string()),
            Value::String(format!("127.0.0.1:{}", self.controller_port)),
        );

        if let Some(ref sec) = self.secret {
            map.insert(
                Value::String("secret".to_string()),
                Value::String(sec.clone()),
            );
        }

        // Configure TUN interface and Fake-IP DNS
        if self.tun_enabled {
            let mut tun_map = Mapping::new();
            tun_map.insert(Value::String("enable".to_string()), Value::Bool(true));
            tun_map.insert(Value::String("stack".to_string()), Value::String("mixed".to_string()));
            tun_map.insert(Value::String("auto-route".to_string()), Value::Bool(true));
            tun_map.insert(Value::String("auto-detect-interface".to_string()), Value::Bool(true));
            tun_map.insert(Value::String("strict-route".to_string()), Value::Bool(false));
            map.insert(Value::String("tun".to_string()), Value::Mapping(tun_map));

            let mut dns_map = Mapping::new();
            dns_map.insert(Value::String("enable".to_string()), Value::Bool(true));
            dns_map.insert(Value::String("enhanced-mode".to_string()), Value::String("fake-ip".to_string()));
            dns_map.insert(Value::String("fake-ip-range".to_string()), Value::String("198.18.0.1/16".to_string()));
            dns_map.insert(
                Value::String("nameserver".to_string()),
                Value::Sequence(vec![
                    Value::String("https://dns.cloudflare.com/dns-query".to_string()),
                    Value::String("https://dns.google/dns-query".to_string()),
                    Value::String("77.88.8.8".to_string()),
                    Value::String("1.1.1.1".to_string()),
                ]),
            );
            map.insert(Value::String("dns".to_string()), Value::Mapping(dns_map));
        } else {
            let mut tun_map = Mapping::new();
            tun_map.insert(Value::String("enable".to_string()), Value::Bool(false));
            map.insert(Value::String("tun".to_string()), Value::Mapping(tun_map));
        }

        let rendered = serde_yaml::to_string(&doc).context("Failed to serialize active YAML config")?;

        // Atomic write: write to temp file then rename
        if let Some(parent) = output_path.parent() {
            fs::create_dir_all(parent)?;
        }

        let temp_path = output_path.with_extension(format!("tmp.{}", uuid::Uuid::new_v4()));
        fs::write(&temp_path, rendered.as_bytes())?;
        fs::rename(&temp_path, output_path)?;

        Ok(())
    }
}

pub fn parse_offline_proxies(profile_yaml: &str) -> serde_json::Value {
    let doc: Result<Value, _> = serde_yaml::from_str(profile_yaml);
    let mut result_map = serde_json::Map::new();

    if let Ok(Value::Mapping(map)) = doc {
        if let Some(Value::Sequence(proxies)) = map.get(&Value::String("proxies".to_string())) {
            for item in proxies {
                if let Value::Mapping(p) = item {
                    let name = p.get(&Value::String("name".to_string()))
                        .and_then(|v| v.as_str())
                        .unwrap_or_default();
                    let p_type = p.get(&Value::String("type".to_string()))
                        .and_then(|v| v.as_str())
                        .unwrap_or("SS")
                        .to_uppercase();
                    if !name.is_empty() {
                        result_map.insert(
                            name.to_string(),
                            serde_json::json!({
                                "name": name,
                                "type": p_type,
                                "udp": true,
                                "history": []
                            }),
                        );
                    }
                }
            }
        }

        for built_in in &["DIRECT", "REJECT", "GLOBAL"] {
            result_map.insert(
                built_in.to_string(),
                serde_json::json!({
                    "name": built_in,
                    "type": built_in,
                    "udp": true,
                    "history": []
                }),
            );
        }

        if let Some(Value::Sequence(groups)) = map.get(&Value::String("proxy-groups".to_string())) {
            for item in groups {
                if let Value::Mapping(g) = item {
                    let name = g.get(&Value::String("name".to_string()))
                        .and_then(|v| v.as_str())
                        .unwrap_or_default();
                    let g_type = g.get(&Value::String("type".to_string()))
                        .and_then(|v| v.as_str())
                        .unwrap_or("select");
                    let mut all_nodes = Vec::new();
                    if let Some(Value::Sequence(all)) = g.get(&Value::String("proxies".to_string())) {
                        for node in all {
                            if let Some(n) = node.as_str() {
                                all_nodes.push(serde_json::Value::String(n.to_string()));
                            }
                        }
                    }
                    let now = all_nodes.first().cloned().unwrap_or(serde_json::Value::String("DIRECT".to_string()));
                    if !name.is_empty() {
                        result_map.insert(
                            name.to_string(),
                            serde_json::json!({
                                "name": name,
                                "type": g_type,
                                "all": all_nodes,
                                "now": now,
                                "history": []
                            }),
                        );
                    }
                }
            }
        }
    }

    serde_json::Value::Object(result_map)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn test_build_active_config_overrides_ports() {
        let dir = tempdir().unwrap();
        let target_file = dir.path().join("active.yaml");

        let builder = ActiveConfigBuilder::new(7895, 9095, Some("mysecret".to_string()), true);
        let sample_profile = r#"
port: 7890
socks-port: 7891
mode: rule
log-level: info
proxies: []
"#;

        builder.build_and_write(sample_profile, &target_file).expect("write active config");

        let content = fs::read_to_string(&target_file).expect("read active config");
        let parsed: Value = serde_yaml::from_str(&content).expect("parse active yaml");

        assert_eq!(parsed["mixed-port"], Value::Number(7895.into()));
        assert_eq!(parsed["external-controller"], Value::String("127.0.0.1:9095".to_string()));
        assert_eq!(parsed["secret"], Value::String("mysecret".to_string()));
        assert_eq!(parsed["tun"]["enable"], Value::Bool(true));
        assert_eq!(parsed["tun"]["stack"], Value::String("mixed".to_string()));
    }
}

