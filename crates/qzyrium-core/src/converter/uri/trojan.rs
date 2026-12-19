use super::common::{apply_ctx_transport_and_fp, UrlContext};
use serde_json::{json, Value};

pub(super) fn parse(ctx: &UrlContext, node: &mut Value) -> Option<()> {
    if ctx.user.is_empty() {
        return None;
    }
    node["password"] = json!(ctx.user);
    apply_ctx_transport_and_fp(node, ctx);
    Some(())
}
