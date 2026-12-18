use super::super::{decode_base64, decode_url, json_number, json_str};
use super::common::{apply_alpn, apply_fingerprint, apply_transport};
use serde_json::{json, Value};

pub(super) fn parse(body: &str) -> Option<Value> {
    let source: Value = serde_json::from_str(&decode_base64(body)?).ok()?;
    let server = json_str(&source, "add");
    let server = if server.is_empty() {
        json_str(&source, "address")
    } else {
        server
    };
    let server = server.trim_matches(['[', ']']);
    let port = json_number(&source["port"], 0);
    let uuid = json_str(&source, "id");
    if server.is_empty() || !(1..=65535).contains(&port) || uuid.is_empty() {
        return None;
    }
    let name = decode_url(json_str(&source, "ps"));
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
        "alterId": json_number(&source["aid"], 0),
        "udp": true,
        "tls": source["tls"] == "tls" || source["tls"] == "1" || source["tls"] == true
    });
    if let Some(sni) = source["sni"].as_str().or_else(|| source["host"].as_str()) {
        if !sni.is_empty() {
            node["servername"] = json!(sni);
        }
    }
    if let Some(fp) = source["fp"].as_str() {
        apply_fingerprint(&mut node, fp);
    }
    if let Some(alpn) = source["alpn"].as_str() {
        apply_alpn(&mut node, alpn);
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
    apply_transport(
        &mut node,
        &network,
        path,
        json_str(&source, "host"),
        source["serviceName"]
            .as_str()
            .or_else(|| source["path"].as_str())
            .unwrap_or(""),
    );
    Some(node)
}
