use qzyrium_core::geo::{
    lookup_country_center, parse_profile_header_fast, resolve_globe_chains, LocalGeoIp,
};
use qzyrium_core::models::{ConnectionUsage, GlobePoint, ProxyGroup, ProxyNode, VpnMode};
use serde_json::Value;
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

type CachedServerMap = (u64, HashMap<String, (String, Option<String>)>);
static CACHED_PROFILE_SERVER_MAP: OnceLock<Mutex<Option<CachedServerMap>>> = OnceLock::new();

fn cached_server_map(profile_yaml: &str) -> HashMap<String, (String, Option<String>)> {
    if profile_yaml.trim().is_empty() {
        return HashMap::new();
    }
    let mut hasher = DefaultHasher::new();
    profile_yaml.hash(&mut hasher);
    let key = hasher.finish();
    let lock = CACHED_PROFILE_SERVER_MAP.get_or_init(|| Mutex::new(None));
    if let Ok(guard) = lock.lock() {
        if let Some((cached_key, ref map)) = *guard {
            if cached_key == key {
                return map.clone();
            }
        }
    }
    let map = parse_profile_header_fast(profile_yaml).server_map;
    if let Ok(mut guard) = lock.lock() {
        *guard = Some((key, map.clone()));
    }
    map
}

fn parse_globe_groups(groups_json: &str) -> Vec<ProxyGroup> {
    let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(groups_json) else {
        return Vec::new();
    };
    arr.into_iter()
        .filter_map(|item| {
            let mut group: ProxyGroup = serde_json::from_value(item).ok()?;
            if group.name.is_empty() {
                return None;
            }
            if group.group_type.is_empty() {
                group.group_type = "Selector".to_string();
            }
            group.icon = None;
            Some(group)
        })
        .collect()
}

fn parse_globe_nodes(nodes_json: &str) -> HashMap<String, ProxyNode> {
    let Ok(Value::Object(map)) = serde_json::from_str::<Value>(nodes_json) else {
        return HashMap::new();
    };
    let mut nodes = HashMap::with_capacity(map.len());
    for (k, val) in map {
        if let Ok(mut node) = serde_json::from_value::<ProxyNode>(val) {
            if node.name.is_empty() {
                node.name = k.clone();
            }
            node.icon = None;
            node.hidden = false;
            nodes.insert(k, node);
        }
    }
    nodes
}

fn parse_globe_chains(connections_json: &str) -> HashMap<Vec<String>, usize> {
    let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(connections_json) else {
        return HashMap::new();
    };
    let mut chain_counts = HashMap::new();
    for item in arr {
        if let Ok(conn) = serde_json::from_value::<ConnectionUsage>(item) {
            if let Some(chains) = conn.chains.filter(|c| !c.is_empty()) {
                *chain_counts.entry(chains).or_default() += 1;
            }
        }
    }
    chain_counts
}

fn open_geoip_in_dir(run_dir: &str) -> Option<Arc<LocalGeoIp>> {
    if run_dir.trim().is_empty() {
        return None;
    }
    let base = Path::new(run_dir);
    ["Country.mmdb", "country.mmdb"]
        .into_iter()
        .map(|name| base.join(name))
        .find(|p| p.exists())
        .map(|p| LocalGeoIp::open_cached(&p))
}

#[allow(clippy::too_many_arguments)]
pub fn bridge_resolve_globe_locations(
    profile_yaml: &str,
    run_dir: &str,
    groups_json: &str,
    nodes_json: &str,
    connections_json: &str,
    origin_json: &str,
    fallback_country: &str,
    mode: &str,
    core_running: bool,
) -> String {
    let mut origin: Option<GlobePoint> = if origin_json.trim().is_empty() {
        None
    } else {
        serde_json::from_str::<GlobePoint>(origin_json).ok()
    };
    if origin.is_none() {
        let code = fallback_country.trim().to_ascii_uppercase();
        if let Some((lat, lon)) = lookup_country_center(&code) {
            origin = Some(GlobePoint {
                lat,
                lon,
                label: code.clone(),
                country_code: Some(code),
                city: None,
            });
        }
    }

    let geoip = open_geoip_in_dir(run_dir);
    let server_map = cached_server_map(profile_yaml);
    let groups = parse_globe_groups(groups_json);
    let nodes = parse_globe_nodes(nodes_json);
    let chain_counts = parse_globe_chains(connections_json);
    let active_mode = core_running.then(|| VpnMode::from_str_loose(mode.trim()));

    let locations = resolve_globe_chains(
        origin,
        geoip.as_deref(),
        &server_map,
        &groups,
        &nodes,
        chain_counts
            .iter()
            .map(|(chains, count)| (chains.as_slice(), *count)),
        active_mode,
    );

    serde_json::to_string(&locations).unwrap_or_else(|_| {
        r#"{"origin":null,"routes":[],"pendingNodes":[],"statusNote":null}"#.to_string()
    })
}
