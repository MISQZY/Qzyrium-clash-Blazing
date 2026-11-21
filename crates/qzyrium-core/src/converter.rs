use super::models::SubscriptionUserinfo;
use anyhow::{bail, Result};
use base64::{engine::general_purpose, Engine};
use reqwest::header::HeaderMap;
use reqwest::Url;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, Default)]
pub struct SubscriptionMetadata {
    pub provider_name: Option<String>,
    pub user_info: Option<SubscriptionUserinfo>,
    pub server_interval: Option<u32>,
    pub profile_logo: Option<String>,
}

pub fn decode_base64(raw: &str) -> Option<String> {
    let text: String = raw.chars().filter(|ch| !ch.is_whitespace()).collect();
    let text = text.trim_end_matches('=');
    let bytes = general_purpose::STANDARD_NO_PAD
        .decode(&text)
        .or_else(|_| general_purpose::URL_SAFE_NO_PAD.decode(&text))
        .ok()?;
    let value = String::from_utf8(bytes).ok()?;
    if value.is_empty() || value.chars().any(|ch| ch.is_control() && !['\n', '\r', '\t'].contains(&ch)) {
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
    node["network"] = json!(network);
    match network {
        "ws" => {
            node["ws-opts"] = json!({"path": path});
            if !host.is_empty() {
                node["ws-opts"]["headers"] = json!({"Host": host});
            }
        }
        "grpc" => node["grpc-opts"] = json!({"grpc-service-name": service}),
        "h2" => {
            node["h2-opts"] = json!({"path": path});
            if !host.is_empty() {
                node["h2-opts"]["host"] = json!(host.split(',').map(str::trim).collect::<Vec<_>>());
            }
        }
        "http" => {
            node["http-opts"] = json!({"path": [path]});
            if !host.is_empty() {
                node["http-opts"]["headers"] = json!({"Host": [host]});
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
            "type": "vmess", "server": server, "port": port, "uuid": uuid, "cipher": cipher,
            "alterId": number(&source["aid"], 0), "udp": true,
            "tls": source["tls"] == "tls" || source["tls"] == "1" || source["tls"] == true
        });
        if let Some(sni) = source["sni"].as_str().or_else(|| source["host"].as_str()) {
            node["servername"] = json!(sni);
        }
        if let Some(fp) = source["fp"].as_str() {
            node["client-fingerprint"] = json!(fp);
        }
        let network = source["net"].as_str().unwrap_or("tcp").to_ascii_lowercase();
        let path = source["path"].as_str().unwrap_or("/");
        transport(
            &mut node,
            &network,
            path,
            string(&source, "host"),
            source["path"]
                .as_str()
                .or_else(|| source["serviceName"].as_str())
                .unwrap_or(""),
        );
        return Some(node);
    }

    if scheme == "ss" {
        let (body, name) = body.split_once('#').unwrap_or((body, ""));
        let (main, _) = body.split_once('?').unwrap_or((body, ""));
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
        let (cipher, password) = credentials.split_once(':')?;
        if cipher.is_empty() || password.is_empty() {
            return None;
        }
        let endpoint = endpoint.trim_end_matches('/');
        let (server, port_str) = endpoint.rsplit_once(':')?;
        let port = port_str.parse::<u16>().ok()?;
        if port == 0 {
            return None;
        }
        let server = server.trim_matches(['[', ']']);
        let name = decode_url(name);
        return Some(json!({
            "name": if name.trim().is_empty() { format!("{}:{}", server, port) } else { name.trim().into() },
            "type": "ss", "server": server, "port": port, "cipher": cipher, "password": password, "udp": true
        }));
    }

    let url = Url::parse(raw).ok()?;
    let server = url.host_str()?.trim_matches(['[', ']']);
    let default_port = match scheme.as_str() {
        "trojan" | "hysteria2" | "hy2" | "hysteria" | "tuic" | "https" => 443,
        "wireguard" => 51820,
        "http" => 80,
        "socks" | "socks5" => 1080,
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
        "socks" => "socks5",
        "https" => "http",
        _ => &scheme,
    };

    let mut node = json!({
        "name": if name.trim().is_empty() { format!("{}:{}", server, port) } else { name.trim().into() },
        "type": kind, "server": server, "port": port, "udp": true
    });

    match kind {
        "vless" | "tuic" => {
            if user.is_empty() {
                return None;
            }
            node["uuid"] = json!(user);
        }
        "trojan" | "hysteria2" => {
            if user.is_empty() {
                return None;
            }
            node["password"] = json!(if kind == "hysteria2" {
                url.password()
                    .map(|pw| format!("{}:{}", user, decode_url(pw)))
                    .unwrap_or(user)
            } else {
                user
            });
        }
        _ => {}
    }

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
    if p("insecure") == "1" || p("allowInsecure") == "1" {
        node["skip-cert-verify"] = json!(true);
    }
    if kind == "vless" && ["tls", "reality"].contains(&p("security")) {
        node["tls"] = json!(true);
        if p("security") == "reality" && !p("pbk").is_empty() {
            node["reality-opts"] = json!({"public-key": p("pbk")});
            if !p("sid").is_empty() {
                node["reality-opts"]["short-id"] = json!(p("sid"));
            }
        }
    }
    Some(node)
}

fn is_clash_yaml(content: &str) -> bool {
    let Ok(Value::Object(parsed)) = serde_yaml::from_str::<Value>(content) else {
        return false;
    };
    ["proxies", "proxy-providers", "proxy-groups", "rules"]
        .iter()
        .any(|key| parsed.contains_key(*key))
}

pub fn convert_subscription(content: &str) -> Result<String> {
    if is_clash_yaml(content) {
        return Ok(content.into());
    }
    let decoded = decode_base64(content);
    if let Some(ref decoded_str) = decoded {
        if is_clash_yaml(decoded_str) {
            return Ok(decoded_str.clone());
        }
    }
    let candidate = decoded.as_deref().unwrap_or(content);
    let mut nodes: Vec<Value> = candidate.lines().filter_map(parse_proxy_uri).collect();
    if nodes.is_empty() {
        bail!("No supported proxy URIs or Clash configuration found");
    }

    let mut names: Vec<Value> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for node in &mut nodes {
        let base_name = string(node, "name").trim().to_string();
        let mut name = base_name.clone();
        let mut suffix = 1;
        while !seen.insert(name.clone()) {
            suffix += 1;
            name = format!("{} ({})", base_name, suffix);
        }
        node["name"] = json!(name);
        names.push(json!(name));
    }

    let select = "PROXY";
    let auto = "AUTO";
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

pub fn parse_metadata(headers: &HeaderMap) -> SubscriptionMetadata {
    let mut user_info = SubscriptionUserinfo::default();
    if let Some(raw) = headers.get("subscription-userinfo").and_then(|v| v.to_str().ok()) {
        for field in raw.split(';') {
            let Some((name, value)) = field.trim().split_once('=') else { continue; };
            let Some(val) = value.trim().parse::<u64>().ok() else { continue; };
            match name.trim().to_ascii_lowercase().as_str() {
                "upload" => user_info.upload = Some(val),
                "download" => user_info.download = Some(val),
                "total" => user_info.total = Some(val),
                "expire" => user_info.expire = Some(val),
                _ => {}
            }
        }
    }
    let provider_name = headers
        .get("profile-title")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().to_string());

    SubscriptionMetadata {
        provider_name,
        user_info: Some(user_info),
        server_interval: None,
        profile_logo: None,
    }
}
