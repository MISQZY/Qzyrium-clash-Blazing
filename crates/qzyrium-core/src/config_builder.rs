use crate::models::{CustomRuleItem, EffectiveCoreSummary};
use crate::rule_editor::resolve_effective_rules;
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
                    "ipv6": false,
                    "inheritMixedPort": false,
                    "inheritLogLevel": false,
                    "tun": {
                        "enable": tun_enabled,
                        "stack": "gvisor",
                        "autoRoute": true,
                        "strictRoute": true,
                        "dnsHijack": ["any:53", "tcp://any:53"],
                        "resilientDns": false,
                        "fallbackDns": ["77.88.8.8"],
                        "ipv6": false,
                        "mtu": 9000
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
            bail!("Profile YAML is empty");
        }
        let doc: Json = serde_yaml::from_str(profile_yaml).context("Invalid profile YAML")?;
        if !doc.is_object() {
            bail!("Profile YAML must be a mapping");
        }
        Ok(doc)
    }

    pub fn resolve_effective_core(&self, profile_yaml: &str) -> EffectiveCoreSummary {
        let header = crate::geo::parse_profile_header_fast(profile_yaml);
        self.resolve_effective_core_from_header(header.mixed_port, header.log_level.as_deref())
    }

    pub fn resolve_effective_core_from_header(
        &self,
        profile_mixed: Option<u16>,
        profile_log: Option<&str>,
    ) -> EffectiveCoreSummary {
        let kernel = &self.settings["kernel"];

        let inherit_mixed = kernel["inheritMixedPort"].as_bool().unwrap_or(false);
        let configured_mixed = kernel["mixedPort"].as_u64().unwrap_or(7895) as u16;

        let (mixed_port, mixed_port_source) = if inherit_mixed {
            if let Some(p) = profile_mixed {
                (p, "profile".to_string())
            } else {
                (configured_mixed, "default".to_string())
            }
        } else {
            (configured_mixed, "override".to_string())
        };

        let inherit_log = kernel["inheritLogLevel"].as_bool().unwrap_or(false);
        let configured_log = kernel["logLevel"].as_str().unwrap_or("info").to_string();

        let (log_level, log_level_source) = if inherit_log {
            if let Some(l) = profile_log {
                (l.to_string(), "profile".to_string())
            } else {
                (configured_log, "default".to_string())
            }
        } else {
            (configured_log, "override".to_string())
        };

        EffectiveCoreSummary {
            mixed_port,
            mixed_port_source,
            controller_port: kernel["controllerPort"].as_u64().unwrap_or(9095) as u16,
            log_level,
            log_level_source,
            mode: kernel["mode"].as_str().unwrap_or("rule").to_string(),
            tun_enabled: kernel["tun"]["enable"].as_bool().unwrap_or(false),
            allow_lan: kernel["allowLan"].as_bool().unwrap_or(false),
        }
    }

    pub fn render(&self, profile_yaml: &str) -> Result<String> {
        self.render_with_rules(profile_yaml, &[])
    }

    pub fn render_with_rules(&self, profile_yaml: &str, custom_rules: &[CustomRuleItem]) -> Result<String> {
        let mut doc = Self::parse_profile(profile_yaml)?;
        let kernel = &self.settings["kernel"];
        let effective = self.resolve_effective_core(profile_yaml);

        // Apply extra kernel.options first so explicit managed fields take precedence
        if let Some(opts) = kernel.get("options").and_then(|v| v.as_object()) {
            if let Some(doc_map) = doc.as_object_mut() {
                for (k, v) in opts {
                    if !v.is_null() {
                        doc_map.insert(k.clone(), v.clone());
                    }
                }
            }
        }

        let controller_port = effective.controller_port;
        let secret = kernel["controllerSecret"].as_str().unwrap_or("");
        let mode = effective.mode.as_str();
        let allow_lan = effective.allow_lan;
        let ipv6 = kernel["ipv6"].as_bool().unwrap_or(false);

        doc["mixed-port"] = json!(effective.mixed_port);
        doc["external-controller"] = json!(format!("127.0.0.1:{}", controller_port));
        doc["secret"] = json!(secret);
        doc["mode"] = json!(mode);
        doc["log-level"] = json!(effective.log_level);
        doc["allow-lan"] = json!(allow_lan);
        doc["ipv6"] = json!(ipv6);

        if doc.get("find-process-mode").is_none() {
            doc["find-process-mode"] = json!("strict");
        }

        // Apply custom rules non-destructively
        if !custom_rules.is_empty() {
            let base_rules: Vec<String> = doc
                .get("rules")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default();
            let merged = resolve_effective_rules(&base_rules, custom_rules);
            doc["rules"] = json!(merged);
        }

        // Mirror rule-providers GitHub URLs if enabled
        let mirror = kernel["coreDownloadMirror"].as_str().unwrap_or("").trim();
        let mirror_rule_providers = kernel["mirrorRuleProviders"].as_bool().unwrap_or(false);
        if mirror_rule_providers && !mirror.is_empty() {
            let mirror_prefix = format!("{}/", mirror.trim_end_matches('/'));
            if let Some(providers) = doc.get_mut("rule-providers").and_then(|v| v.as_object_mut()) {
                for (_name, provider) in providers.iter_mut() {
                    if let Some(url) = provider.get("url").and_then(|u| u.as_str()) {
                        if (url.starts_with("https://raw.githubusercontent.com/")
                            || url.starts_with("https://github.com/"))
                            && !url.starts_with(&mirror_prefix)
                        {
                            provider["url"] = json!(format!("{}{}", mirror_prefix, url));
                        }
                    }
                }
            }
        }

        // Apply Resources section override if present
        if let Some(res_obj) = kernel.get("resources").and_then(|v| v.as_object()) {
            if let Some(doc_map) = doc.as_object_mut() {
                for (k, v) in res_obj {
                    if !v.is_null() {
                        doc_map.insert(k.clone(), v.clone());
                    }
                }
            }
        }

        // Apply Sniffer section override if present
        if let Some(sniffer_obj) = kernel.get("sniffer").and_then(|v| v.as_object()) {
            doc["sniffer"] = Json::Object(sniffer_obj.clone());
        }

        // Apply DNS section override if present
        let has_dns_override = kernel.get("dns").and_then(|v| v.as_object()).is_some();
        if let Some(dns_obj) = kernel.get("dns").and_then(|v| v.as_object()) {
            let mut normalized = dns_obj.clone();
            if let Some(em) = normalized.remove("enhancedMode") {
                normalized.entry("enhanced-mode".to_string()).or_insert(em);
            }
            doc["dns"] = Json::Object(normalized);
        }

        // Apply TUN configuration
        let tun = &kernel["tun"];
        let tun_enable = tun["enable"].as_bool().unwrap_or(false);
        if tun_enable {
            let mut dns_hijack: Vec<String> = tun
                .get("dnsHijack")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(String::from))
                        .collect()
                })
                .filter(|v: &Vec<String>| !v.is_empty())
                .unwrap_or_else(|| vec!["any:53".to_string(), "tcp://any:53".to_string()]);
            if !dns_hijack.iter().any(|s| s == "tcp://any:53") {
                dns_hijack.push("tcp://any:53".to_string());
            }

            let mut tun_map = serde_json::Map::new();
            // Merge advanced tun.options first
            if let Some(opts) = tun.get("options").and_then(|v| v.as_object()) {
                for (k, v) in opts {
                    if !v.is_null() {
                        tun_map.insert(k.clone(), v.clone());
                    }
                }
            }
            tun_map.insert("enable".to_string(), json!(true));
            tun_map.insert(
                "stack".to_string(),
                json!(tun["stack"].as_str().unwrap_or("gvisor")),
            );
            tun_map.insert(
                "auto-route".to_string(),
                json!(tun["autoRoute"].as_bool().unwrap_or(true)),
            );
            tun_map.insert(
                "strict-route".to_string(),
                json!(tun["strictRoute"].as_bool().unwrap_or(true)),
            );
            tun_map
                .entry("auto-detect-interface".to_string())
                .or_insert_with(|| json!(true));
            tun_map.insert("dns-hijack".to_string(), json!(dns_hijack));
            if let Some(mtu) = tun.get("mtu").and_then(|v| v.as_u64()) {
                if mtu >= 1280 {
                    tun_map.insert("mtu".to_string(), json!(mtu));
                }
            }
            if let Some(tun_ipv6) = tun.get("ipv6").and_then(|v| v.as_bool()) {
                if !tun_ipv6 {
                    tun_map.insert("inet6-address".to_string(), json!([]));
                }
            }
            doc["tun"] = Json::Object(tun_map);

            // Ensure DNS is enabled for TUN if neither override nor profile enables it
            let profile_dns_enabled = doc
                .get("dns")
                .and_then(|d| d.get("enable"))
                .and_then(|e| e.as_bool())
                .unwrap_or(false);
            if !has_dns_override && !profile_dns_enabled {
                doc["dns"] = json!({
                    "enable": true,
                    "enhanced-mode": "fake-ip",
                    "fake-ip-range": "198.18.0.1/16",
                    "default-nameserver": ["1.1.1.1", "8.8.8.8"],
                    "nameserver": ["https://cloudflare-dns.com/dns-query", "https://dns.google/dns-query"]
                });
            }

            // Resilient DNS fallback injection
            if tun["resilientDns"].as_bool().unwrap_or(false) {
                let fallbacks: Vec<String> = tun
                    .get("fallbackDns")
                    .and_then(|v| v.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|v| v.as_str().map(|s| s.trim().to_string()))
                            .filter(|s| !s.is_empty())
                            .collect()
                    })
                    .filter(|v: &Vec<String>| !v.is_empty())
                    .unwrap_or_else(|| vec!["77.88.8.8".to_string()]);
                if let Some(dns_map) = doc.get_mut("dns").and_then(|v| v.as_object_mut()) {
                    let ns = dns_map
                        .entry("nameserver".to_string())
                        .or_insert_with(|| json!([]));
                    if let Some(arr) = ns.as_array_mut() {
                        for fb in &fallbacks {
                            if !arr.iter().any(|x| x.as_str() == Some(fb.as_str())) {
                                arr.push(json!(fb));
                            }
                        }
                    }
                    let def_ns = dns_map
                        .entry("default-nameserver".to_string())
                        .or_insert_with(|| json!([]));
                    if let Some(arr) = def_ns.as_array_mut() {
                        for fb in &fallbacks {
                            if !arr.iter().any(|x| x.as_str() == Some(fb.as_str())) {
                                arr.push(json!(fb));
                            }
                        }
                    }
                }
            }

            // Ensure sniffer is active in TUN mode if user hasn't explicitly disabled it
            if doc.get("sniffer").is_none() {
                doc["sniffer"] = json!({
                    "enable": true,
                    "parse-pure-ip": true,
                    "override-destination": true,
                    "sniff": {
                        "HTTP": { "ports": [80, "8080-8880"], "override-destination": true },
                        "TLS": { "ports": [443, 8443] },
                        "QUIC": { "ports": [443, 8443] }
                    }
                });
            }
        } else {
            doc["tun"] = json!({ "enable": false });
        }

        let rendered = serde_yaml::to_string(&doc)?;
        Ok(rendered)
    }
}
