use crate::atomic::write_atomic;
use crate::models::{ProxyGroup, ProxyNode, QuotaHealth, SubscriptionHealth, SubscriptionUserinfo};
use anyhow::{bail, Context, Result};
use base64::{engine::general_purpose, Engine};
use hmac::{Hmac, Mac};
use regex::RegexBuilder;
use reqwest::header::HeaderMap;
use reqwest::Url;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

type HmacSha256 = Hmac<Sha256>;

const BUILTIN_PROXY_NAMES: &[&str] = &[
    "DIRECT",
    "REJECT",
    "REJECT-DROP",
    "PASS",
    "COMPATIBLE",
    "GLOBAL",
];

#[derive(Clone, Debug, Default)]
pub struct SubscriptionMetadata {
    pub provider_name: Option<String>,
    pub user_info: Option<SubscriptionUserinfo>,
    pub server_interval: Option<u32>,
    pub profile_logo: Option<String>,
    pub profile_background: Option<String>,
    pub announce: Option<String>,
    pub support_url: Option<String>,
    pub display_mode: Option<String>,
    pub protocols_hidden: Option<bool>,
    pub device_status: Option<String>,
}

pub fn decode_base64(raw: &str) -> Option<String> {
    let text: String = raw.chars().filter(|ch| !ch.is_whitespace()).collect();
    let text = text.trim_end_matches('=');
    let bytes = general_purpose::STANDARD_NO_PAD
        .decode(text)
        .or_else(|_| general_purpose::URL_SAFE_NO_PAD.decode(text))
        .ok()?;
    let value = String::from_utf8(bytes).ok()?;
    if value.is_empty()
        || value
            .chars()
            .any(|ch| ch.is_control() && !['\n', '\r', '\t'].contains(&ch))
    {
        return None;
    }
    Some(value)
}

fn decode_url(value: &str) -> String {
    urlencoding::decode(value)
        .map(|value| value.into_owned())
        .unwrap_or_else(|_| value.into())
}

fn string<'a>(value: &'a Value, name: &str) -> &'a str {
    value[name].as_str().unwrap_or("")
}

fn number(value: &Value, fallback: u64) -> u64 {
    value
        .as_u64()
        .or_else(|| value.as_str().and_then(|v| v.parse().ok()))
        .unwrap_or(fallback)
}

fn transport(node: &mut Value, network: &str, path: &str, host: &str, service: &str) {
    if network.is_empty() || network == "tcp" {
        return;
    }
    node["network"] = json!(network);
    match network {
        "ws" => {
            node["ws-opts"] = json!({"path": if path.is_empty() { "/" } else { path }});
            if !host.is_empty() {
                node["ws-opts"]["headers"] = json!({"Host": host});
            }
        }
        "grpc" => {
            node["grpc-opts"] = json!({"grpc-service-name": service});
        }
        "h2" => {
            node["h2-opts"] = json!({"path": if path.is_empty() { "/" } else { path }});
            if !host.is_empty() {
                node["h2-opts"]["host"] = json!(host.split(',').map(str::trim).collect::<Vec<_>>());
            }
        }
        "http" => {
            node["http-opts"] = json!({"path": [if path.is_empty() { "/" } else { path }]});
            if !host.is_empty() {
                node["http-opts"]["headers"] = json!({"Host": [host]});
            }
        }
        "httpupgrade" => {
            node["ws-opts"] = json!({
                "path": if path.is_empty() { "/" } else { path },
                "v2ray-http-upgrade": true
            });
            if !host.is_empty() {
                node["ws-opts"]["headers"] = json!({"Host": host});
            }
        }
        "xhttp" | "splithttp" => {
            node["network"] = json!("xhttp");
            node["xhttp-opts"] = json!({"path": if path.is_empty() { "/" } else { path }});
            if !host.is_empty() {
                node["xhttp-opts"]["host"] = json!(host);
            }
        }
        _ => {}
    }
}

pub fn parse_proxy_uri(raw: &str) -> Option<Value> {
    let raw = raw.trim();
    if raw.is_empty() || raw.starts_with('#') {
        return None;
    }
    let (scheme, body) = raw.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();

    if scheme == "vmess" {
        let source: Value = serde_json::from_str(&decode_base64(body)?).ok()?;
        let server = string(&source, "add");
        let server = if server.is_empty() {
            string(&source, "address")
        } else {
            server
        };
        let server = server.trim_matches(['[', ']']);
        let port = number(&source["port"], 0);
        let uuid = string(&source, "id");
        if server.is_empty() || !(1..=65535).contains(&port) || uuid.is_empty() {
            return None;
        }
        let name = decode_url(string(&source, "ps"));
        let cipher = source["scy"]
            .as_str()
            .or_else(|| source["cipher"].as_str())
            .unwrap_or("auto");
        let mut node = json!({
            "name": if name.trim().is_empty() { format!("{}:{}", server, port) } else { name.trim().into() },
            "type": "vmess",
            "server": server,
            "port": port,
            "uuid": uuid,
            "cipher": cipher,
            "alterId": number(&source["aid"], 0),
            "udp": true,
            "tls": source["tls"] == "tls" || source["tls"] == "1" || source["tls"] == true
        });
        if let Some(sni) = source["sni"].as_str().or_else(|| source["host"].as_str()) {
            if !sni.is_empty() {
                node["servername"] = json!(sni);
            }
        }
        if let Some(fp) = source["fp"].as_str() {
            if !fp.is_empty() {
                node["client-fingerprint"] = json!(fp);
            }
        }
        if let Some(alpn) = source["alpn"].as_str() {
            let list: Vec<&str> = alpn.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
            if !list.is_empty() {
                node["alpn"] = json!(list);
            }
        } else if let Some(arr) = source["alpn"].as_array() {
            let list: Vec<&str> = arr
                .iter()
                .filter_map(|v| v.as_str().map(str::trim))
                .filter(|s| !s.is_empty())
                .collect();
            if !list.is_empty() {
                node["alpn"] = json!(list);
            }
        }
        if source["verify_cert"] == false
            || source["allowInsecure"] == true
            || source["allowInsecure"] == "1"
            || source["allowInsecure"] == 1
            || source["skip-cert-verify"] == true
        {
            node["skip-cert-verify"] = json!(true);
        }
        let network = source["net"].as_str().unwrap_or("tcp").to_ascii_lowercase();
        let path = source["path"].as_str().unwrap_or("/");
        transport(
            &mut node,
            &network,
            path,
            string(&source, "host"),
            source["serviceName"]
                .as_str()
                .or_else(|| source["path"].as_str())
                .unwrap_or(""),
        );
        return Some(node);
    }

    if scheme == "ssr" {
        let decoded = decode_base64(body)?;
        let (main_part, query_part) = decoded.split_once("/?").unwrap_or((&decoded, ""));
        // Support bracketed IPv6 (`[2001:db8::1]:port:proto:cipher:obfs:pw`) as well as IPv4/hostnames
        let (server, rest) = if let Some(after_open) = main_part.strip_prefix('[') {
            let (host, tail) = after_open.split_once("]:")?;
            (host, tail)
        } else {
            main_part.split_once(':')?
        };
        let fields: Vec<&str> = rest.split(':').collect();
        if fields.len() < 5 {
            return None;
        }
        let server = server.trim();
        let port = fields[0].parse::<u16>().ok()?;
        let protocol = fields[1].trim();
        let cipher = fields[2].trim();
        let obfs = fields[3].trim();
        let password = decode_base64(fields[4]).unwrap_or_else(|| fields[4].to_string());
        if server.is_empty() || port == 0 || cipher.is_empty() || protocol.is_empty() {
            return None;
        }
        let mut params = HashMap::new();
        for pair in query_part.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                params.insert(k, v);
            }
        }
        let name = params
            .get("remarks")
            .and_then(|v| decode_base64(v))
            .unwrap_or_else(|| format!("{}:{}", server, port));
        let mut node = json!({
            "name": if name.trim().is_empty() { format!("{}:{}", server, port) } else { name.trim().into() },
            "type": "ssr",
            "server": server,
            "port": port,
            "cipher": cipher,
            "password": password,
            "obfs": obfs,
            "protocol": protocol,
            "udp": true
        });
        if let Some(op_raw) = params.get("obfsparam") {
            let op = decode_base64(op_raw).unwrap_or_else(|| (*op_raw).to_string());
            if !op.is_empty() {
                node["obfs-param"] = json!(op);
            }
        }
        if let Some(pp_raw) = params.get("protoparam") {
            let pp = decode_base64(pp_raw).unwrap_or_else(|| (*pp_raw).to_string());
            if !pp.is_empty() {
                node["protocol-param"] = json!(pp);
            }
        }
        return Some(node);
    }

    if scheme == "ss" {
        let (body, name) = body.split_once('#').unwrap_or((body, ""));
        let (main, query) = body.split_once('?').unwrap_or((body, ""));
        let decoded_main;
        let main = if main.contains('@') {
            main
        } else {
            decoded_main = decode_base64(main)?;
            &decoded_main
        };
        let (credentials, endpoint) = main.rsplit_once('@')?;
        let decoded_creds;
        let credentials = if credentials.contains(':') {
            credentials
        } else {
            decoded_creds = decode_base64(credentials)?;
            &decoded_creds
        };
        let (cipher_raw, password_raw) = credentials.split_once(':')?;
        let cipher = decode_url(cipher_raw);
        let password = decode_url(password_raw);
        if cipher.is_empty() || password.is_empty() {
            return None;
        }
        let endpoint = endpoint.split(['?', '#']).next().unwrap_or(endpoint).trim_end_matches('/');
        let (server, port_str) = endpoint.rsplit_once(':')?;
        let port = port_str.parse::<u16>().ok()?;
        if port == 0 {
            return None;
        }
        let server = server.trim_matches(['[', ']']).trim();
        if server.is_empty() {
            return None;
        }
        let name = decode_url(name);
        let mut node = json!({
            "name": if name.trim().is_empty() { format!("{}:{}", server, port) } else { name.trim().into() },
            "type": "ss",
            "server": server,
            "port": port,
            "cipher": cipher,
            "password": password,
            "udp": true
        });
        // SIP002 plugin query support
        if !query.is_empty() {
            for pair in query.split('&') {
                if let Some((k, v)) = pair.split_once('=') {
                    if k == "plugin" {
                        let plugin_raw = decode_url(v);
                        let mut parts = plugin_raw.split(';');
                        if let Some(plugin_name) = parts.next() {
                            let pname = if plugin_name == "simple-obfs" || plugin_name == "obfs-local" {
                                "obfs"
                            } else {
                                plugin_name
                            };
                            node["plugin"] = json!(pname);
                            let mut opts = serde_json::Map::new();
                            for kv in parts {
                                let kv = kv.trim();
                                if kv.is_empty() {
                                    continue;
                                }
                                if let Some((pk, pv)) = kv.split_once('=') {
                                    let mapped_k = match pk {
                                        "obfs" => "mode",
                                        "obfs-host" => "host",
                                        other => other,
                                    };
                                    opts.insert(mapped_k.to_string(), json!(pv));
                                } else {
                                    opts.insert(kv.to_string(), json!(true));
                                }
                            }
                            if pname == "v2ray-plugin" && !opts.contains_key("mode") {
                                opts.insert("mode".to_string(), json!("websocket"));
                            }
                            if !opts.is_empty() {
                                node["plugin-opts"] = Value::Object(opts);
                            }
                        }
                    }
                }
            }
        }
        return Some(node);
    }

    // Handle Hysteria2 port-hopping syntax (e.g. hy2://pw@host:20000-30000/?...) before Url::parse
    let mut hy2_hopping_ports: Option<String> = None;
    let normalized_raw: std::borrow::Cow<'_, str> = if matches!(scheme.as_str(), "hysteria2" | "hy2") {
        let authority_end = body.find(['/', '?', '#']).unwrap_or(body.len());
        let authority = &body[..authority_end];
        if let Some(at_pos) = authority.rfind('@') {
            let after_at = &body[at_pos + 1..];
            let host_port_end = after_at.find(['/', '?', '#']).unwrap_or(after_at.len());
            let host_port = &after_at[..host_port_end];
            let colon_pos = if host_port.starts_with('[') {
                host_port.find("]:").map(|i| i + 1)
            } else {
                host_port.rfind(':')
            };
            if let Some(cpos) = colon_pos {
                let port_spec = &host_port[cpos + 1..];
                let valid_spec = !port_spec.is_empty()
                    && port_spec
                        .chars()
                        .all(|c| c.is_ascii_digit() || matches!(c, ',' | '-'));
                if valid_spec && (port_spec.contains('-') || port_spec.contains(',')) {
                    if let Some(first_port) = port_spec
                        .split([',', '-'])
                        .next()
                        .and_then(|s| s.parse::<u16>().ok())
                        .filter(|&p| p > 0)
                    {
                        hy2_hopping_ports = Some(port_spec.to_string());
                        let mut rebuilt = String::with_capacity(raw.len());
                        rebuilt.push_str(&scheme);
                        rebuilt.push_str("://");
                        rebuilt.push_str(&body[..at_pos + 1]);
                        rebuilt.push_str(&host_port[..cpos + 1]);
                        rebuilt.push_str(&first_port.to_string());
                        rebuilt.push_str(&after_at[host_port_end..]);
                        std::borrow::Cow::Owned(rebuilt)
                    } else {
                        std::borrow::Cow::Borrowed(raw)
                    }
                } else {
                    std::borrow::Cow::Borrowed(raw)
                }
            } else {
                std::borrow::Cow::Borrowed(raw)
            }
        } else {
            std::borrow::Cow::Borrowed(raw)
        }
    } else {
        std::borrow::Cow::Borrowed(raw)
    };

    let url = Url::parse(&normalized_raw).ok()?;
    let server = url.host_str()?.trim_matches(['[', ']']);
    let default_port = match scheme.as_str() {
        "trojan" | "hysteria2" | "hy2" | "hysteria" | "tuic" | "https" | "vless" => 443,
        "wireguard" | "wg" => 51820,
        "http" => 80,
        "socks" | "socks5" | "socks5h" => 1080,
        _ => 0,
    };
    let port = url.port().unwrap_or(default_port);
    if port == 0 || server.is_empty() {
        return None;
    }

    let params: HashMap<String, String> = url
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    let p = |key: &str| params.get(key).map(String::as_str).unwrap_or("");
    let user = decode_url(url.username());
    let name = decode_url(url.fragment().unwrap_or(""));
    let kind = match scheme.as_str() {
        "hy2" => "hysteria2",
        "socks" | "socks5h" => "socks5",
        "https" => "http",
        "wg" => "wireguard",
        _ => &scheme,
    };

    let mut node = json!({
        "name": if name.trim().is_empty() { format!("{}:{}", server, port) } else { name.trim().into() },
        "type": kind,
        "server": server,
        "port": port,
        "udp": true
    });

    match kind {
        "vless" => {
            if user.is_empty() {
                return None;
            }
            node["uuid"] = json!(user);
            if !p("flow").is_empty() {
                node["flow"] = json!(p("flow"));
            }
            let pkt_enc = if !p("packetEncoding").is_empty() {
                p("packetEncoding")
            } else {
                p("packet-encoding")
            };
            if !pkt_enc.is_empty() {
                node["packet-encoding"] = json!(pkt_enc);
            }
            let network = p("type").to_ascii_lowercase();
            transport(&mut node, &network, p("path"), p("host"), p("serviceName"));
            if !p("fp").is_empty() {
                node["client-fingerprint"] = json!(p("fp"));
            }
            if !p("alpn").is_empty() {
                let list: Vec<&str> = p("alpn").split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
                if !list.is_empty() {
                    node["alpn"] = json!(list);
                }
            }
        }
        "tuic" => {
            if user.is_empty() {
                return None;
            }
            node["uuid"] = json!(user);
            if let Some(pw) = url.password() {
                node["password"] = json!(decode_url(pw));
            }
            if !p("congestion_control").is_empty() {
                node["congestion-controller"] = json!(p("congestion_control"));
            }
            if !p("udp_relay_mode").is_empty() {
                node["udp-relay-mode"] = json!(p("udp_relay_mode"));
            }
            if p("disable_sni") == "1" || p("disable_sni") == "true" || p("disable-sni") == "true" {
                node["disable-sni"] = json!(true);
            }
            if !p("alpn").is_empty() {
                let list: Vec<&str> = p("alpn").split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
                if !list.is_empty() {
                    node["alpn"] = json!(list);
                }
            }
        }
        "trojan" => {
            if user.is_empty() {
                return None;
            }
            node["password"] = json!(user);
            let network = p("type").to_ascii_lowercase();
            transport(&mut node, &network, p("path"), p("host"), p("serviceName"));
            if !p("fp").is_empty() {
                node["client-fingerprint"] = json!(p("fp"));
            }
            if !p("alpn").is_empty() {
                let list: Vec<&str> = p("alpn").split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
                if !list.is_empty() {
                    node["alpn"] = json!(list);
                }
            }
        }
        "hysteria2" => {
            if user.is_empty() {
                return None;
            }
            node["password"] = json!(url
                .password()
                .map(|pw| format!("{}:{}", user, decode_url(pw)))
                .unwrap_or(user));
            if !p("obfs").is_empty() && p("obfs") != "none" {
                node["obfs"] = json!(p("obfs"));
                if !p("obfs-password").is_empty() {
                    node["obfs-password"] = json!(p("obfs-password"));
                }
            }
            if !p("mport").is_empty() {
                node["ports"] = json!(p("mport"));
            } else if let Some(ports) = hy2_hopping_ports {
                node["ports"] = json!(ports);
            }
            if !p("up").is_empty() {
                node["up"] = json!(p("up"));
            }
            if !p("down").is_empty() {
                node["down"] = json!(p("down"));
            }
            if !p("pinSHA256").is_empty() {
                node["fingerprint"] = json!(p("pinSHA256"));
            }
            if !p("alpn").is_empty() {
                let list: Vec<&str> = p("alpn").split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
                if !list.is_empty() {
                    node["alpn"] = json!(list);
                }
            }
        }
        "hysteria" => {
            let auth = if !p("auth").is_empty() {
                p("auth").to_string()
            } else {
                user.clone()
            };
            if !auth.is_empty() {
                node["auth-str"] = json!(auth);
            }
            if !p("upmbps").is_empty() {
                node["up"] = json!(format!("{} Mbps", p("upmbps")));
            } else if !p("up").is_empty() {
                node["up"] = json!(p("up"));
            }
            if !p("downmbps").is_empty() {
                node["down"] = json!(format!("{} Mbps", p("downmbps")));
            } else if !p("down").is_empty() {
                node["down"] = json!(p("down"));
            }
            node["protocol"] = json!(if p("protocol").is_empty() { "udp" } else { p("protocol") });
            if !p("obfsParam").is_empty() {
                node["obfs"] = json!(p("obfsParam"));
            }
            if !p("alpn").is_empty() {
                let list: Vec<&str> = p("alpn").split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
                if !list.is_empty() {
                    node["alpn"] = json!(list);
                }
            }
        }
        "wireguard" => {
            let pubkey = if !p("publickey").is_empty() {
                p("publickey")
            } else if !p("public-key").is_empty() {
                p("public-key")
            } else {
                p("pk")
            };
            let addr_param = if !p("address").is_empty() {
                p("address")
            } else {
                p("ip")
            };
            if user.is_empty() || pubkey.is_empty() || addr_param.is_empty() {
                return None;
            }
            node["private-key"] = json!(user);
            node["public-key"] = json!(pubkey);
            for addr in addr_param.split(',') {
                let a = addr.trim().split('/').next().unwrap_or("");
                if a.contains(':') {
                    node["ipv6"] = json!(a);
                } else if !a.is_empty() {
                    node["ip"] = json!(a);
                }
            }
            let psk = if !p("pre-shared-key").is_empty() {
                p("pre-shared-key")
            } else if !p("presharedkey").is_empty() {
                p("presharedkey")
            } else if !p("preshared-key").is_empty() {
                p("preshared-key")
            } else {
                p("psk")
            };
            if !psk.is_empty() {
                node["pre-shared-key"] = json!(psk);
            }
            if !p("mtu").is_empty() {
                if let Ok(mtu) = p("mtu").parse::<u16>() {
                    node["mtu"] = json!(mtu);
                }
            }
            if !p("reserved").is_empty() {
                let cleaned = p("reserved").trim().trim_matches(['[', ']']);
                let res: Vec<u8> = cleaned
                    .split(',')
                    .filter_map(|x| x.trim().parse().ok())
                    .collect();
                if !res.is_empty() {
                    node["reserved"] = json!(res);
                }
            }
        }
        "snell" => {
            let psk = if !user.is_empty() {
                user.as_str()
            } else {
                p("psk")
            };
            if psk.is_empty() {
                return None;
            }
            node["psk"] = json!(psk);
            let ver = p("version").parse::<u8>().unwrap_or(1);
            node["version"] = json!(ver);
            if !p("obfs").is_empty() {
                let mut obfs = json!({ "mode": p("obfs") });
                if !p("obfs-host").is_empty() {
                    obfs["host"] = json!(p("obfs-host"));
                }
                node["obfs-opts"] = obfs;
            }
        }
        "socks5" | "http" => {
            if !user.is_empty() {
                node["username"] = json!(user);
            }
            if let Some(pw) = url.password() {
                node["password"] = json!(decode_url(pw));
            }
            if scheme == "https" {
                node["tls"] = json!(true);
            }
        }
        _ => {}
    }

    let supports_tls_fields = !matches!(kind, "wireguard" | "snell")
        && !(matches!(kind, "socks5" | "http") && scheme != "https");
    if supports_tls_fields {
        let sni = if !p("sni").is_empty() {
            p("sni")
        } else if kind == "vless" {
            p("host")
        } else {
            p("peer")
        };
        if !sni.is_empty() {
            node[if kind == "vless" { "servername" } else { "sni" }] = json!(sni);
        }
        if matches!(p("insecure"), "1" | "true")
            || matches!(p("allowInsecure"), "1" | "true")
            || matches!(p("allow_insecure"), "1" | "true")
            || matches!(p("skip-cert-verify"), "1" | "true")
        {
            node["skip-cert-verify"] = json!(true);
        }
    }
    if kind == "vless" {
        let sec = p("security").to_ascii_lowercase();
        let tls_param = p("tls").to_ascii_lowercase();
        if sec == "reality" {
            if p("pbk").is_empty() {
                return None;
            }
            node["tls"] = json!(true);
            node["reality-opts"] = json!({"public-key": p("pbk")});
            if !p("sid").is_empty() {
                node["reality-opts"]["short-id"] = json!(p("sid"));
            }
        } else if sec == "tls" || matches!(tls_param.as_str(), "1" | "true" | "tls") {
            node["tls"] = json!(true);
        }
    }
    Some(node)
}

fn is_clash_yaml(content: &str) -> bool {
    let Ok(Value::Object(parsed)) = crate::config_builder::parse_yaml_to_json(content) else {
        return false;
    };
    [
        "proxies",
        "proxy-providers",
        "proxy-groups",
        "rule-providers",
        "rules",
    ]
    .iter()
    .any(|key| parsed.contains_key(*key))
}

pub fn convert_subscription(content: &str) -> Result<String> {
    let content = content.strip_prefix('\u{feff}').unwrap_or(content);
    if is_clash_yaml(content) {
        return Ok(content.into());
    }
    let decoded = decode_base64(content);
    if let Some(ref decoded_str) = decoded {
        let cleaned_decoded = decoded_str.strip_prefix('\u{feff}').unwrap_or(decoded_str);
        if is_clash_yaml(cleaned_decoded) {
            return Ok(cleaned_decoded.to_string());
        }
    }
    let candidate = decoded.as_deref().unwrap_or(content);
    let mut nodes: Vec<Value> = candidate.lines().filter_map(parse_proxy_uri).collect();
    if nodes.is_empty() {
        bail!("No supported proxy URIs or Clash configuration found");
    }

    let mut names: Vec<Value> = Vec::with_capacity(nodes.len());
    let mut reserved: HashSet<String> = BUILTIN_PROXY_NAMES
        .iter()
        .map(|s| s.to_ascii_uppercase())
        .collect();
    for node in &nodes {
        reserved.insert(string(node, "name").trim().to_ascii_uppercase());
    }
    let mut seen: HashSet<String> = BUILTIN_PROXY_NAMES
        .iter()
        .map(|s| s.to_ascii_uppercase())
        .collect();
    for node in &mut nodes {
        let base_name = string(node, "name").trim().to_string();
        let mut name = base_name.clone();
        if !seen.insert(name.to_ascii_uppercase()) {
            let mut suffix = 2usize;
            loop {
                let candidate = format!("{} ({})", base_name, suffix);
                let upper = candidate.to_ascii_uppercase();
                if !reserved.contains(&upper) && seen.insert(upper.clone()) {
                    reserved.insert(upper);
                    name = candidate;
                    break;
                }
                suffix += 1;
            }
        }
        node["name"] = json!(name);
        names.push(json!(name));
    }

    let pick_unique_group = |primary: &str, fallback: &str, used: &mut HashSet<String>| -> String {
        if !used.contains(&primary.to_ascii_uppercase()) {
            used.insert(primary.to_ascii_uppercase());
            return primary.to_string();
        }
        if !used.contains(&fallback.to_ascii_uppercase()) {
            used.insert(fallback.to_ascii_uppercase());
            return fallback.to_string();
        }
        let mut idx = 2usize;
        loop {
            let cand = format!("{}-{}", fallback, idx);
            if !used.contains(&cand.to_ascii_uppercase()) {
                used.insert(cand.to_ascii_uppercase());
                return cand;
            }
            idx += 1;
        }
    };
    let select = pick_unique_group("PROXY", "QZYRIUM-PROXY", &mut seen);
    let auto = pick_unique_group("AUTO", "QZYRIUM-AUTO", &mut seen);
    let mut options = vec![json!(auto)];
    options.extend(names.clone());

    Ok(serde_yaml::to_string(&json!({
        "proxies": nodes,
        "proxy-groups": [
            {"name": select, "type": "select", "proxies": options},
            {"name": auto, "type": "url-test", "url": "https://www.gstatic.com/generate_204", "interval": 300, "tolerance": 50, "proxies": names}
        ],
        "rules": [format!("MATCH,{}", select)]
    }))?)
}

fn decode_header_text(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(b64) = trimmed
        .strip_prefix("base64:")
        .or_else(|| trimmed.strip_prefix("BASE64:"))
    {
        if let Some(decoded) = decode_base64(b64) {
            return decoded.trim().to_string();
        }
    }
    decode_url(trimmed).trim().to_string()
}

fn header_str(headers: &HeaderMap, names: &[&str]) -> Option<String> {
    for name in names {
        if let Some(val) = headers.get(*name).and_then(|v| v.to_str().ok()) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

fn parse_content_disposition_filename(cd: &str) -> Option<String> {
    if let Some(idx) = cd.to_ascii_lowercase().find("filename*=") {
        let rest = &cd[idx + 10..];
        let val = rest.split(';').next().unwrap_or("").trim().trim_matches('"');
        let cleaned = val
            .strip_prefix("UTF-8''")
            .or_else(|| val.strip_prefix("utf-8''"))
            .unwrap_or(val);
        let decoded = decode_url(cleaned);
        let stem = decoded
            .trim_end_matches(".yaml")
            .trim_end_matches(".yml")
            .trim();
        if !stem.is_empty() {
            return Some(stem.to_string());
        }
    }
    if let Some(idx) = cd.to_ascii_lowercase().find("filename=") {
        let rest = &cd[idx + 9..];
        let val = rest.split(';').next().unwrap_or("").trim().trim_matches('"');
        let stem = decode_url(val)
            .trim_end_matches(".yaml")
            .trim_end_matches(".yml")
            .trim()
            .to_string();
        if !stem.is_empty() {
            return Some(stem);
        }
    }
    None
}

pub fn parse_metadata(headers: &HeaderMap) -> SubscriptionMetadata {
    let user_info = headers
        .get("subscription-userinfo")
        .and_then(|v| v.to_str().ok())
        .and_then(|raw| {
            let mut ui = SubscriptionUserinfo::default();
            let mut found = false;
            for field in raw.split(';') {
                let Some((name, value)) = field.trim().split_once('=') else {
                    continue;
                };
                let Some(val) = value.trim().parse::<u64>().ok() else {
                    continue;
                };
                match name.trim().to_ascii_lowercase().as_str() {
                    "upload" => {
                        ui.upload = Some(val);
                        found = true;
                    }
                    "download" => {
                        ui.download = Some(val);
                        found = true;
                    }
                    "total" => {
                        ui.total = Some(val);
                        found = true;
                    }
                    "expire" => {
                        ui.expire = Some(val);
                        found = true;
                    }
                    _ => {}
                }
            }
            if found { Some(ui) } else { None }
        });

    let provider_name = header_str(headers, &["profile-title", "x-profile-title"])
        .map(|s| decode_header_text(&s))
        .filter(|s| !s.is_empty())
        .or_else(|| {
            header_str(headers, &["content-disposition"])
                .and_then(|cd| parse_content_disposition_filename(&cd))
        });

    let server_interval = header_str(headers, &["profile-update-interval"])
        .and_then(|s| s.parse::<u32>().ok())
        .map(|hours| hours.clamp(1, 720).saturating_mul(60)); // Mihomo/Clash header is in hours -> minutes

    let profile_logo = header_str(headers, &["profile-logo", "x-profile-logo"])
        .filter(|u| u.starts_with("https://") || u.starts_with("http://") || u.starts_with("data:image/"));

    let profile_background = header_str(
        headers,
        &[
            "profile-background",
            "x-profile-background",
            "page-background",
            "x-page-background",
            "background-image",
            "x-background-image",
        ],
    )
    .and_then(|u| {
        let trimmed = u.trim().to_string();
        crate::background::validate_background_url(&trimmed)
            .ok()
            .map(|parsed| parsed.to_string())
    });

    let announce = header_str(headers, &["announce", "profile-announce", "x-announce"])
        .map(|s| decode_header_text(&s))
        .filter(|s| !s.is_empty());

    let support_url = header_str(headers, &["support-url", "profile-web-page-url"])
        .filter(|u| u.starts_with("https://") || u.starts_with("http://") || u.starts_with("tg://"));

    let display_mode = header_str(
        headers,
        &["display-mode", "x-display-mode", "profile-display-mode"],
    )
    .and_then(|m| match m.to_ascii_lowercase().as_str() {
        "single" | "simple" => Some("single".to_string()),
        "full" => Some("full".to_string()),
        _ => None,
    });

    let protocols_hidden = header_str(
        headers,
        &[
            "protocols-hidden",
            "x-protocols-hidden",
            "profile-protocols-hidden",
        ],
    )
    .map(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes"));

    let device_status = if header_str(headers, &["x-hwid-max-devices-reached"])
        .map(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false)
    {
        Some("limit".to_string())
    } else if header_str(headers, &["x-hwid-not-supported"])
        .map(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false)
    {
        Some("hwid".to_string())
    } else {
        None
    };

    SubscriptionMetadata {
        provider_name,
        user_info,
        server_interval,
        profile_logo,
        profile_background,
        announce,
        support_url,
        display_mode,
        protocols_hidden,
        device_status,
    }
}

/// Extract `#profile-title: ...` comment from YAML content as fallback name.
pub fn extract_yaml_comment_title(content: &str) -> Option<String> {
    for line in content.lines().take(12) {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix('#') {
            let rest = rest.trim();
            if let Some((k, v)) = rest.split_once(':') {
                if k.trim().eq_ignore_ascii_case("profile-title")
                    || k.trim().eq_ignore_ascii_case("name")
                {
                    let name = decode_header_text(v);
                    if !name.is_empty() {
                        return Some(name);
                    }
                }
            }
        }
    }
    None
}

/// Parse `clash://install-config?url=...&name=...`, `clash-meta://...`, `clashmeta://...`,
/// `mihomo://...`, `qzyrium://...` deep links.
pub fn parse_clash_deep_link(raw: &str) -> Option<(String, Option<String>)> {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    if !(lower.starts_with("clash://")
        || lower.starts_with("clash-meta://")
        || lower.starts_with("clashmeta://")
        || lower.starts_with("mihomo://")
        || lower.starts_with("qzyrium://"))
    {
        return None;
    }
    let parsed = Url::parse(trimmed).ok()?;
    let mut sub_url: Option<String> = None;
    let mut name: Option<String> = None;
    for (k, v) in parsed.query_pairs() {
        match k.as_ref() {
            "url" => sub_url = Some(v.into_owned()),
            "name" => {
                let n = v.trim().to_string();
                if !n.is_empty() {
                    name = Some(n);
                }
            }
            _ => {}
        }
    }
    let u = sub_url?;
    if u.starts_with("http://") || u.starts_with("https://") {
        Some((u, name))
    } else {
        None
    }
}

/// Strict heuristic matching Electron's `isProbableSubscriptionUrl` so clipboard auto-detect avoids false positives.
pub fn is_probable_subscription_url(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 2048 || trimmed.contains(char::is_whitespace) {
        return false;
    }
    if parse_clash_deep_link(trimmed).is_some() {
        return true;
    }
    let Ok(parsed) = Url::parse(trimmed) else {
        return false;
    };
    if !matches!(parsed.scheme(), "http" | "https") {
        return false;
    }
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let host_l = host.to_ascii_lowercase();
    if host_l == "localhost"
        || host_l == "127.0.0.1"
        || host_l == "::1"
        || host_l.ends_with(".local")
        || host_l.starts_with("192.168.")
        || host_l.starts_with("10.")
    {
        return false;
    }

    let path_l = parsed.path().to_ascii_lowercase();
    let query_l = parsed.query().unwrap_or("").to_ascii_lowercase();

    // Common subscription markers
    let markers = [
        "/sub/",
        "/sub",
        "/subscribe",
        "/subscription",
        "/clash",
        "/mihomo",
        "/v2ray",
        "/link/",
        "/api/v1/client/subscribe",
        "token=",
        "flag=clash",
        "flag=meta",
        ".yaml",
        ".yml",
    ];
    markers
        .iter()
        .any(|m| path_l.contains(m) || query_l.contains(m))
        || host_l.starts_with("sub.")
        || host_l.contains("vpn")
        || host_l.contains("clash")
}

/// Compute deterministic per-origin HMAC-SHA256 hardware device ID header (`x-hwid`).
pub fn compute_hwid_header(url_str: &str, machine_salt: &str) -> String {
    let origin = Url::parse(url_str)
        .map(|u| match u.port() {
            Some(port) => format!("{}://{}:{}", u.scheme(), u.host_str().unwrap_or(""), port),
            None => format!("{}://{}", u.scheme(), u.host_str().unwrap_or("")),
        })
        .unwrap_or_else(|_| url_str.to_string());
    let mut mac = HmacSha256::new_from_slice(machine_salt.as_bytes())
        .expect("HMAC accepts any key length");
    mac.update(origin.as_bytes());
    hex::encode(mac.finalize().into_bytes())
}

/// Compute subscription quota/expiry health matching Electron's `subscription-health.ts`.
pub fn compute_subscription_health(
    info: &SubscriptionUserinfo,
    runtime_vpn_delta: u64,
) -> SubscriptionHealth {
    let base_used = info
        .upload
        .unwrap_or(0)
        .saturating_add(info.download.unwrap_or(0));
    let used = base_used.saturating_add(runtime_vpn_delta);
    let total = info.total.unwrap_or(0);
    let remaining = total.saturating_sub(used);
    let percent = if total > 0 {
        ((used as f64 / total as f64) * 100.0).clamp(0.0, 100.0)
    } else {
        0.0
    };
    let quota_state = if total > 0 {
        if used >= total {
            Some(QuotaHealth::Exhausted)
        } else if percent >= 90.0 {
            Some(QuotaHealth::Near)
        } else {
            Some(QuotaHealth::Normal)
        }
    } else {
        None
    };

    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let (days_remaining, is_expired, is_expiring_soon) = match info.expire {
        Some(raw_exp) if raw_exp > 0 => {
            let exp_secs = if raw_exp > 10_000_000_000 {
                (raw_exp / 1000) as i64
            } else {
                raw_exp as i64
            };
            let diff = exp_secs - now_secs;
            if diff <= 0 {
                (Some(0), true, false)
            } else {
                let days = (diff + 86399) / 86400;
                (Some(days), false, days <= 3)
            }
        }
        _ => (None, false, false),
    };

    SubscriptionHealth {
        used,
        total,
        remaining,
        percent,
        quota_state,
        days_remaining,
        is_expired,
        is_expiring_soon,
    }
}

/// Deterministic local cache path for a subscription logo URL (e.g. `<logos_dir>/<sha256_16>.<ext>`).
pub fn logo_cache_path(url: &str, logos_dir: &Path) -> PathBuf {
    let mut hasher = Sha256::new();
    hasher.update(url.as_bytes());
    let hash = hex::encode(hasher.finalize());
    let short = &hash[..16];
    let lower = url.to_ascii_lowercase();
    let ext = if lower.starts_with("data:image/svg") || lower.contains(".svg") {
        "svg"
    } else if lower.starts_with("data:image/webp") || lower.contains(".webp") {
        "webp"
    } else if lower.starts_with("data:image/jpeg")
        || lower.starts_with("data:image/jpg")
        || lower.contains(".jpg")
        || lower.contains(".jpeg")
    {
        "jpg"
    } else if lower.starts_with("data:image/gif") || lower.contains(".gif") {
        "gif"
    } else {
        "png"
    };
    logos_dir.join(format!("{}.{}", short, ext))
}

fn validate_logo_payload(bytes: &[u8], is_svg: bool) -> Result<()> {
    if bytes.is_empty() {
        bail!("Empty profile logo payload");
    }
    if is_svg {
        let text = std::str::from_utf8(bytes).context("SVG profile logo is not valid UTF-8")?;
        let lower = text.to_ascii_lowercase();
        if !lower.contains("<svg")
            || lower.contains("<script")
            || lower.contains("javascript:")
            || lower.contains("<foreignobject")
            || lower.contains("onload=")
            || lower.contains("onerror=")
            || lower.contains("onclick=")
        {
            bail!("Rejected unsafe SVG profile logo");
        }
        return Ok(());
    }
    let valid_magic = bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A])
        || bytes.starts_with(&[0xFF, 0xD8, 0xFF])
        || bytes.starts_with(b"GIF87a")
        || bytes.starts_with(b"GIF89a")
        || (bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP")
        || bytes.starts_with(&[0x00, 0x00, 0x01, 0x00]);
    if !valid_magic {
        bail!("Unsupported or invalid image format for profile logo");
    }
    Ok(())
}

/// Download and atomically cache a subscription logo (`https://`, `http://`, or `data:image/...;base64,...`).
pub async fn download_profile_logo(url: &str, logos_dir: &Path) -> Result<PathBuf> {
    const MAX_LOGO_BYTES: usize = 4 * 1024 * 1024;
    let trimmed = url.trim();
    if trimmed.is_empty() {
        bail!("Empty profile logo URL");
    }
    let dest = logo_cache_path(trimmed, logos_dir);
    if dest.exists() {
        if let Ok(meta) = std::fs::metadata(&dest) {
            if meta.len() > 0 {
                return Ok(dest);
            }
        }
    }
    let _ = std::fs::create_dir_all(logos_dir);
    let is_svg = dest
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("svg"));

    let bytes: Vec<u8> = if let Some(rest) = trimmed.strip_prefix("data:image/") {
        let Some((_, b64)) = rest.split_once("base64,") else {
            bail!("Unsupported data:image URI");
        };
        // Reject oversized base64 payloads BEFORE allocating or decoding
        let max_b64_len = (MAX_LOGO_BYTES / 3 + 2) * 4;
        if b64.len() > max_b64_len.saturating_mul(2) {
            bail!("Inline profile logo exceeds 4 MiB limit");
        }
        let cleaned: String = b64.chars().filter(|c| !c.is_whitespace()).collect();
        if cleaned.len() > max_b64_len {
            bail!("Inline profile logo exceeds 4 MiB limit");
        }
        let decoded = general_purpose::STANDARD
            .decode(cleaned.as_bytes())
            .or_else(|_| {
                general_purpose::STANDARD_NO_PAD
                    .decode(cleaned.trim_end_matches('=').as_bytes())
            })?;
        if decoded.len() > MAX_LOGO_BYTES {
            bail!("Inline profile logo exceeds 4 MiB limit");
        }
        decoded
    } else if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
        let initial_url = Url::parse(trimmed).context("Invalid profile logo URL")?;
        let mut current_url = initial_url.clone();
        let mut final_resp = None;
        for hop in 0..=5 {
            let addrs =
                crate::profile_manager::resolve_and_validate_external_url(&current_url, true)
                    .await?;
            let mut builder = reqwest::Client::builder()
                .timeout(Duration::from_secs(10))
                .redirect(reqwest::redirect::Policy::none())
                .no_proxy()
                .user_agent(format!("Qzyrium-clash/{}", env!("CARGO_PKG_VERSION")));
            if let Some(host) = current_url.host_str() {
                if host
                    .trim_matches(['[', ']'])
                    .parse::<std::net::IpAddr>()
                    .is_err()
                {
                    builder = builder.resolve_to_addrs(host, &addrs);
                }
            }
            let client = builder
                .build()
                .context("Failed to create profile logo HTTP client")?;
            let resp = client.get(current_url.clone()).send().await?;
            if resp.status().is_redirection() {
                if hop == 5 {
                    bail!("Too many redirects while fetching profile logo");
                }
                let Some(loc) = resp
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|v| v.to_str().ok())
                else {
                    final_resp = Some(resp);
                    break;
                };
                let next_url = current_url
                    .join(loc)
                    .context("Invalid redirect URL in profile logo response")?;
                if initial_url.scheme() == "https" && next_url.scheme() == "http" {
                    bail!("Refused insecure HTTPS to HTTP redirect for profile logo");
                }
                current_url = next_url;
                continue;
            }
            final_resp = Some(resp);
            break;
        }
        let mut resp = final_resp
            .context("Missing profile logo HTTP response")?
            .error_for_status()?;
        if resp
            .content_length()
            .is_some_and(|n| n as usize > MAX_LOGO_BYTES)
        {
            bail!("Profile logo size out of bounds");
        }
        let mut raw = Vec::new();
        while let Some(chunk) = resp.chunk().await? {
            if raw.len().saturating_add(chunk.len()) > MAX_LOGO_BYTES {
                bail!("Profile logo size out of bounds");
            }
            raw.extend_from_slice(&chunk);
        }
        if raw.is_empty() {
            bail!("Profile logo size out of bounds");
        }
        raw
    } else {
        bail!("Unsupported profile logo URL scheme");
    };

    validate_logo_payload(&bytes, is_svg)?;
    let dest_clone = dest.clone();
    tokio::task::spawn_blocking(move || write_atomic(&dest_clone, &bytes, false))
        .await
        .context("Logo write task panicked")??;
    Ok(dest)
}

fn compile_proxy_filter(pattern: Option<&str>) -> Option<regex::Regex> {
    let raw = pattern?.trim();
    if raw.is_empty() || raw.len() > 500 {
        return None;
    }
    let case_insensitive = raw.contains("(?i)");
    let cleaned = raw.replace("(?i)", "");
    RegexBuilder::new(&cleaned)
        .case_insensitive(case_insensitive)
        .size_limit(256 * 1024)
        .build()
        .ok()
}

/// Parse proxy groups and nodes directly from an active profile's YAML (plus cached proxy-provider files)
/// so the Proxies page displays groups & allows node selection even when Mihomo is offline.
/// Ported 1-to-1 from Electron `src/main/utils/offline-proxies.ts`.
pub fn parse_offline_proxies(
    yaml_str: &str,
    mihomo_run_dir: &Path,
    selected: &HashMap<String, String>,
) -> (Vec<ProxyGroup>, Vec<ProxyNode>) {
    let cleaned = yaml_str.strip_prefix('\u{feff}').unwrap_or(yaml_str);
    let Ok(root) = crate::config_builder::parse_yaml_to_json(cleaned) else {
        return (Vec::new(), Vec::new());
    };
    let Some(root_obj) = root.as_object() else {
        return (Vec::new(), Vec::new());
    };

    let mut nodes_map: HashMap<String, ProxyNode> = HashMap::new();
    let mut inline_names: Vec<String> = Vec::new();
    let mut real_names: Vec<String> = Vec::new();

    let mut add_node = |item: &serde_json::Map<String, Value>, prefix: &str, suffix: &str| -> Option<String> {
        let base_name = item.get("name")?.as_str()?;
        let node_type = item.get("type")?.as_str()?;
        if base_name.is_empty() {
            return None;
        }
        let full_name = if prefix.is_empty() && suffix.is_empty() {
            base_name.to_string()
        } else {
            format!("{}{}{}", prefix, base_name, suffix)
        };
        let udp = item.get("udp").and_then(|v| v.as_bool()).unwrap_or(true);
        let icon = item
            .get("icon")
            .and_then(|v| v.as_str())
            .map(String::from);
        if !nodes_map.contains_key(&full_name) {
            real_names.push(full_name.clone());
        }
        nodes_map.insert(
            full_name.clone(),
            ProxyNode {
                name: full_name.clone(),
                node_type: node_type.to_ascii_uppercase(),
                delay: None,
                udp,
                icon,
                hidden: false,
            },
        );
        Some(full_name)
    };

    if let Some(arr) = root_obj.get("proxies").and_then(|v| v.as_array()) {
        for item in arr {
            if let Some(obj) = item.as_object() {
                if let Some(name) = add_node(obj, "", "") {
                    inline_names.push(name);
                }
            }
        }
    }

    // Parse proxy-providers (inline payload + already-downloaded provider YAML under mihomo_run_dir)
    let mut providers_map: HashMap<String, Vec<String>> = HashMap::new();
    if let Some(prov_obj) = root_obj.get("proxy-providers").and_then(|v| v.as_object()) {
        for (prov_name, prov_val) in prov_obj {
            let Some(p_map) = prov_val.as_object() else {
                continue;
            };
            let override_map = p_map.get("override").and_then(|v| v.as_object());
            let prefix = override_map
                .and_then(|o| o.get("additional-prefix"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let suffix = override_map
                .and_then(|o| o.get("additional-suffix"))
                .and_then(|v| v.as_str())
                .unwrap_or("");

            let mut prov_nodes: Vec<String> = Vec::new();
            if let Some(payload) = p_map.get("payload").and_then(|v| v.as_array()) {
                for item in payload {
                    if let Some(obj) = item.as_object() {
                        if let Some(n) = add_node(obj, prefix, suffix) {
                            prov_nodes.push(n);
                        }
                    }
                }
            }

            if !mihomo_run_dir.as_os_str().is_empty() {
                if let Some(rel_path) = p_map.get("path").and_then(|v| v.as_str()) {
                    let rel = Path::new(rel_path);
                    let has_traversal = rel.is_absolute()
                        || rel.components().any(|c| {
                            matches!(
                                c,
                                std::path::Component::ParentDir
                                    | std::path::Component::RootDir
                                    | std::path::Component::Prefix(_)
                            )
                        });
                    if !has_traversal {
                        let candidate = mihomo_run_dir.join(rel);
                        let confined = match (
                            std::fs::canonicalize(mihomo_run_dir),
                            std::fs::canonicalize(&candidate),
                        ) {
                            (Ok(base), Ok(target)) => target.starts_with(&base),
                            _ => false,
                        };
                        if confined {
                            if let Ok(meta) = std::fs::metadata(&candidate) {
                                if meta.len() <= 8 * 1024 * 1024 {
                                    if let Ok(raw) = std::fs::read_to_string(&candidate) {
                                        if let Ok(parsed) =
                                            crate::config_builder::parse_yaml_to_json(&raw)
                                        {
                                            if let Some(arr) =
                                                parsed.get("proxies").and_then(|v| v.as_array())
                                            {
                                                for item in arr {
                                                    if let Some(obj) = item.as_object() {
                                                        if let Some(n) =
                                                            add_node(obj, prefix, suffix)
                                                        {
                                                            prov_nodes.push(n);
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            providers_map.insert(prov_name.clone(), prov_nodes);
        }
    }

    // Built-in outbounds
    for (name, typ) in [
        ("DIRECT", "Direct"),
        ("REJECT", "Reject"),
        ("REJECT-DROP", "Reject"),
        ("PASS", "Pass"),
        ("COMPATIBLE", "Compatible"),
    ] {
        nodes_map.insert(
            name.to_string(),
            ProxyNode {
                name: name.to_string(),
                node_type: typ.to_string(),
                delay: None,
                udp: true,
                icon: None,
                hidden: false,
            },
        );
    }

    let raw_groups: Vec<&serde_json::Map<String, Value>> = root_obj
        .get("proxy-groups")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_object())
                .filter(|g| g.get("name").and_then(|n| n.as_str()).is_some())
                .collect()
        })
        .unwrap_or_default();

    let group_names: Vec<String> = raw_groups
        .iter()
        .filter_map(|g| g.get("name").and_then(|n| n.as_str()).map(String::from))
        .collect();

    let mut available: HashSet<String> = nodes_map.keys().cloned().collect();
    for gn in &group_names {
        available.insert(gn.clone());
    }

    let mut groups: Vec<ProxyGroup> = Vec::with_capacity(raw_groups.len() + 1);
    let mut has_global = false;

    for g in raw_groups {
        let Some(name) = g.get("name").and_then(|v| v.as_str()).map(String::from) else {
            continue;
        };
        if name.eq_ignore_ascii_case("GLOBAL") {
            has_global = true;
        }
        let raw_type = g.get("type").and_then(|v| v.as_str()).unwrap_or("select");
        let group_type = match raw_type.to_ascii_lowercase().as_str() {
            "select" => "Selector".to_string(),
            "url-test" => "URLTest".to_string(),
            "fallback" => "Fallback".to_string(),
            "load-balance" => "LoadBalance".to_string(),
            "relay" => "Relay".to_string(),
            _ => raw_type.to_string(),
        };

        let include_all = g.get("include-all").and_then(|v| v.as_bool()).unwrap_or(false);
        let include_all_providers = g
            .get("include-all-providers")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let include_all_proxies = g
            .get("include-all-proxies")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

        let mut candidates: Vec<String> = Vec::new();
        if include_all || include_all_providers {
            for plist in providers_map.values() {
                candidates.extend(plist.iter().cloned());
            }
        } else if let Some(use_arr) = g.get("use").and_then(|v| v.as_array()) {
            for u in use_arr {
                if let Some(pname) = u.as_str() {
                    if let Some(plist) = providers_map.get(pname) {
                        candidates.extend(plist.iter().cloned());
                    }
                }
            }
        }
        if include_all || include_all_proxies {
            candidates.extend(inline_names.iter().cloned());
        }

        let inc_re = compile_proxy_filter(g.get("filter").and_then(|v| v.as_str()));
        let exc_re = compile_proxy_filter(g.get("exclude-filter").and_then(|v| v.as_str()));
        let exclude_types: Vec<String> = g
            .get("exclude-type")
            .and_then(|v| v.as_str())
            .map(|s| {
                s.split('|')
                    .map(|p| p.trim().to_ascii_lowercase())
                    .filter(|p| !p.is_empty())
                    .collect()
            })
            .unwrap_or_default();

        let mut seen: HashSet<String> = HashSet::new();
        let mut all: Vec<String> = Vec::new();

        if let Some(explicit) = g.get("proxies").and_then(|v| v.as_array()) {
            for item in explicit {
                if let Some(cname) = item.as_str() {
                    if cname != name && available.contains(cname) && seen.insert(cname.to_string()) {
                        all.push(cname.to_string());
                    }
                }
            }
        }

        for cand in candidates {
            if cand == name || !available.contains(&cand) {
                continue;
            }
            if let Some(ref re) = inc_re {
                if !re.is_match(&cand) {
                    continue;
                }
            }
            if let Some(ref re) = exc_re {
                if re.is_match(&cand) {
                    continue;
                }
            }
            if !exclude_types.is_empty() {
                let ctype = nodes_map
                    .get(&cand)
                    .map(|n| n.node_type.to_ascii_lowercase())
                    .unwrap_or_default();
                if exclude_types.iter().any(|et| et == &ctype) {
                    continue;
                }
            }
            if seen.insert(cand.clone()) {
                all.push(cand);
            }
        }

        let now = selected
            .get(&name)
            .filter(|sel| all.iter().any(|x| x == *sel))
            .cloned()
            .or_else(|| all.first().cloned())
            .unwrap_or_default();

        let hidden = g.get("hidden").and_then(|v| v.as_bool()).unwrap_or(false);
        let icon = g
            .get("icon")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);

        groups.push(ProxyGroup {
            name,
            group_type,
            now,
            all,
            icon,
            hidden,
        });
    }

    if !has_global && (!group_names.is_empty() || !real_names.is_empty()) {
        let mut all: Vec<String> = Vec::new();
        let mut seen = HashSet::new();
        for n in group_names.into_iter().chain(real_names) {
            if seen.insert(n.clone()) {
                all.push(n);
            }
        }
        if seen.insert("DIRECT".to_string()) {
            all.push("DIRECT".to_string());
        }
        let now = selected
            .get("GLOBAL")
            .filter(|sel| all.iter().any(|x| x == *sel))
            .cloned()
            .or_else(|| all.first().cloned())
            .unwrap_or_else(|| "DIRECT".to_string());
        groups.push(ProxyGroup {
            name: "GLOBAL".to_string(),
            group_type: "Selector".to_string(),
            now,
            all,
            icon: None,
            hidden: false,
        });
    }

    let nodes: Vec<ProxyNode> = nodes_map.into_values().collect();
    (groups, nodes)
}

/// Decode exactly one regional-indicator pair, without changing its display text.
pub fn flag_code(flag: &str) -> Option<String> {
    let mut chars = flag.trim_end_matches('\u{fe0f}').chars();
    let pair = [chars.next()?, chars.next()?];
    if chars.next().is_some() || !pair.iter().all(|c| ('\u{1f1e6}'..='\u{1f1ff}').contains(c)) {
        return None;
    }
    Some(pair.map(|c| (b'A' + (c as u32 - 0x1f1e6) as u8) as char).into_iter().collect())
}

pub fn country_flag(code: &str) -> Option<String> {
    if code.len() != 2 || !code.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    code.bytes().map(|b| char::from_u32(0x1f1e6 + u32::from(b.to_ascii_uppercase() - b'A'))).collect()
}

/// Use the same grapheme boundaries and Unicode properties as Electron's emojiParts.
pub fn split_emoji_segments(text: &str) -> Vec<(bool, String)> {
    use unicode_segmentation::UnicodeSegmentation;
    static EMOJI: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"[\p{Extended_Pictographic}\p{Regional_Indicator}\x{20e3}]").unwrap()
    });
    if text.is_empty() {
        return Vec::new();
    }
    if text.is_ascii() || !EMOJI.is_match(text) {
        return vec![(false, text.to_owned())];
    }
    let mut parts = Vec::new();
    let mut start = 0;
    for (offset, cluster) in text.grapheme_indices(true) {
        if EMOJI.is_match(cluster) {
            if start < offset {
                parts.push((false, text[start..offset].to_owned()));
            }
            parts.push((true, cluster.to_owned()));
            start = offset + cluster.len();
        }
    }
    if start < text.len() {
        parts.push((false, text[start..].to_owned()));
    }
    parts
}

/// Hex codepoint filename stem for a Twemoji SVG asset (matching Electron `emojiAsset`).
pub fn emoji_hex_id(emoji: &str) -> String {
    let has_zwj = emoji.contains('\u{200D}');
    emoji
        .chars()
        .filter(|&c| has_zwj || c != '\u{FE0F}')
        .map(|c| format!("{:x}", c as u32))
        .collect::<Vec<_>>()
        .join("-")
}

/// Local cache path for a Twemoji SVG glyph (`<emoji_dir>/<hex>.svg`).
pub fn emoji_cache_path(emoji: &str, emoji_dir: &Path) -> PathBuf {
    emoji_dir.join(format!("{}.svg", emoji_hex_id(emoji)))
}

/// Download and cache a Twemoji SVG glyph matching Electron `lib/emoji.ts`.
pub async fn download_emoji_svg(emoji: &str, emoji_dir: &Path) -> Result<PathBuf> {
    let hex = emoji_hex_id(emoji);
    if hex.is_empty() {
        bail!("Empty emoji codepoints");
    }
    let dest = emoji_dir.join(format!("{}.svg", hex));
    if dest.exists()
        && std::fs::metadata(&dest)
            .map(|m| m.len() > 0)
            .unwrap_or(false)
    {
        return Ok(dest);
    }
    let _ = std::fs::create_dir_all(emoji_dir);
    let url = format!(
        "https://cdn.jsdelivr.net/gh/jdecked/twemoji@16.0.1/assets/svg/{}.svg",
        hex
    );
    static EMOJI_CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    let client = EMOJI_CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .user_agent(format!("Qzyrium-clash/{}", env!("CARGO_PKG_VERSION")))
            .build()
            .expect("Failed to create shared emoji HTTP client")
    });
    let mut resp = client.get(&url).send().await?.error_for_status()?;
    const MAX_EMOJI_BYTES: usize = 512 * 1024;
    if resp
        .content_length()
        .is_some_and(|n| n as usize > MAX_EMOJI_BYTES)
    {
        bail!("Invalid emoji SVG size");
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = resp.chunk().await? {
        if bytes.len().saturating_add(chunk.len()) > MAX_EMOJI_BYTES {
            bail!("Invalid emoji SVG size");
        }
        bytes.extend_from_slice(&chunk);
    }
    if bytes.is_empty() {
        bail!("Invalid emoji SVG size");
    }
    let dest_clone = dest.clone();
    tokio::task::spawn_blocking(move || write_atomic(&dest_clone, &bytes, false))
        .await
        .context("Emoji save task panicked")??;
    Ok(dest)
}

#[cfg(test)]
mod emoji_tests {
    use super::*;

    #[test]
    fn flags_are_whole_graphemes_and_preserve_original_names() {
        let de = country_flag("de").unwrap();
        let jp = country_flag("JP").unwrap();
        let name = format!("A{de}{jp}\u{fe0f} B");
        let parts = split_emoji_segments(&name);
        assert_eq!(parts.len(), 4);
        assert_eq!(parts[1], (true, de));
        assert_eq!(flag_code(&parts[2].1).as_deref(), Some("JP"));
        assert_eq!(emoji_hex_id(&parts[2].1), "1f1ef-1f1f5");
        assert_eq!(parts.into_iter().map(|(_, s)| s).collect::<String>(), name);
        assert!(flag_code("\u{1f1e6}").is_none());
        assert!(country_flag("U1").is_none());
        assert!(country_flag("USA").is_none());
    }

    #[test]
    fn subdivision_flags_zwj_and_keycaps_stay_intact() {
        for emoji in [
            "\u{1f3f4}\u{e0067}\u{e0062}\u{e0065}\u{e006e}\u{e0067}\u{e007f}",
            "\u{1f3f3}\u{fe0f}\u{200d}\u{1f308}",
            "1\u{fe0f}\u{20e3}",
        ] {
            assert_eq!(split_emoji_segments(emoji), vec![(true, emoji.to_owned())]);
        }
        assert_eq!(split_emoji_segments("DE -> JP"), vec![(false, "DE -> JP".into())]);
    }
}
