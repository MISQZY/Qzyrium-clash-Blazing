mod common;
mod hysteria;
mod shadowsocks;
mod snell;
mod socks_http;
mod trojan;
mod tuic;
mod vless;
mod vmess;
mod wireguard;

use super::decode_url;
use common::{apply_tls_fields, base_node, UrlContext};
use reqwest::Url;
use serde_json::Value;

type RawParser = fn(&str) -> Option<Value>;
type UrlParser = fn(&UrlContext, &mut Value) -> Option<()>;

struct UrlSchemeSpec {
    schemes: &'static [&'static str],
    kind: &'static str,
    default_port: u16,
    supports_tls_fields: bool,
    parser: UrlParser,
}

const RAW_SCHEMES: &[(&str, RawParser)] = &[
    ("vmess", vmess::parse),
    ("ssr", shadowsocks::parse_ssr),
    ("ss", shadowsocks::parse_ss),
];

const URL_SCHEME_SPECS: &[UrlSchemeSpec] = &[
    UrlSchemeSpec {
        schemes: &["vless"],
        kind: "vless",
        default_port: 443,
        supports_tls_fields: true,
        parser: vless::parse,
    },
    UrlSchemeSpec {
        schemes: &["tuic"],
        kind: "tuic",
        default_port: 443,
        supports_tls_fields: true,
        parser: tuic::parse,
    },
    UrlSchemeSpec {
        schemes: &["trojan"],
        kind: "trojan",
        default_port: 443,
        supports_tls_fields: true,
        parser: trojan::parse,
    },
    UrlSchemeSpec {
        schemes: &["hysteria2", "hy2"],
        kind: "hysteria2",
        default_port: 443,
        supports_tls_fields: true,
        parser: hysteria::parse_hysteria2,
    },
    UrlSchemeSpec {
        schemes: &["hysteria"],
        kind: "hysteria",
        default_port: 443,
        supports_tls_fields: true,
        parser: hysteria::parse_hysteria,
    },
    UrlSchemeSpec {
        schemes: &["wireguard", "wg"],
        kind: "wireguard",
        default_port: 51820,
        supports_tls_fields: false,
        parser: wireguard::parse,
    },
    UrlSchemeSpec {
        schemes: &["snell"],
        kind: "snell",
        default_port: 0,
        supports_tls_fields: false,
        parser: snell::parse,
    },
    UrlSchemeSpec {
        schemes: &["socks", "socks5", "socks5h"],
        kind: "socks5",
        default_port: 1080,
        supports_tls_fields: false,
        parser: socks_http::parse,
    },
    UrlSchemeSpec {
        schemes: &["http"],
        kind: "http",
        default_port: 80,
        supports_tls_fields: false,
        parser: socks_http::parse,
    },
    UrlSchemeSpec {
        schemes: &["https"],
        kind: "http",
        default_port: 443,
        supports_tls_fields: true,
        parser: socks_http::parse,
    },
];

fn noop_url_parser(_ctx: &UrlContext, _node: &mut Value) -> Option<()> {
    Some(())
}

pub fn parse_proxy_uri(raw: &str) -> Option<Value> {
    let raw = raw.trim();
    if raw.is_empty() || raw.starts_with('#') {
        return None;
    }
    let (scheme, body) = raw.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();

    if let Some((_, parser)) = RAW_SCHEMES.iter().find(|(s, _)| *s == scheme) {
        return parser(body);
    }

    let (normalized_raw, hy2_hopping_ports) = hysteria::normalize_hy2_uri(&scheme, raw, body);
    let url = Url::parse(&normalized_raw).ok()?;
    let server = url.host_str()?.trim_matches(['[', ']']);

    let spec = URL_SCHEME_SPECS
        .iter()
        .find(|s| s.schemes.contains(&scheme.as_str()));

    let default_port = spec.map(|s| s.default_port).unwrap_or(0);
    let port = url.port().unwrap_or(default_port);
    if port == 0 || server.is_empty() {
        return None;
    }

    let kind = spec.map(|s| s.kind).unwrap_or(scheme.as_str()).to_string();
    let supports_tls_fields = spec.map(|s| s.supports_tls_fields).unwrap_or(true);
    let parser: UrlParser = spec.map(|s| s.parser).unwrap_or(noop_url_parser);

    let name = decode_url(url.fragment().unwrap_or(""));
    let mut node = base_node(&kind, server, port, &name);
    let ctx = UrlContext::from_url(scheme, kind, url, hy2_hopping_ports);

    parser(&ctx, &mut node)?;
    if supports_tls_fields {
        apply_tls_fields(&mut node, &ctx);
    }

    Some(node)
}
