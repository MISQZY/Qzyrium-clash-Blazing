use super::super::{decode_base64, decode_url};
use serde_json::{json, Value};
use std::collections::HashMap;

pub(super) fn parse_ssr(body: &str) -> Option<Value> {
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
    Some(node)
}

pub(super) fn parse_ss(body: &str) -> Option<Value> {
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
    let endpoint = endpoint
        .split(['?', '#'])
        .next()
        .unwrap_or(endpoint)
        .trim_end_matches('/');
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
    Some(node)
}
