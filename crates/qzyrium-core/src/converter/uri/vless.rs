use super::common::{apply_ctx_transport_and_fp, UrlContext};
use serde_json::{json, Value};

pub(super) fn parse(ctx: &UrlContext, node: &mut Value) -> Option<()> {
    if ctx.user.is_empty() {
        return None;
    }
    node["uuid"] = json!(ctx.user);
    ctx.copy_param(node, "flow", "flow");
    let pkt_enc = ctx.first_non_empty(&["packetEncoding", "packet-encoding"]);
    if !pkt_enc.is_empty() {
        node["packet-encoding"] = json!(pkt_enc);
    }
    apply_ctx_transport_and_fp(node, ctx);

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
