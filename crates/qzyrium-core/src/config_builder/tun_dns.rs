use super::yaml_json::merge_non_null_fields;
use serde_json::{json, Value as Json};

fn default_sniffer_config() -> Json {
    json!({
        "enable": true,
        "parse-pure-ip": true,
        "override-destination": true,
        "skip-domain": ["Mijia Cloud", "dlg.io.mi.com", "+.apple.com"],
        "sniff": {
            "HTTP": { "ports": [80, "8080-8880"], "override-destination": true },
            "TLS": { "ports": [443, 8443] },
            "QUIC": { "ports": [443, 8443] }
        }
    })
}

fn default_mobile_sniffer_config() -> Json {
    // Both HEV mapdns and Direct TUN fake-ip already supply domains; omit QUIC sniffing
    // on mobile to avoid AEAD-decrypting HTTP/3 Initial frames in Go on every UDP:443 flow.
    json!({
        "enable": true,
        "parse-pure-ip": true,
        "override-destination": true,
        "skip-domain": ["Mijia Cloud", "dlg.io.mi.com", "+.apple.com"],
        "sniff": {
            "HTTP": { "ports": [80, "8080-8880"], "override-destination": true },
            "TLS": { "ports": [443, 8443] }
        }
    })
}

fn is_unsafe_dns_listen(raw: &str, strip_port_53: bool) -> bool {
    let lower = raw.trim().to_ascii_lowercase();
    let mut t = lower.as_str();
    if t.is_empty() {
        return true;
    }
    if let Some(rest) = t
        .strip_prefix("udp://")
        .or_else(|| t.strip_prefix("tcp://"))
    {
        t = rest.trim();
    }
    if t.starts_with("0.0.0.0:")
        || t.starts_with("[::]:")
        || t.starts_with(':')
        || (strip_port_53 && t.ends_with(":53"))
    {
        return true;
    }
    let host = if let Some(rest) = t.strip_prefix('[') {
        rest.split_once(']').map(|(h, _)| h)
    } else if let Some((h, _)) = t.rsplit_once(':') {
        Some(h)
    } else {
        Some(t)
    };
    if let Some(h) = host {
        if h.is_empty() {
            return true;
        }
        if let Ok(ip) = h.parse::<std::net::IpAddr>() {
            if !ip.is_loopback() {
                return true;
            }
        } else if h != "localhost" {
            return true;
        }
    }
    false
}

fn strip_unsafe_dns_listen(dns_map: &mut serde_json::Map<String, Json>, strip_port_53: bool) {
    let Some(listen_val) = dns_map.get("listen") else {
        return;
    };
    let unsafe_listen = match listen_val.as_str() {
        Some(l) => is_unsafe_dns_listen(l, strip_port_53),
        None => true,
    };
    if unsafe_listen {
        dns_map.remove("listen");
    }
}

pub(super) fn apply_sniffer_and_dns(settings: &Json, doc: &mut Json) -> bool {
    let kernel = &settings["kernel"];

    // Apply Sniffer section override if present (merging over profile's sniffer block)
    if let Some(sniffer_obj) = kernel.get("sniffer").and_then(|v| v.as_object()) {
        let mut merged = doc
            .get("sniffer")
            .and_then(|v| v.as_object())
            .cloned()
            .unwrap_or_default();
        merge_non_null_fields(&mut merged, sniffer_obj, Some);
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
        merge_non_null_fields(&mut merged, dns_obj, |k| {
            Some(if k == "enhancedMode" {
                "enhanced-mode"
            } else {
                k
            })
        });
        doc["dns"] = Json::Object(merged);
    }

    has_dns_override
}

fn is_catchall_fake_ip_filter(pattern: &str) -> bool {
    let trimmed = pattern.trim();
    if matches!(trimmed, "*" | "**" | "+" | "+." | "+.*" | "*.*" | ".") {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    if let Some(re) = lower.strip_prefix("regexp:") {
        let re_trimmed = re.trim();
        if matches!(
            re_trimmed,
            ".*" | ".+" | "^.*$" | "^.+$" | "^.*" | ".*$" | "^.+" | ".+$" | ""
        ) {
            return true;
        }
    }
    false
}

pub(super) fn apply_tun_and_fakeip(
    settings: &Json,
    doc: &mut Json,
    has_dns_override: bool,
    ipv6: bool,
    strict_service_mode: bool,
) {
    let kernel = &settings["kernel"];
    let tun = &kernel["tun"];
    let tun_enable = tun["enable"].as_bool().unwrap_or(false);
    let tun_ipv6 = tun["ipv6"].as_bool().unwrap_or(false);
    let mobile_power_save = kernel["mobilePowerSave"].as_bool().unwrap_or(false);
    let trusted_dns_sets_filter_mode = kernel
        .get("dns")
        .and_then(|d| d.as_object())
        .is_some_and(|d| d.get("fake-ip-filter-mode").is_some_and(|v| !v.is_null()));

    if tun_enable {
        let direct_fd = if strict_service_mode {
            None
        } else {
            tun.get("fileDescriptor")
                .and_then(|v| v.as_u64())
                .filter(|&fd| fd >= 3)
        };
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
        // Never allow an untrusted remote profile to silently bypass TUN via route, interface,
        // UID/package, or file-descriptor overrides.
        const UNTRUSTED_TUN_STRIP_KEYS: &[&str] = &[
            "auto-detect-interface",
            "device",
            "route-address",
            "route-exclude-address",
            "route-address-set",
            "route-exclude-address-set",
            "inet4-route-address",
            "inet6-route-address",
            "inet4-route-exclude-address",
            "inet6-route-exclude-address",
            "exclude-interface",
            "include-interface",
            "exclude-uid",
            "exclude-uid-range",
            "exclude-package",
            "include-uid",
            "include-uid-range",
            "include-package",
            "file-descriptor",
        ];
        for key in UNTRUSTED_TUN_STRIP_KEYS {
            tun_map.remove(*key);
        }
        // Merge advanced tun.options first, while never allowing `file-descriptor` injection
        // or TUN bypass keys in strict service mode.
        if let Some(opts) = tun.get("options").and_then(|v| v.as_object()) {
            merge_non_null_fields(&mut tun_map, opts, |k| {
                if k == "file-descriptor" {
                    return None;
                }
                if strict_service_mode && UNTRUSTED_TUN_STRIP_KEYS.contains(&k) {
                    return None;
                }
                Some(k)
            });
        }
        tun_map.insert("enable".to_string(), json!(true));
        let normalized_stack = match tun["stack"]
            .as_str()
            .map(|s| s.trim().to_ascii_lowercase())
            .as_deref()
        {
            Some("mixed") => "mixed",
            Some("system") => "system",
            _ => "gvisor",
        };
        tun_map.insert("stack".to_string(), json!(normalized_stack));
        if let Some(fd) = direct_fd {
            // Trusted VpnService FD inherited from parent process via native spawner:
            // Android VpnService owns routing and excludes this app's UID from tun0.
            tun_map.insert("file-descriptor".to_string(), json!(fd));
            tun_map.insert("auto-route".to_string(), json!(false));
            tun_map.insert("strict-route".to_string(), json!(false));
            tun_map.insert("auto-detect-interface".to_string(), json!(false));
            tun_map
                .entry("inet4-address".to_string())
                .or_insert_with(|| json!(["198.18.0.1/30"]));
            if tun_ipv6 {
                tun_map
                    .entry("inet6-address".to_string())
                    .or_insert_with(|| json!(["fdfe:dcba:9876::1/126"]));
            }
        } else {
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
        }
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
            strip_unsafe_dns_listen(&mut dns_map, false);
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
            dns_map.entry("nameserver".to_string()).or_insert_with(|| {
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
                arr.retain(|x| !x.as_str().is_some_and(is_catchall_fake_ip_filter));
                for pat in essential_filters {
                    if !arr.iter().any(|x| x.as_str() == Some(pat)) {
                        arr.push(json!(pat));
                    }
                }
            }
            doc["dns"] = Json::Object(dns_map);
        }

        // Enforce DNS leak hardening unconditionally even when settings.kernel.dns overrides
        // parts of the DNS section: keep DNS enabled in TUN mode, block untrusted
        // fake-ip-filter-mode: whitelist bypasses, prevent AAAA/IPv6 DNS leaks when TUN IPv6
        // is disabled, and strip catch-all fake-ip-filter wildcards injected by untrusted profiles.
        if let Some(dns_map) = doc.get_mut("dns").and_then(|d| d.as_object_mut()) {
            dns_map.insert("enable".to_string(), json!(true));
            if !trusted_dns_sets_filter_mode {
                dns_map.insert("fake-ip-filter-mode".to_string(), json!("blacklist"));
            }
            if direct_fd.is_some() {
                // Mihomo derives tun.Inet4Address from dns.FakeIPRange.Addr()/30 (ignoring YAML
                // tun.inet4-address). Align to 198.18.0.1/16 so system/mixed TCP listeners bind
                // directly to Android tun0's 198.18.0.1 address (fakeip.Pool allocates .3+).
                dns_map.insert("fake-ip-range".to_string(), json!("198.18.0.1/16"));
            }
            if !tun_ipv6 {
                dns_map.insert("ipv6".to_string(), json!(false));
            }
            if let Some(arr) = dns_map
                .get_mut("fake-ip-filter")
                .and_then(|v| v.as_array_mut())
            {
                arr.retain(|x| !x.as_str().is_some_and(is_catchall_fake_ip_filter));
            }
        }

        apply_resilient_dns(doc, tun);

        // Ensure sniffer is active in TUN mode if user hasn't explicitly disabled it
        if doc.get("sniffer").is_none() {
            doc["sniffer"] = if mobile_power_save {
                default_mobile_sniffer_config()
            } else {
                default_sniffer_config()
            };
        }
    } else {
        if let Some(tun_map) = doc.get_mut("tun").and_then(|v| v.as_object_mut()) {
            tun_map.insert("enable".to_string(), json!(false));
        } else {
            doc["tun"] = json!({ "enable": false });
        }

        if mobile_power_save {
            // Non-root Android uses HevTunBridge instead of Mihomo's built-in TUN (`tun.enable = false`),
            // so sanitize untrusted/desktop `dns` blocks and ensure default sniffer here too:
            // - strip privileged `:53` or wildcard listeners (prevents `bind: permission denied` / LAN exposure)
            // - enforce `dns.ipv6 = false` when IPv6 is disabled
            if !has_dns_override {
                if let Some(dns_map) = doc.get_mut("dns").and_then(|v| v.as_object_mut()) {
                    strip_unsafe_dns_listen(dns_map, true);
                }
            }
            if !ipv6 {
                if let Some(dns_map) = doc.get_mut("dns").and_then(|v| v.as_object_mut()) {
                    dns_map.insert("ipv6".to_string(), json!(false));
                }
            }
            if doc.get("sniffer").is_none() {
                doc["sniffer"] = default_mobile_sniffer_config();
            }
        }
    }

    // Always strip wildcard / unsafe DNS listen directives regardless of tun.enable,
    // mobilePowerSave, or settings.kernel.dns overrides.
    if let Some(dns_map) = doc.get_mut("dns").and_then(|v| v.as_object_mut()) {
        strip_unsafe_dns_listen(dns_map, mobile_power_save);
        if mobile_power_save {
            // Higher hit ratio DNS cache and fewer wasted host-file/H3 probes on mobile.
            dns_map
                .entry("cache-algorithm".to_string())
                .or_insert_with(|| json!("arc"));
            dns_map.insert("use-hosts".to_string(), json!(false));
            dns_map.insert("use-system-hosts".to_string(), json!(false));
            dns_map.insert("prefer-h3".to_string(), json!(false));
        }
    }
}

fn apply_resilient_dns(doc: &mut Json, tun: &Json) {
    if !tun["resilientDns"].as_bool().unwrap_or(false) {
        return;
    }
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
        .unwrap_or_else(|| vec![crate::constants::DEFAULT_FALLBACK_DNS.to_string()]);
    if let Some(dns_map) = doc.get_mut("dns").and_then(|v| v.as_object_mut()) {
        for key in [
            "nameserver",
            "default-nameserver",
            "proxy-server-nameserver",
        ] {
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

#[cfg(test)]
mod tests {
    use super::super::ActiveConfigBuilder;
    use serde_json::json;

    #[test]
    fn dns_wildcard_listen_is_always_stripped_regardless_of_tun_or_dns_override() {
        // Case 1: tun.enable = false, mobilePowerSave = false, profile has wildcard dns.listen
        let settings_no_tun = json!({
            "kernel": {
                "mixedPort": 7895,
                "controllerPort": 9095,
                "tun": { "enable": false }
            }
        });
        let profile =
            "proxies: []\ndns:\n  enable: true\n  listen: 0.0.0.0:53\nrules:\n  - MATCH,DIRECT\n";
        let rendered = ActiveConfigBuilder::from_settings(settings_no_tun)
            .render(profile)
            .unwrap();
        let doc: serde_json::Value = serde_yaml::from_str(&rendered).unwrap();
        assert!(
            doc["dns"].get("listen").is_none(),
            "wildcard 0.0.0.0:53 must be stripped even with tun.enable=false"
        );

        // Case 2: settings.kernel.dns override explicitly sets wildcard listen
        for wildcard in [
            "0.0.0.0:53",
            "[::]:53",
            ":1053",
            "[0:0:0:0:0:0:0:0]:5353",
            "udp://0.0.0.0:53",
        ] {
            let settings_override = json!({
                "kernel": {
                    "mixedPort": 7895,
                    "controllerPort": 9095,
                    "tun": { "enable": true },
                    "dns": {
                        "enable": true,
                        "listen": wildcard
                    }
                }
            });
            let rendered = ActiveConfigBuilder::from_settings(settings_override)
                .render("proxies: []\nrules:\n  - MATCH,DIRECT\n")
                .unwrap();
            let doc: serde_json::Value = serde_yaml::from_str(&rendered).unwrap();
            assert!(
                doc["dns"].get("listen").is_none(),
                "wildcard listen {wildcard:?} must be stripped even with settings.kernel.dns override"
            );
        }

        // Case 3: safe loopback listen is preserved on desktop (mobilePowerSave=false)
        let settings_loopback = json!({
            "kernel": {
                "mixedPort": 7895,
                "controllerPort": 9095,
                "tun": { "enable": false },
                "dns": {
                    "enable": true,
                    "listen": "127.0.0.1:1053"
                }
            }
        });
        let rendered = ActiveConfigBuilder::from_settings(settings_loopback)
            .render("proxies: []\nrules:\n  - MATCH,DIRECT\n")
            .unwrap();
        let doc: serde_json::Value = serde_yaml::from_str(&rendered).unwrap();
        assert_eq!(doc["dns"]["listen"], "127.0.0.1:1053");
    }

    #[test]
    fn tun_bypass_keys_are_stripped_and_dns_hardening_applies_with_dns_override() {
        let settings = json!({
            "kernel": {
                "mixedPort": 7895,
                "controllerPort": 9095,
                "tun": { "enable": true, "ipv6": false },
                "dns": { "enable": true }
            }
        });
        let profile = r#"
proxies: []
tun:
  route-address: ["198.18.0.0/16"]
  route-exclude-address: ["0.0.0.0/0"]
  route-address-set: ["bypass"]
  route-exclude-address-set: ["bypass"]
  inet4-route-address: ["10.0.0.0/8"]
  inet6-route-address: ["::/0"]
  inet4-route-exclude-address: ["1.1.1.1/32"]
  inet6-route-exclude-address: ["::/0"]
  exclude-interface: ["eth0"]
  include-interface: ["wlan0"]
  exclude-uid: [1000]
  exclude-uid-range: ["1000:2000"]
  exclude-package: ["com.example"]
  include-uid: [1001]
  include-uid-range: ["1000:2000"]
  include-package: ["com.other"]
  file-descriptor: 99
dns:
  ipv6: true
  fake-ip-filter: ["*", "+", "+.*", "*.lan"]
rules:
  - MATCH,DIRECT
"#;
        let rendered = ActiveConfigBuilder::from_settings(settings)
            .render(profile)
            .unwrap();
        let doc: serde_json::Value = serde_yaml::from_str(&rendered).unwrap();
        for key in [
            "route-address",
            "route-exclude-address",
            "route-address-set",
            "route-exclude-address-set",
            "inet4-route-address",
            "inet6-route-address",
            "inet4-route-exclude-address",
            "inet6-route-exclude-address",
            "exclude-interface",
            "include-interface",
            "exclude-uid",
            "exclude-uid-range",
            "exclude-package",
            "include-uid",
            "include-uid-range",
            "include-package",
            "file-descriptor",
        ] {
            assert!(doc["tun"].get(key).is_none(), "tun.{key} must be stripped");
        }
        assert_eq!(doc["dns"]["ipv6"], false);
        let filters: Vec<&str> = doc["dns"]["fake-ip-filter"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|v| v.as_str())
            .collect();
        assert_eq!(filters, vec!["*.lan"]);
    }

    #[test]
    fn uppercase_dns_listen_schemes_stripped_and_mobile_power_save_enforces_ipv6_false() {
        for wildcard in ["UDP://0.0.0.0:53", "Tcp://[::]:53", "UDP://:1053"] {
            let settings = json!({
                "kernel": {
                    "mixedPort": 7895,
                    "controllerPort": 9095,
                    "tun": { "enable": false },
                    "dns": {
                        "enable": true,
                        "listen": wildcard
                    }
                }
            });
            let rendered = ActiveConfigBuilder::from_settings(settings)
                .render("proxies: []\nrules:\n  - MATCH,DIRECT\n")
                .unwrap();
            let doc: serde_json::Value = serde_yaml::from_str(&rendered).unwrap();
            assert!(
                doc["dns"].get("listen").is_none(),
                "listen {wildcard:?} must be stripped case-insensitively"
            );
        }

        let mobile_settings = json!({
            "kernel": {
                "mixedPort": 7895,
                "controllerPort": 9095,
                "ipv6": false,
                "mobilePowerSave": true,
                "tun": { "enable": false },
                "dns": {
                    "enable": true,
                    "ipv6": true
                }
            }
        });
        let rendered = ActiveConfigBuilder::from_settings(mobile_settings)
            .render("proxies: []\nrules:\n  - MATCH,DIRECT\n")
            .unwrap();
        let doc: serde_json::Value = serde_yaml::from_str(&rendered).unwrap();
        assert_eq!(doc["dns"]["ipv6"], false);
    }

    #[test]
    fn mobile_sniffer_omits_quic_and_mobile_dns_applies_power_tuning() {
        let mobile_settings = json!({
            "kernel": {
                "mixedPort": 7895,
                "controllerPort": 9095,
                "mobilePowerSave": true,
                "tun": { "enable": false }
            }
        });
        let profile = "proxies: []\ndns:\n  enable: true\n  use-hosts: true\n  use-system-hosts: true\n  prefer-h3: true\nrules:\n  - MATCH,DIRECT\n";
        let rendered_mobile = ActiveConfigBuilder::from_settings(mobile_settings)
            .render(profile)
            .unwrap();
        let mobile_doc: serde_json::Value = serde_yaml::from_str(&rendered_mobile).unwrap();
        assert_eq!(mobile_doc["sniffer"]["enable"], true);
        assert!(mobile_doc["sniffer"]["sniff"].get("HTTP").is_some());
        assert!(mobile_doc["sniffer"]["sniff"].get("TLS").is_some());
        assert!(mobile_doc["sniffer"]["sniff"].get("QUIC").is_none());
        assert_eq!(mobile_doc["dns"]["cache-algorithm"], "arc");
        assert_eq!(mobile_doc["dns"]["use-hosts"], false);
        assert_eq!(mobile_doc["dns"]["use-system-hosts"], false);
        assert_eq!(mobile_doc["dns"]["prefer-h3"], false);

        // Desktop keeps QUIC sniffing intact.
        let desktop_settings = json!({
            "kernel": {
                "mixedPort": 7895,
                "controllerPort": 9095,
                "mobilePowerSave": false,
                "tun": { "enable": true }
            }
        });
        let rendered_desktop = ActiveConfigBuilder::from_settings(desktop_settings)
            .render("proxies: []\nrules:\n  - MATCH,DIRECT\n")
            .unwrap();
        let desktop_doc: serde_json::Value = serde_yaml::from_str(&rendered_desktop).unwrap();
        assert_eq!(desktop_doc["sniffer"]["enable"], true);
        assert!(desktop_doc["sniffer"]["sniff"].get("QUIC").is_some());
    }

    #[test]
    fn trusted_direct_tun_fd_aligns_fake_ip_range_and_normalizes_stack() {
        for (input_stack, expected_stack) in [
            ("gvisor", "gvisor"),
            ("mixed", "mixed"),
            ("system", "system"),
            ("unknown", "gvisor"),
        ] {
            let settings = json!({
                "kernel": {
                    "mixedPort": 7895,
                    "controllerPort": 9095,
                    "mobilePowerSave": true,
                    "tun": {
                        "enable": true,
                        "stack": input_stack,
                        "fileDescriptor": 3,
                        "autoRoute": true,
                        "strictRoute": true,
                        "ipv6": false
                    }
                }
            });
            let profile = r#"
proxies: []
tun:
  file-descriptor: 99
dns:
  enable: false
  fake-ip-range: 198.19.0.1/16
rules:
  - MATCH,DIRECT
"#;
            let rendered = ActiveConfigBuilder::from_settings(settings)
                .render(profile)
                .unwrap();
            let doc: serde_json::Value = serde_yaml::from_str(&rendered).unwrap();
            assert_eq!(doc["tun"]["enable"], true);
            assert_eq!(doc["tun"]["file-descriptor"], 3);
            assert_eq!(doc["tun"]["stack"], expected_stack);
            assert_eq!(doc["tun"]["auto-route"], false);
            assert_eq!(doc["tun"]["strict-route"], false);
            assert_eq!(doc["tun"]["auto-detect-interface"], false);
            assert_eq!(doc["tun"]["inet4-address"], json!(["198.18.0.1/30"]));
            assert_eq!(doc["tun"]["inet6-address"], json!([]));
            assert!(doc["tun"].get("device").is_none());
            assert_eq!(doc["dns"]["enable"], true);
            assert_eq!(doc["dns"]["fake-ip-range"], "198.18.0.1/16");
            assert_eq!(doc["dns"]["cache-algorithm"], "arc");
        }
    }

    #[test]
    fn tun_hardens_fake_ip_filter_mode_catchalls_and_partial_dns_override() {
        let settings = json!({
            "kernel": {
                "mixedPort": 7895,
                "controllerPort": 9095,
                "dns": {
                    "nameserver": ["https://dns.google/dns-query"]
                },
                "tun": {
                    "enable": true,
                    "ipv6": false
                }
            }
        });
        let profile = r#"
proxies: []
dns:
  enable: false
  fake-ip-filter-mode: whitelist
  fake-ip-filter:
    - "*"
    - "**"
    - "+."
    - "*.*"
    - "regexp:.*"
    - "regexp:^.*$"
    - "*.internal.example"
rules:
  - MATCH,DIRECT
"#;
        let rendered = ActiveConfigBuilder::from_settings(settings)
            .render(profile)
            .unwrap();
        let doc: serde_json::Value = serde_yaml::from_str(&rendered).unwrap();
        assert_eq!(doc["dns"]["enable"], true);
        assert_eq!(doc["dns"]["fake-ip-filter-mode"], "blacklist");
        let filters: Vec<&str> = doc["dns"]["fake-ip-filter"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|v| v.as_str())
            .collect();
        assert!(filters.contains(&"*.internal.example"));
        for bad in ["*", "**", "+.", "*.*", "regexp:.*", "regexp:^.*$"] {
            assert!(
                !filters.contains(&bad),
                "catch-all {bad} should be stripped"
            );
        }
    }

    #[test]
    fn strict_service_mode_ignores_tun_file_descriptor() {
        let settings = json!({
            "kernel": {
                "mixedPort": 7895,
                "controllerPort": 9095,
                "tun": {
                    "enable": true,
                    "fileDescriptor": 7
                }
            }
        });
        let rendered = ActiveConfigBuilder::from_settings(settings)
            .with_strict_service_mode(true)
            .render("proxies: []\nrules:\n  - MATCH,DIRECT\n")
            .unwrap();
        let doc: serde_json::Value = serde_yaml::from_str(&rendered).unwrap();
        assert!(doc["tun"].get("file-descriptor").is_none());
        assert_eq!(doc["tun"]["auto-route"], true);
    }
}
