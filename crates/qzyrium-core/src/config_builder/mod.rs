mod mobile_power;
mod tun_dns;
mod yaml_json;

pub use yaml_json::parse_yaml_to_json;

use crate::models::{CustomRuleItem, EffectiveCoreSummary};
use crate::rule_editor::resolve_effective_rules_with_ids;
use anyhow::{bail, Context, Result};
use serde_json::{json, Value as Json};
use yaml_json::merge_non_null_fields;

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

const EXTRA_UNTRUSTED_PROFILE_STRIP_KEYS: &[&str] = &[
    "authentication",
    "port",
    "socks-port",
    "redir-port",
    "tproxy-port",
];

pub(crate) fn strip_untrusted_profile_keys(doc_map: &mut serde_json::Map<String, Json>) {
    for key in BLOCKED_KERNEL_OPTION_KEYS
        .iter()
        .chain(EXTRA_UNTRUSTED_PROFILE_STRIP_KEYS)
    {
        doc_map.remove(*key);
    }
}

const ALLOWED_KERNEL_RESOURCE_KEYS: &[&str] = &[
    "geodata-mode",
    "geodata-loader",
    "geo-auto-update",
    "geo-update-interval",
    "geox-url",
    "proxy-providers",
    "rule-providers",
];

fn rewrite_github_mirror_url(url: &str, mirror_prefix: &str) -> Option<String> {
    if (url.starts_with("https://raw.githubusercontent.com/")
        || url.starts_with("https://github.com/"))
        && !url.starts_with(mirror_prefix)
    {
        Some(format!("{}{}", mirror_prefix, url))
    } else {
        None
    }
}

pub struct ActiveConfigBuilder {
    settings: Json,
}

impl ActiveConfigBuilder {
    pub fn new(
        mixed_port: u16,
        controller_port: u16,
        secret: Option<String>,
        tun_enabled: bool,
    ) -> Self {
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
        if profile_yaml.trim_start_matches('\u{feff}').trim().is_empty() {
            bail!("Profile YAML is empty");
        }
        let doc = parse_yaml_to_json(profile_yaml).context("Invalid profile YAML")?;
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

    pub fn render_with_rules(
        &self,
        profile_yaml: &str,
        custom_rules: &[CustomRuleItem],
    ) -> Result<String> {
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
        let profile_mixed = doc
            .get("mixed-port")
            .and_then(|v| {
                v.as_u64()
                    .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
            })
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

        let ipv6 = self.apply_untrusted_and_options(&mut doc, &effective);
        mobile_power::apply_mobile_power_save(&self.settings, &mut doc);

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

        self.apply_resources_and_mirrors(&mut doc);
        let has_dns_override = tun_dns::apply_sniffer_and_dns(&self.settings, &mut doc);
        tun_dns::apply_tun_and_fakeip(&self.settings, &mut doc, has_dns_override, ipv6);

        let rendered = serde_yaml::to_string(&doc)?;
        Ok((rendered, effective, rule_ids))
    }

    fn apply_untrusted_and_options(
        &self,
        doc: &mut Json,
        effective: &EffectiveCoreSummary,
    ) -> bool {
        let kernel = &self.settings["kernel"];

        // Strip untrusted control, UI, listener, and conflicting port directives from remote profile YAML
        if let Some(doc_map) = doc.as_object_mut() {
            strip_untrusted_profile_keys(doc_map);
        }

        // Apply extra kernel.options first so explicit managed fields take precedence
        let options_ipv6 = kernel
            .get("options")
            .and_then(|v| v.get("ipv6"))
            .and_then(|v| v.as_bool());
        if let Some(opts) = kernel.get("options").and_then(|v| v.as_object()) {
            if let Some(doc_map) = doc.as_object_mut() {
                merge_non_null_fields(doc_map, opts, |k| {
                    (!BLOCKED_KERNEL_OPTION_KEYS.contains(&k)).then_some(k)
                });
            }
        }

        let secret = kernel["controllerSecret"].as_str().unwrap_or("");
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
        doc["external-controller"] = json!(format!("127.0.0.1:{}", effective.controller_port));
        doc["secret"] = json!(secret);
        doc["mode"] = json!(effective.mode.as_str());
        doc["log-level"] = json!(effective.log_level);
        doc["allow-lan"] = json!(effective.allow_lan);
        doc["ipv6"] = json!(ipv6);
        ipv6
    }

    fn apply_resources_and_mirrors(&self, doc: &mut Json) {
        let kernel = &self.settings["kernel"];

        // Apply Resources section override if present (strict allowlist so security fields cannot be overridden)
        if let Some(res_obj) = kernel.get("resources").and_then(|v| v.as_object()) {
            if let Some(doc_map) = doc.as_object_mut() {
                merge_non_null_fields(doc_map, res_obj, |k| {
                    ALLOWED_KERNEL_RESOURCE_KEYS.contains(&k).then_some(k)
                });
            }
        }

        // Mirror rule-providers, proxy-providers, and geox-url GitHub URLs if enabled
        if kernel["mirrorRuleProviders"].as_bool().unwrap_or(false) {
            let raw_mirror = kernel["coreDownloadMirror"].as_str().unwrap_or("").trim();
            let mirror = if raw_mirror.is_empty() {
                "https://ghfast.top"
            } else if crate::settings::validate_mirror_url(raw_mirror).is_ok() {
                raw_mirror
            } else {
                "https://ghfast.top"
            };
            let mirror_prefix = format!("{}/", mirror.trim_end_matches('/'));
            for section in ["rule-providers", "proxy-providers"] {
                if let Some(providers) = doc.get_mut(section).and_then(|v| v.as_object_mut()) {
                    for (_name, provider) in providers.iter_mut() {
                        if let Some(rewritten) = provider
                            .get("url")
                            .and_then(|u| u.as_str())
                            .and_then(|u| rewrite_github_mirror_url(u, &mirror_prefix))
                        {
                            provider["url"] = json!(rewritten);
                        }
                    }
                }
            }
            if let Some(geox) = doc.get_mut("geox-url").and_then(|v| v.as_object_mut()) {
                for (_key, val) in geox.iter_mut() {
                    if let Some(rewritten) = val
                        .as_str()
                        .and_then(|u| rewrite_github_mirror_url(u, &mirror_prefix))
                    {
                        *val = json!(rewritten);
                    }
                }
            }
        }
    }
}
