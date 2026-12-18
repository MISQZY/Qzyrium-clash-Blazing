use super::common::UrlContext;
use serde_json::{json, Value};

pub(super) fn parse(ctx: &UrlContext, node: &mut Value) -> Option<()> {
    let psk = if !ctx.user.is_empty() {
        ctx.user.as_str()
    } else {
        ctx.param("psk")
    };
    if psk.is_empty() {
        return None;
    }
    node["psk"] = json!(psk);
    let ver = ctx.param("version").parse::<u8>().unwrap_or(1);
    node["version"] = json!(ver);
    if !ctx.param("obfs").is_empty() {
        let mut obfs = json!({ "mode": ctx.param("obfs") });
        if !ctx.param("obfs-host").is_empty() {
            obfs["host"] = json!(ctx.param("obfs-host"));
        }
        node["obfs-opts"] = obfs;
    }
    Some(())
}
