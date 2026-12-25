use super::super::decode_url;
use reqwest::Url;
use serde_json::{json, Value};
use std::collections::HashMap;

pub(super) struct UrlContext {
    pub scheme: String,
    pub kind: String,
    pub url: Url,
    pub user: String,
    pub params: HashMap<String, String>,
    pub extra_ports: Option<String>,
}

impl UrlContext {
    pub(super) fn from_url(
        scheme: String,
        kind: String,
        url: Url,
        extra_ports: Option<String>,
    ) -> Self {
        let params: HashMap<String, String> = url
            .query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        let user = decode_url(url.username());
        Self {
            scheme,
            kind,
            url,
            user,
            params,
            extra_ports,
        }
    }

    pub(super) fn param(&self, key: &str) -> &str {
        self.params.get(key).map(String::as_str).unwrap_or("")
    }

    pub(super) fn first_non_empty<'a>(&'a self, keys: &[&str]) -> &'a str {
        for key in keys {
            let val = self.param(key);
            if !val.is_empty() {
                return val;
            }
        }
        ""
    }

    pub(super) fn copy_param(&self, node: &mut Value, query_key: &str, node_key: &str) {
        let val = self.param(query_key);
        if !val.is_empty() {
            node[node_key] = json!(val);
        }
    }

    pub(super) fn is_truthy(&self, key: &str) -> bool {
        matches!(self.param(key), "1" | "true")
    }
}

pub(super) fn base_node(kind: &str, server: &str, port: u16, name: &str) -> Value {
    let display_name = if name.trim().is_empty() {
        format!("{}:{}", server, port)
    } else {
        name.trim().to_string()
    };
    json!({
        "name": display_name,
        "type": kind,
        "server": server,
        "port": port,
        "udp": true
    })
}

pub(super) fn apply_transport(
    node: &mut Value,
    network: &str,
    path: &str,
    host: &str,
    service: &str,
) {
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
            node["network"] = json!("ws");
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

pub(super) fn apply_alpn(node: &mut Value, raw: &str) {
    if raw.is_empty() {
        return;
    }
    let list: Vec<&str> = raw
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if !list.is_empty() {
        node["alpn"] = json!(list);
    }
}

pub(super) fn apply_fingerprint(node: &mut Value, fp: &str) {
    if !fp.is_empty() {
        node["client-fingerprint"] = json!(fp);
    }
}

pub(super) fn apply_ctx_transport_and_fp(node: &mut Value, ctx: &UrlContext) {
    let network = ctx.param("type").to_ascii_lowercase();
    apply_transport(
        node,
        &network,
        ctx.param("path"),
        ctx.param("host"),
        ctx.param("serviceName"),
    );
    apply_fingerprint(node, ctx.param("fp"));
    apply_alpn(node, ctx.param("alpn"));
}

pub(super) fn apply_tls_fields(node: &mut Value, ctx: &UrlContext) {
    let sni = if !ctx.param("sni").is_empty() {
        ctx.param("sni")
    } else if ctx.kind == "vless" {
        ctx.param("host")
    } else {
        ctx.param("peer")
    };
    if !sni.is_empty() {
        node[if ctx.kind == "vless" {
            "servername"
        } else {
            "sni"
        }] = json!(sni);
    }
    if [
        "insecure",
        "allowInsecure",
        "allow_insecure",
        "skip-cert-verify",
    ]
    .iter()
    .any(|k| ctx.is_truthy(k))
    {
        node["skip-cert-verify"] = json!(true);
    }
}
