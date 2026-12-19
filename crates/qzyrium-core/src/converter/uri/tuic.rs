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
    ctx.copy_param(node, "congestion_control", "congestion-controller");
    ctx.copy_param(node, "udp_relay_mode", "udp-relay-mode");
    if ctx.is_truthy("disable_sni") || ctx.is_truthy("disable-sni") {
        node["disable-sni"] = json!(true);
    }
    apply_alpn(node, ctx.param("alpn"));
    Some(())
}
