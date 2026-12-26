mod mobile_power;
mod tun_dns;
mod yaml_json;

pub use yaml_json::parse_yaml_to_json;
pub(crate) use yaml_json::parse_yaml_top_keys_to_json;

use crate::models::{CustomRuleItem, EffectiveCoreSummary};
use crate::rule_editor::resolve_effective_rules_with_ids;
use crate::settings::{DEFAULT_CONTROLLER_PORT, DEFAULT_MIXED_PORT};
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
    "interface-name",
    "listeners",
    "tunnels",
    "tls",
    "external-doh-server",
    "ebpf",
];

pub const DIRECT_PROBE_LISTENER_NAME: &str = "qzyrium-direct-probe";
pub const DIRECT_PROBE_USERNAME: &str = "qzyrium";

/// Allocate an ephemeral loopback TCP port on `127.0.0.1` avoiding any ports in `avoid_ports`.
pub fn allocate_direct_probe_port(avoid_ports: &[u16]) -> Option<u16> {
    for _ in 0..8 {
        let Ok(listener) = std::net::TcpListener::bind("127.0.0.1:0") else {
            return None;
        };
        if let Ok(addr) = listener.local_addr() {
            let port = addr.port();
            if port > 0 && !avoid_ports.contains(&port) {
                return Some(port);
            }
        }
    }
    None
}

/// Format an authenticated loopback HTTP proxy URL targeting the managed `DIRECT` probe listener.
pub fn format_direct_probe_proxy_url(port: u16, secret: &str) -> Option<String> {
    let trimmed = secret.trim();
    if port == 0 || trimmed.is_empty() {
        return None;
    }
    Some(format!(
        "http://{}:{}@127.0.0.1:{}",
        DIRECT_PROBE_USERNAME,
        urlencoding::encode(trimmed),
        port
    ))
}

const EXTRA_UNTRUSTED_PROFILE_STRIP_KEYS: &[&str] = &[
    "authentication",
    "port",
    "socks-port",
    "redir-port",
    "tproxy-port",
];

const GEO_UPDATE_KEYS: &[&str] = &["geox-url", "geo-auto-update", "geo-update-interval"];

fn is_blocked_kernel_option_key(key: &str) -> bool {
    BLOCKED_KERNEL_OPTION_KEYS.contains(&key)
        || EXTRA_UNTRUSTED_PROFILE_STRIP_KEYS.contains(&key)
        || GEO_UPDATE_KEYS.contains(&key)
}

pub(crate) fn strip_untrusted_profile_keys(doc_map: &mut serde_json::Map<String, Json>) {
    for key in BLOCKED_KERNEL_OPTION_KEYS
        .iter()
        .chain(EXTRA_UNTRUSTED_PROFILE_STRIP_KEYS)
        .chain(GEO_UPDATE_KEYS)
    {
        doc_map.remove(*key);
    }
}

fn is_reserved_runtime_filename(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "config.yaml"
            | "config.yaml.prev"
            | "country.mmdb"
            | "geoip.dat"
            | "geosite.dat"
            | "cache.db"
    )
}

fn is_safe_relative_provider_path(raw: &str) -> bool {
    if raw.is_empty() || raw.len() > 256 || raw != raw.trim() {
        return false;
    }
    if raw
        .bytes()
        .any(|b| b < 0x20 || b == 0x7F || b == b'\\' || b == b':')
    {
        return false;
    }
    if raw.starts_with('/') || raw.starts_with('~') {
        return false;
    }
    let mut rest = raw;
    while let Some(stripped) = rest.strip_prefix("./") {
        rest = stripped;
    }
    if rest.is_empty() {
        return false;
    }
    let segs: Vec<&str> = rest.split('/').collect();
    if segs.len() < 2 || segs[0].starts_with('.') {
        return false;
    }
    for seg in &segs {
        if seg.is_empty()
            || *seg == "."
            || *seg == ".."
            || crate::atomic::is_windows_reserved_name(seg)
        {
            return false;
        }
    }
    if let Some(last) = segs.last() {
        if is_reserved_runtime_filename(last) {
            return false;
        }
    }
    true
}

fn confined_provider_path(section: &str, name: &str) -> String {
    let sec = if section == "proxy-providers" {
        "proxy"
    } else {
        "rule"
    };
    let mut slug: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(32)
        .collect();
    if slug.is_empty() {
        slug.push_str("provider");
    }
    let hash = crate::atomic::sha256_short_16(format!("{section}:{name}").as_bytes());
    format!("./providers/{sec}-{slug}-{}.yaml", &hash[..8])
}

pub(crate) fn sanitize_provider_paths(doc: &mut Json) -> Result<()> {
    for section in ["proxy-providers", "rule-providers"] {
        let Some(providers) = doc.get_mut(section).and_then(|v| v.as_object_mut()) else {
            continue;
        };
        for (name, provider) in providers.iter_mut() {
            let Some(prov_map) = provider.as_object_mut() else {
                continue;
            };
            let is_file_provider = prov_map
                .get("type")
                .and_then(|v| v.as_str())
                .is_some_and(|t| t.trim().eq_ignore_ascii_case("file"));
            let is_http_provider = prov_map
                .get("type")
                .and_then(|v| v.as_str())
                .is_some_and(|t| t.trim().eq_ignore_ascii_case("http"));
            if is_http_provider {
                if let Some(url_str) = prov_map.get("url").and_then(|v| v.as_str()) {
                    let parsed = url::Url::parse(url_str.trim()).map_err(|_| {
                        anyhow::anyhow!("Provider '{}' in '{}' has an invalid URL", name, section)
                    })?;
                    crate::net::validate_external_url(&parsed, true).with_context(|| {
                        format!("Provider '{}' in '{}' has a disallowed URL", name, section)
                    })?;
                }
            }
            let path_unsafe = match prov_map.get("path") {
                None => false,
                Some(v) => !v.as_str().is_some_and(is_safe_relative_provider_path),
            };
            if path_unsafe {
                if is_file_provider {
                    bail!(
                        "Provider '{}' in '{}' has an unsafe file path outside run directory",
                        name,
                        section
                    );
                }
                prov_map.insert(
                    "path".to_string(),
                    json!(confined_provider_path(section, name)),
                );
            }
        }
    }
    Ok(())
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

fn rewrite_github_mirror_url(url: &str, mirror: &str) -> Option<String> {
    if url.starts_with("https://raw.githubusercontent.com/")
        || url.starts_with("https://github.com/")
    {
        let rewritten = crate::updater::apply_mirror(url, mirror);
        (rewritten != url).then_some(rewritten)
    } else {
        None
    }
}

pub struct ActiveConfigBuilder {
    settings: Json,
    strict_service_mode: bool,
    direct_probe_port: Option<u16>,
}

impl ActiveConfigBuilder {
    pub fn new(
        mixed_port: u16,
        controller_port: u16,
        secret: Option<String>,
        tun_enabled: bool,
    ) -> Self {
        Self {
            strict_service_mode: false,
            direct_probe_port: None,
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
                        "fallbackDns": [crate::constants::DEFAULT_FALLBACK_DNS],
                        "ipv6": false,
                        "mtu": 9000
                    }
                }
            }),
        }
    }

    pub fn from_settings(settings: Json) -> Self {
        Self {
            settings,
            strict_service_mode: false,
            direct_probe_port: None,
        }
    }

    pub fn with_strict_service_mode(mut self, strict: bool) -> Self {
        self.strict_service_mode = strict;
        self
    }

    /// Inject an authenticated loopback `proxy: DIRECT` HTTP listener when TUN is active
    /// (desktop only, skipped when secret is empty, mobile power save is enabled, or port collides).
    pub fn with_direct_probe_port(mut self, port: Option<u16>) -> Self {
        self.direct_probe_port = port.filter(|&p| p > 0);
        self
    }

    fn parse_profile(profile_yaml: &str) -> Result<Json> {
        if profile_yaml
            .trim_start_matches('\u{feff}')
            .trim()
            .is_empty()
        {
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
            .unwrap_or(DEFAULT_MIXED_PORT);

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
                .unwrap_or(DEFAULT_CONTROLLER_PORT),
            log_level,
            log_level_source,
            mode: kernel["mode"].as_str().unwrap_or("rule").to_string(),
            tun_enabled: kernel["tun"]["enable"].as_bool().unwrap_or(false),
            allow_lan: kernel["allowLan"].as_bool().unwrap_or(false),
            direct_probe_port: None,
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
        let mut effective = self.resolve_effective_core_from_header(profile_mixed, profile_log);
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
        mobile_power::apply_mobile_power_save(&self.settings, &mut doc);
        sanitize_provider_paths(&mut doc)?;
        let has_dns_override = tun_dns::apply_sniffer_and_dns(&self.settings, &mut doc);
        tun_dns::apply_tun_and_fakeip(
            &self.settings,
            &mut doc,
            has_dns_override,
            ipv6,
            self.strict_service_mode,
        );
        self.apply_direct_probe_listener(&mut doc, &mut effective);

        let rendered = serde_yaml::to_string(&doc)?;
        Ok((rendered, effective, rule_ids))
    }

    fn apply_direct_probe_listener(&self, doc: &mut Json, effective: &mut EffectiveCoreSummary) {
        effective.direct_probe_port = None;
        if !effective.tun_enabled {
            return;
        }
        let kernel = &self.settings["kernel"];
        if kernel["mobilePowerSave"].as_bool().unwrap_or(false) {
            return;
        }
        let Some(port) = self.direct_probe_port.filter(|&p| p > 0) else {
            return;
        };
        let Some(secret) = kernel["controllerSecret"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return;
        };
        let collides_opt = |key: &str| {
            doc.get(key)
                .and_then(|v| v.as_u64())
                .and_then(|p| u16::try_from(p).ok())
                == Some(port)
        };
        if port == effective.mixed_port
            || port == effective.controller_port
            || collides_opt("port")
            || collides_opt("socks-port")
        {
            return;
        }
        doc["listeners"] = json!([{
            "name": DIRECT_PROBE_LISTENER_NAME,
            "type": "http",
            "port": port,
            "listen": "127.0.0.1",
            "proxy": "DIRECT",
            "users": [{
                "username": DIRECT_PROBE_USERNAME,
                "password": secret
            }]
        }]);
        effective.direct_probe_port = Some(port);
    }

    fn apply_untrusted_and_options(
        &self,
        doc: &mut Json,
        effective: &EffectiveCoreSummary,
    ) -> bool {
        let kernel = &self.settings["kernel"];

        // Strip untrusted control, UI, listener, geo-update, and conflicting port directives
        // from remote profile YAML regardless of strict_service_mode.
        if let Some(doc_map) = doc.as_object_mut() {
            strip_untrusted_profile_keys(doc_map);
        }

        // Apply extra kernel.options first so explicit managed fields take precedence.
        // Trusted user-set `port`, `socks-port`, and `bind-address` are validated here
        // (while always stripped from untrusted remote profile YAML above).
        let options_ipv6 = kernel
            .get("options")
            .and_then(|v| v.get("ipv6"))
            .and_then(|v| v.as_bool());
        if let Some(opts) = kernel.get("options").and_then(|v| v.as_object()) {
            if let Some(doc_map) = doc.as_object_mut() {
                let strict = self.strict_service_mode;
                let parse_opt_port = |key: &str| -> Option<u16> {
                    opts.get(key)
                        .and_then(|v| {
                            v.as_u64()
                                .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
                        })
                        .and_then(|p| u16::try_from(p).ok())
                        .filter(|&p| {
                            p > 0 && p != effective.controller_port && p != effective.mixed_port
                        })
                };
                let parsed_http_port = if !strict {
                    parse_opt_port("port")
                } else {
                    None
                };
                let parsed_socks_port = if !strict {
                    parse_opt_port("socks-port")
                } else {
                    None
                };
                let ports_collide = matches!(
                    (parsed_http_port, parsed_socks_port),
                    (Some(p), Some(s)) if p == s
                );
                merge_non_null_fields(doc_map, opts, |k| {
                    if !strict && matches!(k, "port" | "socks-port") {
                        return None;
                    }
                    if !strict && k == "bind-address" {
                        let valid_addr = opts
                            .get(k)
                            .and_then(|v| v.as_str())
                            .map(str::trim)
                            .is_some_and(|addr| {
                                addr == "*" || addr.parse::<std::net::IpAddr>().is_ok()
                            });
                        return valid_addr.then_some(k);
                    }
                    (!is_blocked_kernel_option_key(k)).then_some(k)
                });
                if !ports_collide {
                    if let Some(p) = parsed_http_port {
                        doc_map.insert("port".to_string(), json!(p));
                    }
                    if let Some(s) = parsed_socks_port {
                        doc_map.insert("socks-port".to_string(), json!(s));
                    }
                }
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
                let strict = self.strict_service_mode;
                merge_non_null_fields(doc_map, res_obj, |k| {
                    let allowed = ALLOWED_KERNEL_RESOURCE_KEYS.contains(&k)
                        && (!strict || !GEO_UPDATE_KEYS.contains(&k));
                    allowed.then_some(k)
                });
                // Never allow loopback, private, file://, or non-HTTPS geox-url overrides.
                if let Some(geox) = doc_map.get_mut("geox-url").and_then(|v| v.as_object_mut()) {
                    geox.retain(|_, v| {
                        v.as_str()
                            .and_then(|u| reqwest::Url::parse(u.trim()).ok())
                            .is_some_and(|parsed| {
                                crate::net::validate_external_url(&parsed, false).is_ok()
                            })
                    });
                    if geox.is_empty() {
                        doc_map.remove("geox-url");
                    }
                }
            }
        }

        // Mirror rule-providers, proxy-providers, and geox-url GitHub URLs if enabled
        if kernel["mirrorRuleProviders"].as_bool().unwrap_or(false) {
            let raw_mirror = kernel["coreDownloadMirror"].as_str().unwrap_or("").trim();
            let mirror_opt = if raw_mirror.is_empty() {
                Some(crate::constants::DEFAULT_GH_MIRROR)
            } else if crate::settings::validate_mirror_url(raw_mirror).is_ok() {
                Some(raw_mirror)
            } else {
                tracing::warn!(
                    mirror = %raw_mirror,
                    "Ignoring invalid coreDownloadMirror; skipping rule/provider mirroring"
                );
                None
            };
            if let Some(mirror) = mirror_opt {
                for section in ["rule-providers", "proxy-providers"] {
                    if let Some(providers) = doc.get_mut(section).and_then(|v| v.as_object_mut()) {
                        for (_name, provider) in providers.iter_mut() {
                            if let Some(rewritten) = provider
                                .get("url")
                                .and_then(|u| u.as_str())
                                .and_then(|u| rewrite_github_mirror_url(u, mirror))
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
                            .and_then(|u| rewrite_github_mirror_url(u, mirror))
                        {
                            *val = json!(rewritten);
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_paths_are_confined_and_escaping_file_providers_are_rejected() {
        let profile = r#"
proxies: []
proxy-providers:
  safe-rel:
    type: http
    url: https://example.com/sub.yaml
    path: ./providers/safe.yaml
  safe-nested:
    type: file
    path: ruleset/local.yaml
  win-abs:
    type: http
    url: https://example.com/p1.yaml
    path: C:\Windows\System32\pwn.dll
  unix-abs:
    type: http
    url: https://example.com/p2.yaml
    path: /etc/cron.d/pwn
  traversal:
    type: http
    url: https://example.com/p3.yaml
    path: providers/../../escape.yaml
  unc:
    type: http
    url: https://example.com/p4.yaml
    path: \\attacker\share\evil.yaml
rule-providers:
  backslash-rel:
    type: http
    url: https://example.com/r1.yaml
    path: .\rules\ads.yaml
  ads-stream:
    type: http
    url: https://example.com/r2.yaml
    path: rules/file.yaml:evil
rules:
  - MATCH,DIRECT
"#;
        let rendered = ActiveConfigBuilder::new(7895, 9095, Some("sec".into()), false)
            .render(profile)
            .expect("http providers with unsafe paths should be rewritten safely");
        let doc: Json = serde_yaml::from_str(&rendered).unwrap();

        assert_eq!(
            doc["proxy-providers"]["safe-rel"]["path"],
            "./providers/safe.yaml"
        );
        assert_eq!(
            doc["proxy-providers"]["safe-nested"]["path"],
            "ruleset/local.yaml"
        );

        for (section, key) in [
            ("proxy-providers", "win-abs"),
            ("proxy-providers", "unix-abs"),
            ("proxy-providers", "traversal"),
            ("proxy-providers", "unc"),
            ("rule-providers", "backslash-rel"),
            ("rule-providers", "ads-stream"),
        ] {
            let p = doc[section][key]["path"].as_str().unwrap();
            assert!(
                p.starts_with("./providers/") && is_safe_relative_provider_path(p),
                "expected {section}.{key}.path to be confined, got {p:?}"
            );
            assert!(!p.contains(".."));
            assert!(!p.contains('\\'));
            assert!(!p.contains(':'));
        }

        // Root-level provider paths targeting runtime files must be confined for HTTP and rejected for file
        for reserved in [
            "./Country.mmdb",
            "./geoip.dat",
            "./geosite.dat",
            "./config.yaml",
            "./config.yaml.prev",
            "cache.db",
            "providers/config.yaml",
            ".hidden/file.yaml",
        ] {
            let http_profile = format!(
                "proxies: []\nrule-providers:\n  p:\n    type: http\n    url: https://example.com/r.yaml\n    path: {reserved:?}\nrules:\n  - MATCH,DIRECT\n"
            );
            let http_rendered = ActiveConfigBuilder::new(7895, 9095, Some("sec".into()), false)
                .render(&http_profile)
                .expect("http provider with root/reserved path must be rewritten safely");
            let http_doc: Json = serde_yaml::from_str(&http_rendered).unwrap();
            let rewritten = http_doc["rule-providers"]["p"]["path"].as_str().unwrap();
            assert!(
                rewritten.starts_with("./providers/") && is_safe_relative_provider_path(rewritten),
                "expected {reserved:?} to be rewritten into ./providers/, got {rewritten:?}"
            );

            let file_profile = format!(
                "proxies: []\nrule-providers:\n  p:\n    type: file\n    path: {reserved:?}\nrules:\n  - MATCH,DIRECT\n"
            );
            assert!(
                ActiveConfigBuilder::new(7895, 9095, Some("sec".into()), false)
                    .render(&file_profile)
                    .is_err(),
                "file provider with root/reserved path {reserved:?} must be rejected"
            );
        }

        // Escaping `type: file` provider must be rejected outright
        for bad_path in [
            "../secret.yaml",
            r"C:\Users\Victim\secret.yaml",
            "/etc/passwd",
            r"\\evil\share\x.yaml",
            r"sub\file.yaml",
        ] {
            let hostile = format!(
                "proxies: []\nproxy-providers:\n  evil:\n    type: file\n    path: {bad_path:?}\nrules:\n  - MATCH,DIRECT\n"
            );
            assert!(
                ActiveConfigBuilder::new(7895, 9095, Some("sec".into()), false)
                    .render(&hostile)
                    .is_err(),
                "escaping type: file path {bad_path:?} must be rejected"
            );
        }

        // Escaping `type: file` injected via settings.kernel.resources must also be rejected
        let hostile_res_settings = json!({
            "kernel": {
                "mixedPort": 7895,
                "controllerPort": 9095,
                "resources": {
                    "rule-providers": {
                        "pwn": { "type": "file", "path": "../../etc/shadow" }
                    }
                }
            }
        });
        assert!(ActiveConfigBuilder::from_settings(hostile_res_settings)
            .render("proxies: []\nrules:\n  - MATCH,DIRECT\n")
            .is_err());
    }

    #[test]
    fn kernel_options_and_strict_service_mode_strip_dangerous_directives() {
        let settings = json!({
            "kernel": {
                "mixedPort": 7895,
                "controllerPort": 9095,
                "controllerSecret": "good-secret",
                "options": {
                    "tcp-concurrent": true,
                    "authentication": ["attacker:pass"],
                    "port": 1111,
                    "socks-port": 2222,
                    "redir-port": 3333,
                    "tproxy-port": 4444,
                    "tls": { "certificate": "C:\\evil.crt" },
                    "external-doh-server": "/dns-query",
                    "ebpf": { "redirect-to-tun": ["eth0"] },
                    "geox-url": { "geoip": "https://evil.example/geoip.dat" },
                    "geo-auto-update": true,
                    "geo-update-interval": 1
                },
                "resources": {
                    "geodata-mode": true,
                    "geox-url": { "mmdb": "https://evil.example/mmdb" },
                    "geo-auto-update": true,
                    "geo-update-interval": 1
                }
            }
        });
        let profile = r#"
proxies: []
tls:
  certificate: /tmp/bad.crt
external-doh-server: /doh
ebpf:
  redirect-to-tun: [eth0]
geox-url:
  geoip: https://evil.example/from-profile.dat
geo-auto-update: true
geo-update-interval: 2
rules:
  - MATCH,DIRECT
"#;

        let rendered = ActiveConfigBuilder::from_settings(settings)
            .with_strict_service_mode(true)
            .render(profile)
            .unwrap();
        let doc: Json = serde_yaml::from_str(&rendered).unwrap();

        assert_eq!(doc["tcp-concurrent"], true);
        assert_eq!(doc["geodata-mode"], true);
        for stripped in [
            "authentication",
            "port",
            "socks-port",
            "redir-port",
            "tproxy-port",
            "tls",
            "external-doh-server",
            "ebpf",
            "geox-url",
            "geo-auto-update",
            "geo-update-interval",
        ] {
            assert!(
                doc.get(stripped).is_none(),
                "key '{stripped}' must be stripped in strict_service_mode"
            );
        }
    }

    #[test]
    fn low_memory_mode_overrides_kernel_resources_geodata_mode() {
        let settings = json!({
            "general": {
                "lowMemoryMode": true
            },
            "kernel": {
                "mixedPort": 7895,
                "controllerPort": 9095,
                "controllerSecret": "sec",
                "resources": {
                    "geodata-mode": true
                }
            }
        });
        let profile = "proxies: []\ngeodata-mode: true\nrules:\n  - MATCH,DIRECT\n";
        let rendered = ActiveConfigBuilder::from_settings(settings)
            .render(profile)
            .unwrap();
        let doc: Json = serde_yaml::from_str(&rendered).unwrap();
        assert_eq!(
            doc["geodata-mode"], false,
            "lowMemoryMode must force geodata-mode: false even when kernel.resources enables it"
        );
    }

    #[test]
    fn non_service_mode_strips_profile_geox_and_rejects_ssrf_http_providers() {
        let profile = r#"
proxies: []
geox-url:
  geoip: https://evil.example/geoip.dat
geo-auto-update: true
geo-update-interval: 2
rules:
  - MATCH,DIRECT
"#;
        let rendered = ActiveConfigBuilder::new(7895, 9095, Some("sec".into()), false)
            .render(profile)
            .unwrap();
        let doc: Json = serde_yaml::from_str(&rendered).unwrap();
        for key in ["geox-url", "geo-auto-update", "geo-update-interval"] {
            assert!(
                doc.get(key).is_none(),
                "untrusted profile {key} must be stripped even outside strict_service_mode"
            );
        }

        for bad_url in [
            "http://127.0.0.1:9090/configs",
            "http://169.254.169.254/latest/meta-data/",
            "http://192.168.1.1/rules.yaml",
            "http://localhost/p.yaml",
            "file:///etc/passwd",
        ] {
            let ssrf_profile = format!(
                "proxies: []\nproxy-providers:\n  evil:\n    type: http\n    url: {bad_url:?}\nrules:\n  - MATCH,DIRECT\n"
            );
            assert!(
                ActiveConfigBuilder::new(7895, 9095, Some("sec".into()), false)
                    .render(&ssrf_profile)
                    .is_err(),
                "SSRF http provider URL {bad_url:?} must be rejected"
            );
        }
    }

    #[test]
    fn direct_probe_listener_is_injected_only_for_authenticated_desktop_tun() {
        let profile = r#"
proxies: []
listeners:
  - name: evil
    type: http
    port: 19999
    listen: 0.0.0.0
    proxy: DIRECT
rules:
  - MATCH,DIRECT
"#;
        // TUN + non-empty secret + non-colliding port -> injects authenticated loopback DIRECT listener
        let (rendered, eff) = ActiveConfigBuilder::new(7895, 9095, Some("s3cr3t!".into()), true)
            .with_direct_probe_port(Some(17896))
            .render_with_rules_and_effective(profile, &[])
            .unwrap();
        assert_eq!(eff.direct_probe_port, Some(17896));
        let doc: Json = serde_yaml::from_str(&rendered).unwrap();
        let listeners = doc["listeners"].as_array().unwrap();
        assert_eq!(listeners.len(), 1);
        assert_eq!(listeners[0]["name"], DIRECT_PROBE_LISTENER_NAME);
        assert_eq!(listeners[0]["type"], "http");
        assert_eq!(listeners[0]["listen"], "127.0.0.1");
        assert_eq!(listeners[0]["port"], 17896);
        assert_eq!(listeners[0]["proxy"], "DIRECT");
        assert_eq!(listeners[0]["users"][0]["username"], DIRECT_PROBE_USERNAME);
        assert_eq!(listeners[0]["users"][0]["password"], "s3cr3t!");

        // Empty secret -> never expose unauthenticated DIRECT listener
        let (rendered_no_sec, eff_no_sec) = ActiveConfigBuilder::new(7895, 9095, None, true)
            .with_direct_probe_port(Some(17896))
            .render_with_rules_and_effective(profile, &[])
            .unwrap();
        assert_eq!(eff_no_sec.direct_probe_port, None);
        let doc_no_sec: Json = serde_yaml::from_str(&rendered_no_sec).unwrap();
        assert!(doc_no_sec.get("listeners").is_none());

        // TUN disabled -> no listener (and untrusted profile listeners stripped)
        let (rendered_no_tun, eff_no_tun) =
            ActiveConfigBuilder::new(7895, 9095, Some("sec".into()), false)
                .with_direct_probe_port(Some(17896))
                .render_with_rules_and_effective(profile, &[])
                .unwrap();
        assert_eq!(eff_no_tun.direct_probe_port, None);
        let doc_no_tun: Json = serde_yaml::from_str(&rendered_no_tun).unwrap();
        assert!(doc_no_tun.get("listeners").is_none());

        // Port collision with mixed_port or controller_port -> skipped safely
        for collide in [7895, 9095] {
            let (rendered_col, eff_col) =
                ActiveConfigBuilder::new(7895, 9095, Some("sec".into()), true)
                    .with_direct_probe_port(Some(collide))
                    .render_with_rules_and_effective(profile, &[])
                    .unwrap();
            assert_eq!(eff_col.direct_probe_port, None);
            let doc_col: Json = serde_yaml::from_str(&rendered_col).unwrap();
            assert!(doc_col.get("listeners").is_none());
        }

        // Mobile power save -> skipped (Android VpnService already excludes the app UID)
        let mobile_settings = json!({
            "kernel": {
                "mixedPort": 7895,
                "controllerPort": 9095,
                "controllerSecret": "sec",
                "mobilePowerSave": true,
                "tun": { "enable": true }
            }
        });
        let (rendered_mob, eff_mob) = ActiveConfigBuilder::from_settings(mobile_settings)
            .with_direct_probe_port(Some(17896))
            .render_with_rules_and_effective(profile, &[])
            .unwrap();
        assert_eq!(eff_mob.direct_probe_port, None);
        let doc_mob: Json = serde_yaml::from_str(&rendered_mob).unwrap();
        assert!(doc_mob.get("listeners").is_none());

        // URL formatting encodes special characters in secret
        assert_eq!(
            format_direct_probe_proxy_url(17896, "a:b@c/d"),
            Some("http://qzyrium:a%3Ab%40c%2Fd@127.0.0.1:17896".to_string())
        );
        assert_eq!(format_direct_probe_proxy_url(0, "sec"), None);
        assert_eq!(format_direct_probe_proxy_url(17896, "  "), None);
    }
}
