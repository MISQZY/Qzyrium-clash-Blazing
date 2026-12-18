use super::common::{apply_alpn, apply_fingerprint, apply_transport, UrlContext};
use serde_json::{json, Value};

pub(super) fn parse(ctx: &UrlContext, node: &mut Value) -> Option<()> {
    if ctx.user.is_empty() {
        return None;
    }
    node["password"] = json!(ctx.user);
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
    Some(())
}
