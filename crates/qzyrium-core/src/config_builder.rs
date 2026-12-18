use crate::models::{CustomRuleItem, EffectiveCoreSummary};
use crate::rule_editor::resolve_effective_rules_with_ids;
use anyhow::{bail, Context, Result};
use serde_json::{json, Value as Json};

const UNTRUSTED_PROFILE_STRIP_KEYS: &[&str] = &[
    "external-controller",
    "external-controller-tls",
    "external-controller-unix",
    "external-controller-pipe",
    "external-controller-cors",
    "external-ui",
    "external-ui-url",
    "external-ui-name",
    "secret",
    "bind-address",
    "listeners",
    "tunnels",
    "authentication",
    "port",
    "socks-port",
    "redir-port",
    "tproxy-port",
];

const BLOCKED_KERNEL_OPTION_KEYS: &[&str] = &[
    "external-controller",
    "external-controller-tls",
    "external-controller-unix",
    "external-controller-pipe",
    "external-controller-cors",
    "external-ui",
    "external-ui-url",
    "external-ui-name",
    "secret",
    "bind-address",
    "listeners",
    "tunnels",
];

const ALLOWED_KERNEL_RESOURCE_KEYS: &[&str] = &[
    "geodata-mode",
    "geodata-loader",
    "geo-auto-update",
    "geo-update-interval",
    "geox-url",
    "proxy-providers",
    "rule-providers",
];

/// Parse YAML into `serde_json::Value` after stripping UTF-8 BOM, expanding YAML
/// merge keys (`<<: *anchor`), and converting non-string mapping keys to strings.
pub fn parse_yaml_to_json(raw: &str) -> Result<Json> {
    let cleaned = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let mut doc: serde_yaml::Value = serde_yaml::from_str(cleaned)?;
    doc.apply_merge()?;
    Ok(yaml_value_to_json(doc))
}

fn yaml_key_to_string(key: serde_yaml::Value) -> String {
    match key {
        serde_yaml::Value::String(s) => s,
        serde_yaml::Value::Bool(b) => b.to_string(),
        serde_yaml::Value::Number(n) => n.to_string(),
        serde_yaml::Value::Null => "null".to_string(),
        serde_yaml::Value::Tagged(tagged) => yaml_key_to_string(tagged.value),
        other => serde_yaml::to_string(&other)
            .unwrap_or_default()
            .trim()
            .to_string(),
    }
}

fn yaml_value_to_json(val: serde_yaml::Value) -> Json {
    match val {
        serde_yaml::Value::Null => Json::Null,
        serde_yaml::Value::Bool(b) => Json::Bool(b),
        serde_yaml::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Json::Number(i.into())
            } else if let Some(u) = n.as_u64() {
                Json::Number(u.into())
            } else if let Some(f) = n.as_f64() {
                serde_json::Number::from_f64(f)
                    .map(Json::Number)
                    .unwrap_or(Json::Null)
            } else {
                Json::Null
            }
        }
        serde_yaml::Value::String(s) => Json::String(s),
        serde_yaml::Value::Sequence(seq) => {
            Json::Array(seq.into_iter().map(yaml_value_to_json).collect())
        }
        serde_yaml::Value::Mapping(map) => {
            let mut obj = serde_json::Map::with_capacity(map.len());
            for (k, v) in map {
                obj.insert(yaml_key_to_string(k), yaml_value_to_json(v));
            }
            Json::Object(obj)
        }
        serde_yaml::Value::Tagged(tagged) => yaml_value_to_json(tagged.value),
    }
}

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
        let cleaned = profile_yaml.strip_prefix('\u{feff}').unwrap_or(profile_yaml);
        if cleaned.trim().is_empty() {
            bail!("Profile YAML is empty");
        }
        let doc = parse_yaml_to_json(cleaned).context("Invalid profile YAML")?;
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
        let configured_mixed = kernel["mixedPort"]
            .as_u64()
            .and_then(|p| u16::try_from(p).ok())
            .filter(|&p| p > 0)
            .unwrap_or(7895);

        let (mixed_port, mixed_port_source) = if inherit_mixed {
            if let Some(p) = profile_mixed.filter(|&p| p > 0) {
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
            controller_port: kernel["controllerPort"]
                .as_u64()
                .and_then(|p| u16::try_from(p).ok())
                .filter(|&p| p > 0)
                .unwrap_or(9095),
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
        self.render_with_rules_and_effective(profile_yaml, custom_rules)
            .map(|(rendered, _)| rendered)
    }

    pub fn render_with_rules_and_effective(
        &self,
        profile_yaml: &str,
        custom_rules: &[CustomRuleItem],
    ) -> Result<(String, EffectiveCoreSummary)> {
        let (rendered, effective, _) = self.render_internal(profile_yaml, custom_rules)?;
        Ok((rendered, effective))
    }

    pub fn render_with_rule_ids(
        &self,
        profile_yaml: &str,
        custom_rules: &[CustomRuleItem],
    ) -> Result<(String, Vec<Option<String>>)> {
        let (rendered, _, rule_ids) = self.render_internal(profile_yaml, custom_rules)?;
        Ok((rendered, rule_ids))
    }

    fn render_internal(
        &self,
        profile_yaml: &str,
        custom_rules: &[CustomRuleItem],
    ) -> Result<(String, EffectiveCoreSummary, Vec<Option<String>>)> {
        let mut doc = Self::parse_profile(profile_yaml)?;
        let kernel = &self.settings["kernel"];
        let profile_mixed = doc
            .get("mixed-port")
            .and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok())))
            .and_then(|p| u16::try_from(p).ok())
            .filter(|&p| p > 0);
        let profile_log = doc.get("log-level").and_then(|v| v.as_str());
        let effective = self.resolve_effective_core_from_header(profile_mixed, profile_log);
        if effective.mixed_port == 0 || effective.controller_port == 0 {
            bail!("Invalid mixed-port or controller-port (must be 1..=65535)");
        }
        if effective.mixed_port == effective.controller_port {
            bail!(
                "Port collision: mixed-port and controller-port cannot both be {}",
                effective.mixed_port
            );
        }

        // Strip untrusted control, UI, listener, and conflicting port directives from remote profile YAML
        if let Some(doc_map) = doc.as_object_mut() {
            for key in UNTRUSTED_PROFILE_STRIP_KEYS {
                doc_map.remove(*key);
            }
        }

        // Apply extra kernel.options first so explicit managed fields take precedence
        let options_ipv6 = kernel
            .get("options")
            .and_then(|v| v.get("ipv6"))
            .and_then(|v| v.as_bool());
        if let Some(opts) = kernel.get("options").and_then(|v| v.as_object()) {
            if let Some(doc_map) = doc.as_object_mut() {
                for (k, v) in opts {
                    if !v.is_null() && !BLOCKED_KERNEL_OPTION_KEYS.contains(&k.as_str()) {
                        doc_map.insert(k.clone(), v.clone());
                    }
                }
            }
        }

        let controller_port = effective.controller_port;
        let secret = kernel["controllerSecret"].as_str().unwrap_or("");
        let mode = effective.mode.as_str();
        let allow_lan = effective.allow_lan;
        let tun = &kernel["tun"];
        let tun_enable = tun["enable"].as_bool().unwrap_or(false);
        let tun_ipv6 = tun["ipv6"].as_bool().unwrap_or(false);
        let ipv6 = if tun_enable && tun_ipv6 {
            true
        } else if let Some(opt_v6) = options_ipv6 {
            opt_v6
        } else {
            kernel["ipv6"].as_bool().unwrap_or(false)
        };

        doc["mixed-port"] = json!(effective.mixed_port);
        doc["external-controller"] = json!(format!("127.0.0.1:{}", controller_port));
        doc["secret"] = json!(secret);
        doc["mode"] = json!(mode);
        doc["log-level"] = json!(effective.log_level);
        doc["allow-lan"] = json!(allow_lan);
        doc["ipv6"] = json!(ipv6);

        let mobile_power_save = kernel["mobilePowerSave"].as_bool().unwrap_or(false);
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
            // HevTunBridge mapdns already handles Fake-IP in RAM on Android; avoid flash disk
            // writes on every DNS lookup by disabling Mihomo's cache.db fake-ip persistence.
            let profile_map = doc
                .as_object_mut()
                .and_then(|m| {
                    m.entry("profile".to_string())
                        .or_insert_with(|| json!({}))
                        .as_object_mut()
                });
            if let Some(prof) = profile_map {
                prof.insert("store-fake-ip".to_string(), json!(false));
            }
            // Enforce lazy health-checks and >= 600s interval on auto-testing groups/providers
            // so Mihomo never wakes the cellular radio every 60-300s while idle in Doze.
            if let Some(groups) = doc.get_mut("proxy-groups").and_then(|v| v.as_array_mut()) {
                for g in groups {
                    let Some(obj) = g.as_object_mut() else { continue };
                    let gtype = obj
                        .get("type")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    if matches!(gtype.as_str(), "url-test" | "fallback" | "load-balance") {
                        obj.insert("lazy".to_string(), json!(true));
                        let interval = obj
                            .get("interval")
                            .and_then(|v| v.as_u64())
                            .unwrap_or(300);
                        if interval < 600 {
                            obj.insert("interval".to_string(), json!(600));
                        }
                    }
                }
            }
            if let Some(providers) = doc.get_mut("proxy-providers").and_then(|v| v.as_object_mut()) {
                for (_name, prov) in providers.iter_mut() {
                    if let Some(obj) = prov.as_object_mut() {
                        if let Some(interval) = obj.get("interval").and_then(|v| v.as_u64()) {
                            if interval > 0 && interval < 21600 {
                                obj.insert("interval".to_string(), json!(21600));
                            }
                        }
                        if let Some(hc) = obj.get_mut("health-check").and_then(|v| v.as_object_mut()) {
                            hc.insert("lazy".to_string(), json!(true));
                            if let Some(interval) = hc.get("interval").and_then(|v| v.as_u64()) {
                                if interval > 0 && interval < 600 {
                                    hc.insert("interval".to_string(), json!(600));
                                }
                            }
                        }
                    }
                }
            }
            if let Some(rule_providers) = doc.get_mut("rule-providers").and_then(|v| v.as_object_mut()) {
                for (_name, prov) in rule_providers.iter_mut() {
                    if let Some(obj) = prov.as_object_mut() {
                        if let Some(interval) = obj.get("interval").and_then(|v| v.as_u64()) {
                            if interval > 0 && interval < 21600 {
                                obj.insert("interval".to_string(), json!(21600));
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
        if self.settings["general"]["lowMemoryMode"]
            .as_bool()
            .unwrap_or(false)
            && doc.get("geodata-mode").is_none()
        {
            doc["geodata-mode"] = json!(false);
        }

        // Apply custom rules non-destructively and preserve per-index custom rule ID attribution
        let base_rules: Vec<String> = doc
            .get("rules")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        let rule_ids = if !custom_rules.is_empty() {
            let (merged, ids) = resolve_effective_rules_with_ids(&base_rules, custom_rules);
            doc["rules"] = json!(merged);
            ids
        } else {
            vec![None; base_rules.len()]
        };

        // Apply Resources section override if present (strict allowlist so security fields cannot be overridden)
        if let Some(res_obj) = kernel.get("resources").and_then(|v| v.as_object()) {
            if let Some(doc_map) = doc.as_object_mut() {
                for (k, v) in res_obj {
                    if !v.is_null() && ALLOWED_KERNEL_RESOURCE_KEYS.contains(&k.as_str()) {
                        doc_map.insert(k.clone(), v.clone());
                    }
                }
            }
        }

        // Mirror rule-providers, proxy-providers, and geox-url GitHub URLs if enabled
        let mirror_rule_providers = kernel["mirrorRuleProviders"].as_bool().unwrap_or(false);
        if mirror_rule_providers {
            let raw_mirror = kernel["coreDownloadMirror"].as_str().unwrap_or("").trim();
            let mirror = if raw_mirror.is_empty() {
                "https://ghfast.top"
            } else {
                raw_mirror
            };
            let mirror_prefix = format!("{}/", mirror.trim_end_matches('/'));
            for section in ["rule-providers", "proxy-providers"] {
                if let Some(providers) = doc.get_mut(section).and_then(|v| v.as_object_mut()) {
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
            if let Some(geox) = doc.get_mut("geox-url").and_then(|v| v.as_object_mut()) {
                for (_key, val) in geox.iter_mut() {
                    if let Some(url) = val.as_str() {
                        if (url.starts_with("https://raw.githubusercontent.com/")
                            || url.starts_with("https://github.com/"))
                            && !url.starts_with(&mirror_prefix)
                        {
                            *val = json!(format!("{}{}", mirror_prefix, url));
                        }
                    }
                }
            }
        }

        // Apply Sniffer section override if present (merging over profile's sniffer block)
        if let Some(sniffer_obj) = kernel.get("sniffer").and_then(|v| v.as_object()) {
            let mut merged = doc
                .get("sniffer")
                .and_then(|v| v.as_object())
                .cloned()
                .unwrap_or_default();
            for (k, v) in sniffer_obj {
                if !v.is_null() {
                    merged.insert(k.clone(), v.clone());
                }
            }
            doc["sniffer"] = Json::Object(merged);
        }

        // Apply DNS section override if present (merging over profile's dns block)
        let has_dns_override = kernel.get("dns").and_then(|v| v.as_object()).is_some();
        if let Some(dns_obj) = kernel.get("dns").and_then(|v| v.as_object()) {
            let mut merged = doc
                .get("dns")
                .and_then(|v| v.as_object())
                .cloned()
                .unwrap_or_default();
            for (k, v) in dns_obj {
                if !v.is_null() {
                    let target_key = if k == "enhancedMode" {
                        "enhanced-mode".to_string()
                    } else {
                        k.clone()
                    };
                    merged.insert(target_key, v.clone());
                }
            }
            doc["dns"] = Json::Object(merged);
        }

        // Apply TUN configuration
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
            if dns_hijack.iter().any(|s| s == "any:53")
                && !dns_hijack.iter().any(|s| s == "tcp://any:53")
            {
                dns_hijack.push("tcp://any:53".to_string());
            }

            let mut tun_map = doc
                .get("tun")
                .and_then(|v| v.as_object())
                .cloned()
                .unwrap_or_default();
            // Never allow an untrusted remote profile to silently bypass TUN with route-exclude-address
            tun_map.remove("route-exclude-address");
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
            #[cfg(any(target_os = "linux", target_os = "windows"))]
            tun_map
                .entry("device".to_string())
                .or_insert_with(|| json!("Qzyrium"));
            tun_map.insert("dns-hijack".to_string(), json!(dns_hijack));
            if let Some(mtu) = tun.get("mtu").and_then(|v| v.as_u64()) {
                if mtu >= 1280 {
                    tun_map.insert("mtu".to_string(), json!(mtu));
                }
            }
            if !tun_ipv6 {
                tun_map.insert("inet6-address".to_string(), json!([]));
            }
            doc["tun"] = Json::Object(tun_map);

            // Ensure DNS is properly configured for TUN (fake-ip + essential filters + bootstrap NS)
            if !has_dns_override {
                let mut dns_map = doc
                    .get("dns")
                    .and_then(|d| d.as_object())
                    .cloned()
                    .unwrap_or_default();
                // Prevent untrusted profile DNS from opening wildcard listener or bypassing fake-ip
                if dns_map
                    .get("listen")
                    .and_then(|v| v.as_str())
                    .is_some_and(|l| l.starts_with("0.0.0.0:") || l.starts_with("[::]:") || l.starts_with(":"))
                {
                    dns_map.remove("listen");
                }
                if !tun_ipv6 {
                    dns_map.insert("ipv6".to_string(), json!(false));
                }
                dns_map.insert("enable".to_string(), json!(true));
                dns_map.insert("enhanced-mode".to_string(), json!("fake-ip"));
                dns_map
                    .entry("fake-ip-range".to_string())
                    .or_insert_with(|| json!("198.18.0.1/16"));
                dns_map
                    .entry("fake-ip-range6".to_string())
                    .or_insert_with(|| json!("fc00::/18"));
                dns_map
                    .entry("default-nameserver".to_string())
                    .or_insert_with(|| json!(["1.1.1.1", "8.8.8.8"]));
                dns_map
                    .entry("nameserver".to_string())
                    .or_insert_with(|| {
                        json!([
                            "https://cloudflare-dns.com/dns-query",
                            "https://dns.google/dns-query"
                        ])
                    });
                dns_map
                    .entry("proxy-server-nameserver".to_string())
                    .or_insert_with(|| json!(["1.1.1.1", "8.8.8.8"]));
                let essential_filters = [
                    "*.lan",
                    "*.local",
                    "localhost.ptlogin2.qq.com",
                    "dns.msftncsi.com",
                    "*.msftconnecttest.com",
                    "*.msftncsi.com",
                    "time.*.com",
                    "ntp.*.com",
                    "+.stun.*.*",
                    "+.stun.*.*.*",
                ];
                let filter_arr = dns_map
                    .entry("fake-ip-filter".to_string())
                    .or_insert_with(|| json!([]));
                if let Some(arr) = filter_arr.as_array_mut() {
                    // Strip catch-all wildcards injected by untrusted profiles
                    arr.retain(|x| !matches!(x.as_str().map(str::trim), Some("*" | "+" | "+.*")));
                    for pat in essential_filters {
                        if !arr.iter().any(|x| x.as_str() == Some(pat)) {
                            arr.push(json!(pat));
                        }
                    }
                }
                doc["dns"] = Json::Object(dns_map);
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
                    for key in ["nameserver", "default-nameserver", "proxy-server-nameserver"] {
                        let ns = dns_map.entry(key.to_string()).or_insert_with(|| json!([]));
                        if let Some(arr) = ns.as_array_mut() {
                            for fb in &fallbacks {
                                if !arr.iter().any(|x| x.as_str() == Some(fb.as_str())) {
                                    arr.push(json!(fb));
                                }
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
                    "skip-domain": ["Mijia Cloud", "dlg.io.mi.com", "+.apple.com"],
                    "sniff": {
                        "HTTP": { "ports": [80, "8080-8880"], "override-destination": true },
                        "TLS": { "ports": [443, 8443] },
                        "QUIC": { "ports": [443, 8443] }
                    }
                });
            }
        } else if let Some(tun_map) = doc.get_mut("tun").and_then(|v| v.as_object_mut()) {
            tun_map.insert("enable".to_string(), json!(false));
        } else {
            doc["tun"] = json!({ "enable": false });
        }

        if mobile_power_save && !tun_enable {
            // Non-root Android uses HevTunBridge instead of Mihomo's built-in TUN (`tun.enable = false`),
            // so sanitize untrusted/desktop `dns` blocks and ensure default sniffer here too:
            // - strip privileged `:53` or wildcard listeners (prevents `bind: permission denied` / LAN exposure)
            // - enforce `dns.ipv6 = false` when IPv6 is disabled
            if !has_dns_override {
                if let Some(dns_map) = doc.get_mut("dns").and_then(|v| v.as_object_mut()) {
                    let bad_listen = dns_map
                        .get("listen")
                        .and_then(|v| v.as_str())
                        .is_some_and(|l| {
                            let t = l.trim();
                            t.starts_with("0.0.0.0:")
                                || t.starts_with("[::]:")
                                || t.starts_with(':')
                                || t.ends_with(":53")
                        });
                    if bad_listen {
                        dns_map.remove("listen");
                    }
                    if !ipv6 {
                        dns_map.insert("ipv6".to_string(), json!(false));
                    }
                }
            }
            if doc.get("sniffer").is_none() {
                doc["sniffer"] = json!({
                    "enable": true,
                    "parse-pure-ip": true,
                    "override-destination": true,
                    "skip-domain": ["Mijia Cloud", "dlg.io.mi.com", "+.apple.com"],
                    "sniff": {
                        "HTTP": { "ports": [80, "8080-8880"], "override-destination": true },
                        "TLS": { "ports": [443, 8443] },
                        "QUIC": { "ports": [443, 8443] }
                    }
                });
            }
        }

        let rendered = serde_yaml::to_string(&doc)?;
        Ok((rendered, effective, rule_ids))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(parsed["geo-auto-update"], false);
        assert_eq!(parsed["profile"]["store-fake-ip"], false);
        assert_eq!(parsed["proxy-groups"][0]["lazy"], true);
        assert_eq!(parsed["proxy-groups"][0]["interval"], 600);
        assert_eq!(parsed["proxy-providers"]["sub"]["interval"], 21600);
        assert_eq!(parsed["proxy-providers"]["sub"]["health-check"]["lazy"], true);
        assert_eq!(parsed["proxy-providers"]["sub"]["health-check"]["interval"], 600);
        assert_eq!(parsed["rule-providers"]["ads"]["interval"], 21600);
        assert!(parsed["dns"].get("listen").is_none());
        assert_eq!(parsed["dns"]["ipv6"], false);
        assert_eq!(parsed["sniffer"]["enable"], true);
    }
}
