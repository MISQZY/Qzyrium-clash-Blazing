use super::super::decode_url;
use super::common::{apply_alpn, UrlContext};
use serde_json::{json, Value};
use std::borrow::Cow;

/// Handle Hysteria2 port-hopping syntax (e.g. `hy2://pw@host:20000-30000/?...`) before `Url::parse`.
pub(super) fn normalize_hy2_uri<'a>(
    scheme: &str,
    raw: &'a str,
    body: &str,
) -> (Cow<'a, str>, Option<String>) {
    if !matches!(scheme, "hysteria2" | "hy2") {
        return (Cow::Borrowed(raw), None);
    }
    let authority_end = body.find(['/', '?', '#']).unwrap_or(body.len());
    let authority = &body[..authority_end];
    let Some(at_pos) = authority.rfind('@') else {
        return (Cow::Borrowed(raw), None);
    };
    let after_at = &body[at_pos + 1..];
    let host_port_end = after_at.find(['/', '?', '#']).unwrap_or(after_at.len());
    let host_port = &after_at[..host_port_end];
    let colon_pos = if host_port.starts_with('[') {
        host_port.find("]:").map(|i| i + 1)
    } else {
        host_port.rfind(':')
    };
    let Some(cpos) = colon_pos else {
        return (Cow::Borrowed(raw), None);
    };
    let port_spec = &host_port[cpos + 1..];
    let valid_spec = !port_spec.is_empty()
        && port_spec
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, ',' | '-'));
    if !valid_spec || !(port_spec.contains('-') || port_spec.contains(',')) {
        return (Cow::Borrowed(raw), None);
    }
    let Some(first_port) = port_spec
        .split([',', '-'])
        .next()
        .and_then(|s| s.parse::<u16>().ok())
        .filter(|&p| p > 0)
    else {
        return (Cow::Borrowed(raw), None);
    };

    let mut rebuilt = String::with_capacity(raw.len());
    rebuilt.push_str(scheme);
    rebuilt.push_str("://");
    rebuilt.push_str(&body[..at_pos + 1]);
    rebuilt.push_str(&host_port[..cpos + 1]);
    rebuilt.push_str(&first_port.to_string());
    rebuilt.push_str(&after_at[host_port_end..]);
    (Cow::Owned(rebuilt), Some(port_spec.to_string()))
}

pub(super) fn parse_hysteria2(ctx: &UrlContext, node: &mut Value) -> Option<()> {
    if ctx.user.is_empty() {
        return None;
    }
    node["password"] = json!(ctx
        .url
        .password()
        .map(|pw| format!("{}:{}", ctx.user, decode_url(pw)))
        .unwrap_or_else(|| ctx.user.clone()));
    if !ctx.param("obfs").is_empty() && ctx.param("obfs") != "none" {
        node["obfs"] = json!(ctx.param("obfs"));
        if !ctx.param("obfs-password").is_empty() {
            node["obfs-password"] = json!(ctx.param("obfs-password"));
        }
    }
    if !ctx.param("mport").is_empty() {
        node["ports"] = json!(ctx.param("mport"));
    } else if let Some(ref ports) = ctx.extra_ports {
        node["ports"] = json!(ports);
    }
    if !ctx.param("up").is_empty() {
        node["up"] = json!(ctx.param("up"));
    }
    if !ctx.param("down").is_empty() {
        node["down"] = json!(ctx.param("down"));
    }
    if !ctx.param("pinSHA256").is_empty() {
        node["fingerprint"] = json!(ctx.param("pinSHA256"));
    }
    apply_alpn(node, ctx.param("alpn"));
    Some(())
}

pub(super) fn parse_hysteria(ctx: &UrlContext, node: &mut Value) -> Option<()> {
    let auth = if !ctx.param("auth").is_empty() {
        ctx.param("auth").to_string()
    } else {
        ctx.user.clone()
    };
    if !auth.is_empty() {
        node["auth-str"] = json!(auth);
    }
    if !ctx.param("upmbps").is_empty() {
        node["up"] = json!(format!("{} Mbps", ctx.param("upmbps")));
    } else if !ctx.param("up").is_empty() {
        node["up"] = json!(ctx.param("up"));
    }
    if !ctx.param("downmbps").is_empty() {
        node["down"] = json!(format!("{} Mbps", ctx.param("downmbps")));
    } else if !ctx.param("down").is_empty() {
        node["down"] = json!(ctx.param("down"));
    }
    node["protocol"] = json!(if ctx.param("protocol").is_empty() {
        "udp"
    } else {
        ctx.param("protocol")
    });
    if !ctx.param("obfsParam").is_empty() {
        node["obfs"] = json!(ctx.param("obfsParam"));
    }
    apply_alpn(node, ctx.param("alpn"));
    Some(())
}
