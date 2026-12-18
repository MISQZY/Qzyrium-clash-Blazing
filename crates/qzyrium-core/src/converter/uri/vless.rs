use super::common::{apply_alpn, apply_fingerprint, apply_transport, UrlContext};
use serde_json::{json, Value};

pub(super) fn parse(ctx: &UrlContext, node: &mut Value) -> Option<()> {
    if ctx.user.is_empty() {
        return None;
    }
    node["uuid"] = json!(ctx.user);
    if !ctx.param("flow").is_empty() {
        node["flow"] = json!(ctx.param("flow"));
    }
    let pkt_enc = ctx.first_non_empty(&["packetEncoding", "packet-encoding"]);
    if !pkt_enc.is_empty() {
        node["packet-encoding"] = json!(pkt_enc);
    }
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

    let sec = ctx.param("security").to_ascii_lowercase();
    let tls_param = ctx.param("tls").to_ascii_lowercase();
    if sec == "reality" {
        if ctx.param("pbk").is_empty() {
            return None;
        }
        node["tls"] = json!(true);
        node["reality-opts"] = json!({"public-key": ctx.param("pbk")});
        if !ctx.param("sid").is_empty() {
            node["reality-opts"]["short-id"] = json!(ctx.param("sid"));
        }
    } else if sec == "tls" || matches!(tls_param.as_str(), "1" | "true" | "tls") {
        node["tls"] = json!(true);
    }
    Some(())
}
