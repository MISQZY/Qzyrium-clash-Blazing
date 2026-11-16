use anyhow::{bail, Context, Result};
use serde_yaml::Value;
use serde_json::{json, Value as Json};
use std::fs;
use std::path::Path;

#[derive(Clone)]
pub struct ActiveConfigBuilder {
    settings: Json,
    rules: Vec<crate::profile::CustomRuleItem>,
}

impl ActiveConfigBuilder {
    pub fn new(mixed_port: u16, controller_port: u16, secret: Option<String>, tun_enabled: bool) -> Self {
        Self::from_settings(json!({ "kernel": {
            "mixedPort": mixed_port, "controllerPort": controller_port,
            "controllerSecret": secret.unwrap_or_default(), "mode": "rule", "logLevel": "info",
            "allowLan": false, "tun": { "enable": tun_enabled, "stack": "mixed", "autoRoute": true, "strictRoute": false }
        }}))
    }

    pub fn from_settings(settings: Json) -> Self {
        Self { settings, rules: Vec::new() }
    }

    pub fn with_rules(mut self, rules: Vec<crate::profile::CustomRuleItem>) -> Self {
        self.rules = rules;
        self
    }

    fn parse_profile(profile_yaml: &str) -> Result<Json> {
        if profile_yaml.trim().is_empty() {
            return Ok(json!({ "proxies": [], "proxy-groups": [{ "name": "PROXY", "type": "select", "proxies": ["DIRECT"] }], "rules": ["MATCH,DIRECT"] }));
        }
        let doc: Json = serde_yaml::from_str(profile_yaml).context("Invalid profile YAML")?;
        if !doc.is_object() { bail!("Profile YAML must be a mapping"); }
        Ok(doc)
    }

    pub fn effective_values(&self, profile_yaml: &str) -> Result<Json> {
        let profile = Self::parse_profile(profile_yaml)?;
        let kernel = &self.settings["kernel"];
        let mut ports = serde_json::Map::new();
        let mut listeners = std::collections::HashSet::new();
        let controller = kernel["controllerPort"].as_u64().filter(|p| (1..=65535).contains(p))
            .context("Invalid controller port")?;
        listeners.insert(controller);
        for key in ["mixed-port", "port", "socks-port"] {
            let custom = if key == "mixed-port" { kernel["inheritMixedPort"] != true } else { kernel["options"].get(key).is_some() };
            let (value, source) = if custom {
                (if key == "mixed-port" { kernel["mixedPort"].clone() } else { kernel["options"][key].clone() }, "override")
            } else if let Some(value) = profile.get(key) {
                (value.clone(), "profile")
            } else {
                (if key == "mixed-port" { kernel["mixedPort"].clone() } else { json!(0) }, "default")
            };
            let port = value.as_u64().filter(|p| *p <= 65535 && (key != "mixed-port" || *p > 0))
                .with_context(|| format!("Invalid {}", key))?;
            if port > 0 && !listeners.insert(port) { bail!("Effective listening ports must be unique"); }
            ports.insert(key.into(), json!({ "value": port, "source": source }));
        }
        let (level, source) = if kernel["inheritLogLevel"] != true { (kernel["logLevel"].clone(), "override") }
            else if let Some(level) = profile.get("log-level") { (level.clone(), "profile") }
            else { (kernel["logLevel"].clone(), "default") };
        if !["debug", "info", "warning", "error", "silent"].contains(&level.as_str().unwrap_or_default()) {
            bail!("Invalid profile log level");
        }
        Ok(json!({ "ports": ports, "logLevel": { "value": level, "source": source } }))
    }

    pub fn render(&self, profile_yaml: &str) -> Result<String> {
        self.render_with_rule_ids(profile_yaml).map(|(config, _)| config)
    }

    pub fn render_with_rule_ids(&self, profile_yaml: &str) -> Result<(String, Vec<Option<String>>)> {
        let mut doc = Self::parse_profile(profile_yaml)?;
        let effective = self.effective_values(profile_yaml)?;
        let kernel = &self.settings["kernel"];
        merge_object(&mut doc, &kernel["options"]);
        if let Some(resources) = kernel["resources"].as_object() {
            for (key, value) in resources {
                if value.is_object() { merge_object(&mut doc[key], value); }
                else { doc[key] = value.clone(); }
            }
        }
        for block in ["dns", "sniffer"] {
            if kernel[block].is_object() { merge_object(&mut doc[block], &kernel[block]); }
        }
        for key in ["mixed-port", "port", "socks-port"] { doc[key] = effective["ports"][key]["value"].clone(); }
        doc["allow-lan"] = kernel["allowLan"].clone();
        doc["mode"] = kernel["mode"].clone();
        doc["log-level"] = effective["logLevel"]["value"].clone();
        doc["external-controller"] = json!(format!("127.0.0.1:{}", kernel["controllerPort"].as_u64().context("Invalid controller port")?));
        // Always override profile credentials, including an explicitly empty secret.
        doc["secret"] = kernel["controllerSecret"].clone();
        if kernel["tun"]["enable"] == true {
            if doc.get("ipv6").is_none() { doc["ipv6"] = json!(true); }
            if !doc["tun"].is_object() { doc["tun"] = json!({}); }
            merge_object(&mut doc["tun"], &kernel["tun"]["options"]);
            doc["tun"]["enable"] = json!(true);
            doc["tun"]["stack"] = kernel["tun"].get("stack").cloned().unwrap_or(json!("gvisor"));
            doc["tun"]["auto-route"] = kernel["tun"].get("autoRoute").cloned().unwrap_or(json!(true));
            doc["tun"]["strict-route"] = kernel["tun"].get("strictRoute").cloned().unwrap_or(json!(false));
            if doc["tun"].get("auto-detect-interface").is_none() { doc["tun"]["auto-detect-interface"] = json!(true); }
            doc["tun"]["dns-hijack"] = kernel["tun"]["dnsHijack"].as_array().filter(|a| !a.is_empty()).cloned()
                .map(Json::Array).unwrap_or(json!(["any:53", "tcp://any:53"]));
            if cfg!(target_os = "linux") && doc["tun"].get("device").is_none() { doc["tun"]["device"] = json!("Qzyrium"); }
            if doc["dns"]["enable"] != true {
                let current = doc["dns"].clone();
                doc["dns"] = json!({
                    "enhanced-mode": "fake-ip", "fake-ip-range": "198.18.0.1/16",
                    "fake-ip-filter": ["*.lan", "localhost.ptlogin2.qq.com", "dns.msftncsi.com", "www.msftncsi.com", "msftncsi.com", "*.msftconnecttest.com", "*.msftncsi.com"],
                    "default-nameserver": ["77.88.8.8", "1.1.1.1", "8.8.8.8"],
                    "nameserver": ["https://dns.cloudflare.com/dns-query", "https://dns.google/dns-query", "77.88.8.8", "1.1.1.1"],
                    "proxy-server-nameserver": ["https://dns.cloudflare.com/dns-query", "77.88.8.8", "1.1.1.1"]
                });
                merge_object(&mut doc["dns"], &current);
                doc["dns"]["enable"] = json!(true);
            }
        } else if doc["tun"].is_object() { doc["tun"]["enable"] = json!(false); }
        else { doc.as_object_mut().unwrap().remove("tun"); }
        let rule_ids = crate::core::rules::apply_rule_overrides(&mut doc, &self.rules)?;
        let rendered = serde_yaml::to_string(&doc).context("Failed to serialize active YAML config")?;
        Ok((rendered, rule_ids))
    }

    pub fn build_and_write(&self, profile_yaml: &str, output_path: &Path) -> Result<()> {
        let rendered = self.render(profile_yaml)?;
        if let Some(parent) = output_path.parent() { fs::create_dir_all(parent)?; }
        let temp_path = output_path.with_extension(format!("tmp.{}", uuid::Uuid::new_v4()));
        let result = (|| {
            fs::write(&temp_path, rendered.as_bytes())?;
            fs::rename(&temp_path, output_path)
        })();
        if result.is_err() { let _ = fs::remove_file(&temp_path); }
        result.context("Failed to write active configuration")
    }

    pub async fn build_and_write_async(&self, profile_yaml: &str, output_path: &Path) -> Result<()> {
        let this = self.clone();
        let yaml = profile_yaml.to_string();
        let path = output_path.to_path_buf();
        tokio::task::spawn_blocking(move || this.build_and_write(&yaml, &path))
            .await
            .context("Blocking config write panicked")?
    }

    pub async fn effective_values_async(&self, profile_yaml: &str) -> Result<Json> {
        let this = self.clone();
        let yaml = profile_yaml.to_string();
        tokio::task::spawn_blocking(move || this.effective_values(&yaml))
            .await
            .context("Blocking config calculation panicked")?
    }
}

fn merge_object(target: &mut Json, patch: &Json) {
    if let Some(patch) = patch.as_object() {
        if !target.is_object() { *target = json!({}); }
        target.as_object_mut().unwrap().extend(patch.clone());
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

