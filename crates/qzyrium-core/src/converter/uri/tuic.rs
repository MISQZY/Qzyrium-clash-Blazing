use super::super::decode_url;
use super::common::{apply_alpn, UrlContext};
use serde_json::{json, Value};

pub(super) fn parse(ctx: &UrlContext, node: &mut Value) -> Option<()> {
    if ctx.user.is_empty() {
        return None;
    }
    node["uuid"] = json!(ctx.user);
    if let Some(pw) = ctx.url.password() {
        node["password"] = json!(decode_url(pw));
    }
    if !ctx.param("congestion_control").is_empty() {
        node["congestion-controller"] = json!(ctx.param("congestion_control"));
    }
    if !ctx.param("udp_relay_mode").is_empty() {
        node["udp-relay-mode"] = json!(ctx.param("udp_relay_mode"));
    }
    if ctx.param("disable_sni") == "1"
        || ctx.param("disable_sni") == "true"
        || ctx.param("disable-sni") == "true"
    {
        node["disable-sni"] = json!(true);
    }
    apply_alpn(node, ctx.param("alpn"));
    Some(())
}
