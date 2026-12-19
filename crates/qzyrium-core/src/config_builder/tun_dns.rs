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

fn strip_unsafe_dns_listen(dns_map: &mut serde_json::Map<String, Json>, strip_port_53: bool) {
    let unsafe_listen = dns_map
        .get("listen")
        .and_then(|v| v.as_str())
        .is_some_and(|l| {
            let t = l.trim();
            t.starts_with("0.0.0.0:")
                || t.starts_with("[::]:")
                || t.starts_with(':')
                || (strip_port_53 && t.ends_with(":53"))
        });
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

pub(super) fn apply_tun_and_fakeip(
    settings: &Json,
    doc: &mut Json,
    has_dns_override: bool,
    ipv6: bool,
) {
    let kernel = &settings["kernel"];
    let tun = &kernel["tun"];
    let tun_enable = tun["enable"].as_bool().unwrap_or(false);
    let tun_ipv6 = tun["ipv6"].as_bool().unwrap_or(false);
    let mobile_power_save = kernel["mobilePowerSave"].as_bool().unwrap_or(false);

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
            merge_non_null_fields(&mut tun_map, opts, Some);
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

        apply_resilient_dns(doc, tun);

        // Ensure sniffer is active in TUN mode if user hasn't explicitly disabled it
        if doc.get("sniffer").is_none() {
            doc["sniffer"] = default_sniffer_config();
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
                    if !ipv6 {
                        dns_map.insert("ipv6".to_string(), json!(false));
                    }
                }
            }
            if doc.get("sniffer").is_none() {
                doc["sniffer"] = default_sniffer_config();
            }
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
