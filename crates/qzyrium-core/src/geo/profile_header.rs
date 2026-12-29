use crate::models::null_to_default;
use serde::Deserialize;
use std::collections::HashMap;

/// Fast typed YAML header parser that skips the huge `rules:` array completely!
#[derive(Debug, Clone, Default)]
pub struct CachedProfileHeader {
    pub mixed_port: Option<u16>,
    pub log_level: Option<String>,
    pub server_map: HashMap<String, (String, Option<String>)>,
    pub proxy_group_order: Vec<String>,
}

#[derive(Deserialize)]
struct MinimalProxyEntry {
    #[serde(default)]
    name: String,
    #[serde(default)]
    server: String,
    #[serde(rename = "dialer-proxy", default)]
    dialer_proxy: Option<String>,
}

#[derive(Deserialize, Default)]
struct MinimalProviderOverride {
    #[serde(rename = "additional-prefix", default)]
    prefix: String,
    #[serde(rename = "additional-suffix", default)]
    suffix: String,
}

#[derive(Deserialize, Default)]
struct MinimalProxyProvider {
    #[serde(default, deserialize_with = "null_to_default")]
    payload: Vec<MinimalProxyEntry>,
    #[serde(rename = "override", default)]
    override_cfg: Option<MinimalProviderOverride>,
}

#[derive(Deserialize)]
struct MinimalProfileDoc {
    #[serde(rename = "mixed-port", default)]
    mixed_port: Option<u16>,
    #[serde(rename = "log-level", default)]
    log_level: Option<String>,
    #[serde(default, deserialize_with = "null_to_default")]
    proxies: Vec<MinimalProxyEntry>,
    #[serde(
        rename = "proxy-providers",
        default,
        deserialize_with = "null_to_default"
    )]
    proxy_providers: HashMap<String, MinimalProxyProvider>,
}

pub fn parse_profile_header_fast(profile_yaml: &str) -> CachedProfileHeader {
    let cleaned = profile_yaml
        .strip_prefix('\u{feff}')
        .unwrap_or(profile_yaml);
    if cleaned.trim().is_empty() {
        return CachedProfileHeader::default();
    }
    let Ok(val) = crate::config_builder::parse_yaml_top_keys_to_json(
        cleaned,
        &[
            "mixed-port",
            "log-level",
            "proxies",
            "proxy-groups",
            "proxy-providers",
        ],
    ) else {
        return CachedProfileHeader::default();
    };
    let proxy_group_order = val
        .get("proxy-groups")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|item| {
                    item.get("name")
                        .and_then(|n| n.as_str())
                        .filter(|n| !n.is_empty())
                        .map(str::to_owned)
                })
                .collect()
        })
        .unwrap_or_default();
    let Ok(doc) = serde_json::from_value::<MinimalProfileDoc>(val) else {
        return CachedProfileHeader::default();
    };
    let mut server_map = HashMap::with_capacity(doc.proxies.len());
    for p in doc.proxies {
        if !p.name.is_empty() {
            server_map.insert(p.name, (p.server, p.dialer_proxy));
        }
    }
    for prov in doc.proxy_providers.into_values() {
        let prefix = prov
            .override_cfg
            .as_ref()
            .map(|o| o.prefix.as_str())
            .unwrap_or("");
        let suffix = prov
            .override_cfg
            .as_ref()
            .map(|o| o.suffix.as_str())
            .unwrap_or("");
        for p in prov.payload {
            if !p.name.is_empty() {
                let full_name = if prefix.is_empty() && suffix.is_empty() {
                    p.name
                } else {
                    format!("{}{}{}", prefix, p.name, suffix)
                };
                server_map
                    .entry(full_name)
                    .or_insert((p.server, p.dialer_proxy));
            }
        }
    }
    CachedProfileHeader {
        mixed_port: doc.mixed_port,
        log_level: doc.log_level,
        server_map,
        proxy_group_order,
    }
}
