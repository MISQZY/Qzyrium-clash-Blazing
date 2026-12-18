use super::common::UrlContext;
use serde_json::{json, Value};

pub(super) fn parse(ctx: &UrlContext, node: &mut Value) -> Option<()> {
    let pubkey = ctx.first_non_empty(&["publickey", "public-key", "pk"]);
    let addr_param = ctx.first_non_empty(&["address", "ip"]);
    if ctx.user.is_empty() || pubkey.is_empty() || addr_param.is_empty() {
        return None;
    }
    node["private-key"] = json!(ctx.user);
    node["public-key"] = json!(pubkey);
    for addr in addr_param.split(',') {
        let a = addr.trim().split('/').next().unwrap_or("");
        if a.contains(':') {
            node["ipv6"] = json!(a);
        } else if !a.is_empty() {
            node["ip"] = json!(a);
        }
    }
    let psk = ctx.first_non_empty(&["pre-shared-key", "presharedkey", "preshared-key", "psk"]);
    if !psk.is_empty() {
        node["pre-shared-key"] = json!(psk);
    }
    if !ctx.param("mtu").is_empty() {
        if let Ok(mtu) = ctx.param("mtu").parse::<u16>() {
            node["mtu"] = json!(mtu);
        }
    }
    if !ctx.param("reserved").is_empty() {
        let cleaned = ctx.param("reserved").trim().trim_matches(['[', ']']);
        let res: Vec<u8> = cleaned
            .split(',')
            .filter_map(|x| x.trim().parse().ok())
            .collect();
        if !res.is_empty() {
            node["reserved"] = json!(res);
        }
    }
    Some(())
}
