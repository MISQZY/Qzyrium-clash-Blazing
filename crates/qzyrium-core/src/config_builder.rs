use anyhow::{bail, Context, Result};
use serde_json::{json, Value as Json};

pub struct ActiveConfigBuilder {
    settings: Json,
}

impl ActiveConfigBuilder {
    pub fn new(mixed_port: u16, controller_port: u16, secret: Option<String>, tun_enabled: bool) -> Self {
        Self {
            settings: json!({
                "kernel": {
                    "mixedPort": mixed_port,
                    "controllerPort": controller_port,
                    "controllerSecret": secret.unwrap_or_default(),
                    "mode": "rule",
                    "logLevel": "info",
                    "allowLan": false,
                    "tun": {
                        "enable": tun_enabled,
                        "stack": "mixed",
                        "autoRoute": true,
                        "strictRoute": false
                    }
                }
            }),
        }
    }

    pub fn from_settings(settings: Json) -> Self {
        Self { settings }
    }

    fn parse_profile(profile_yaml: &str) -> Result<Json> {
        if profile_yaml.trim().is_empty() {
            return Ok(json!({
                "proxies": [],
                "proxy-groups": [{ "name": "PROXY", "type": "select", "proxies": ["DIRECT"] }],
                "rules": ["MATCH,DIRECT"]
            }));
        }
        let doc: Json = serde_yaml::from_str(profile_yaml).context("Invalid profile YAML")?;
        if !doc.is_object() {
            bail!("Profile YAML must be a mapping");
        }
        Ok(doc)
    }

    pub fn render(&self, profile_yaml: &str) -> Result<String> {
        let mut doc = Self::parse_profile(profile_yaml)?;
        let kernel = &self.settings["kernel"];

        let mixed_port = kernel["mixedPort"].as_u64().unwrap_or(7895);
        let controller_port = kernel["controllerPort"].as_u64().unwrap_or(9095);
        let secret = kernel["controllerSecret"].as_str().unwrap_or("");
        let mode = kernel["mode"].as_str().unwrap_or("rule");
        let log_level = kernel["logLevel"].as_str().unwrap_or("info");

        doc["mixed-port"] = json!(mixed_port);
        doc["external-controller"] = json!(format!("127.0.0.1:{}", controller_port));
        doc["secret"] = json!(secret);
        doc["mode"] = json!(mode);
        doc["log-level"] = json!(log_level);
        doc["allow-lan"] = kernel["allowLan"].clone();

        if kernel["tun"]["enable"] == true {
            let tun_obj = json!({
                "enable": true,
                "stack": kernel["tun"]["stack"].as_str().unwrap_or("mixed"),
                "auto-route": kernel["tun"]["autoRoute"].as_bool().unwrap_or(true),
                "strict-route": kernel["tun"]["strictRoute"].as_bool().unwrap_or(false),
                "dns-hijack": ["any:53"]
            });
            doc["tun"] = tun_obj;
            doc["dns"] = json!({
                "enable": true,
                "enhanced-mode": "fake-ip",
                "fake-ip-range": "198.18.0.1/16",
                "nameserver": ["1.1.1.1", "8.8.8.8"]
            });
        }

        let rendered = serde_yaml::to_string(&doc)?;
        Ok(rendered)
    }
}
