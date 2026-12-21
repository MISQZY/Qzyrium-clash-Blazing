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
        .find(|s| s.schemes.contains(&scheme.as_str()))?;

    let port = url.port().unwrap_or(spec.default_port);
    if port == 0 || server.is_empty() {
        return None;
    }

    let kind = spec.kind.to_string();
    let supports_tls_fields = spec.supports_tls_fields;
    let parser: UrlParser = spec.parser;

    let name = decode_url(url.fragment().unwrap_or(""));
    let mut node = base_node(&kind, server, port, &name);
    let ctx = UrlContext::from_url(scheme, kind, url, hy2_hopping_ports);

    parser(&ctx, &mut node)?;
    if supports_tls_fields {
        apply_tls_fields(&mut node, &ctx);
    }

    Some(node)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_schemes_return_none() {
        for raw in [
            "ftp://example.com:21/file",
            "rtsp://example.com:554/stream",
            "file:///etc/passwd",
        ] {
            assert!(parse_proxy_uri(raw).is_none(), "expected None for {raw}");
        }
    }

    #[test]
    fn httpupgrade_maps_network_to_ws_with_upgrade_flag() {
        let node = parse_proxy_uri(
            "vless://11111111-1111-1111-1111-111111111111@example.com:443?type=httpupgrade&path=/up&host=cdn.example.com#HU",
        )
        .expect("valid vless httpupgrade uri");
        assert_eq!(node["network"], "ws");
        assert_eq!(node["ws-opts"]["v2ray-http-upgrade"], true);
        assert_eq!(node["ws-opts"]["path"], "/up");
        assert_eq!(node["ws-opts"]["headers"]["Host"], "cdn.example.com");
    }
}
