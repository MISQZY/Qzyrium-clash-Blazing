use super::super::decode_url;
use super::common::UrlContext;
use serde_json::{json, Value};

pub(super) fn parse(ctx: &UrlContext, node: &mut Value) -> Option<()> {
    if !ctx.user.is_empty() {
        node["username"] = json!(ctx.user);
    }
    if let Some(pw) = ctx.url.password() {
        node["password"] = json!(decode_url(pw));
    }
    if ctx.scheme == "https" {
        node["tls"] = json!(true);
    }
    Some(())
}
