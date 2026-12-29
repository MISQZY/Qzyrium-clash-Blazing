use super::countries::{guess_country_from_name, lookup_country_center};
use super::mmdb::LocalGeoIp;
use super::DEFAULT_GEOIP_LOOKUP_URL;
use crate::models::{
    ConnectionItem, GlobeLocations, GlobePoint, GlobeRoute, ProxyGroup, ProxyNode,
};
use crate::net::{build_client, read_response_capped, HttpClientOpts};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const MAX_ORIGIN_JSON_BYTES: usize = 256 * 1024;
const MAX_ORIGIN_CACHE_BYTES: u64 = 16 * 1024;
const MAX_FUTURE_CLOCK_SKEW_SECS: u64 = 300;

pub const GLOBE_ORIGIN_CACHE_FILE: &str = "globe-origin.json";
pub const GLOBE_ORIGIN_CACHE_TTL: Duration = Duration::from_secs(12 * 3600);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CachedGlobeOrigin {
    pub point: GlobePoint,
    pub fetched_at_unix: u64,
}

fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn is_valid_globe_point(point: &GlobePoint) -> bool {
    point.lat.is_finite()
        && point.lon.is_finite()
        && (-90.0..=90.0).contains(&point.lat)
        && (-180.0..=180.0).contains(&point.lon)
        && !point.label.trim().is_empty()
}

/// Load the last persisted direct client origin from `<data_dir>/globe-origin.json`.
pub fn load_cached_globe_origin(data_dir: &Path) -> Option<CachedGlobeOrigin> {
    let path = data_dir.join(GLOBE_ORIGIN_CACHE_FILE);
    let meta = std::fs::symlink_metadata(&path).ok()?;
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > MAX_ORIGIN_CACHE_BYTES {
        return None;
    }
    let bytes = std::fs::read(&path).ok()?;
    let cached: CachedGlobeOrigin = serde_json::from_slice(&bytes).ok()?;
    if !is_valid_globe_point(&cached.point) || cached.fetched_at_unix == 0 {
        return None;
    }
    Some(cached)
}

/// Return true if a cached direct origin is still within `max_age` (and not unreasonably in the future).
pub fn is_cached_origin_fresh(cached: &CachedGlobeOrigin, max_age: Duration) -> bool {
    let now = unix_now_secs();
    if cached.fetched_at_unix == 0
        || cached.fetched_at_unix > now.saturating_add(MAX_FUTURE_CLOCK_SKEW_SECS)
    {
        return false;
    }
    now.saturating_sub(cached.fetched_at_unix) <= max_age.as_secs()
}

/// Atomically persist a verified direct client origin to `<data_dir>/globe-origin.json`.
pub fn save_cached_globe_origin(data_dir: &Path, point: &GlobePoint) -> anyhow::Result<()> {
    if !is_valid_globe_point(point) {
        anyhow::bail!("Refusing to cache invalid globe origin coordinates");
    }
    let payload = CachedGlobeOrigin {
        point: point.clone(),
        fetched_at_unix: unix_now_secs(),
    };
    let bytes = serde_json::to_vec(&payload)?;
    crate::atomic::write_atomic(&data_dir.join(GLOBE_ORIGIN_CACHE_FILE), &bytes, false)
}

async fn fetch_json_capped(client: &Client, url: &str) -> Option<Value> {
    let resp = client.get(url).send().await.ok()?;
    let bytes = read_response_capped(resp, MAX_ORIGIN_JSON_BYTES)
        .await
        .ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn parse_origin_point(val: &Value, country_key: &str) -> Option<GlobePoint> {
    let (lat, lon) = (val["latitude"].as_f64()?, val["longitude"].as_f64()?);
    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
        return None;
    }
    let city = val["city"].as_str().map(String::from);
    let country = val[country_key].as_str().map(String::from);
    let code = val["country_code"].as_str().map(|s| s.to_ascii_uppercase());
    let label = match (&city, &country) {
        (Some(ci), Some(co)) if !ci.is_empty() => format!("{}, {}", ci, co),
        (_, Some(co)) => co.clone(),
        _ => code.clone().unwrap_or_else(|| "Origin".to_string()),
    };
    Some(GlobePoint {
        lat: lat as f32,
        lon: lon as f32,
        label,
        country_code: code,
        city,
    })
}

async fn fetch_origin_with_client(
    client: &Client,
    primary_url: &str,
    fallback_url: &str,
) -> Option<GlobePoint> {
    if let Some(val) = fetch_json_capped(client, primary_url).await {
        if val["success"].as_bool().unwrap_or(false) {
            if let Some(pt) = parse_origin_point(&val, "country") {
                return Some(pt);
            }
        }
    }

    if let Some(val) = fetch_json_capped(client, fallback_url).await {
        if let Some(pt) = parse_origin_point(&val, "country_name") {
            return Some(pt);
        }
    }

    None
}

/// Resolve user's real direct origin geolocation (using ipwho.is / ipapi.co without proxy).
pub async fn fetch_direct_origin() -> Option<GlobePoint> {
    fetch_direct_origin_via(None).await
}

/// Resolve user's real direct origin geolocation, optionally routing through an authenticated
/// loopback Mihomo `proxy: DIRECT` HTTP listener so requests bypass active TUN & Global mode.
pub async fn fetch_direct_origin_via(direct_proxy_url: Option<&str>) -> Option<GlobePoint> {
    let trimmed_proxy = direct_proxy_url.map(str::trim).filter(|s| !s.is_empty());
    if let Some(proxy_url) = trimmed_proxy {
        let client = build_client(HttpClientOpts {
            user_agent: None,
            timeout: Some(Duration::from_secs(6)),
            proxy_url: Some(proxy_url),
            no_proxy: false,
            allow_idle_pool: false,
            ..Default::default()
        })
        .ok()?;
        return fetch_origin_with_client(
            &client,
            DEFAULT_GEOIP_LOOKUP_URL,
            "https://ipapi.co/json/",
        )
        .await;
    }

    static DIRECT_CLIENT: OnceLock<Option<Client>> = OnceLock::new();
    let client = DIRECT_CLIENT
        .get_or_init(|| {
            build_client(HttpClientOpts {
                user_agent: None,
                timeout: Some(Duration::from_secs(6)),
                no_proxy: true,
                ..Default::default()
            })
            .ok()
        })
        .as_ref()?;

    fetch_origin_with_client(client, DEFAULT_GEOIP_LOOKUP_URL, "https://ipapi.co/json/").await
}

pub fn resolve_globe_locations_for_mode(
    origin: Option<GlobePoint>,
    geoip: Option<&LocalGeoIp>,
    server_map: &HashMap<String, (String, Option<String>)>,
    groups: &[ProxyGroup],
    nodes: &HashMap<String, ProxyNode>,
    connections: &[ConnectionItem],
    active_mode: Option<crate::VpnMode>,
) -> GlobeLocations {
    resolve_globe_chains(
        origin,
        geoip,
        server_map,
        groups,
        nodes,
        connections.iter().map(|c| (c.chains.as_slice(), 1)),
        active_mode,
    )
}

fn is_non_tunnel_outbound(name: &str) -> bool {
    name.is_empty()
        || crate::models::is_builtin_outbound(name)
        || matches!(
            name.to_ascii_uppercase().as_str(),
            "REJECTDROP" | "PASS-RULE" | "PASSRULE" | "PATHRULE" | "DNS" | "DNS-OUT"
        )
}

fn is_tunnel_node(name: &str, groups: &[ProxyGroup], nodes: &HashMap<String, ProxyNode>) -> bool {
    !is_non_tunnel_outbound(name)
        && !groups.iter().any(|g| g.name == name)
        && !nodes.get(name).is_some_and(|node| {
            !node.node_type.is_empty() && is_non_tunnel_outbound(&node.node_type)
        })
}

fn expand_dialer_chain(
    mut path: Vec<String>,
    server_map: &HashMap<String, (String, Option<String>)>,
    groups: &[ProxyGroup],
    nodes: &HashMap<String, ProxyNode>,
) -> Vec<String> {
    if path.len() == 1 {
        // A dialer may be absent from the live chain. Follow its upstreams once.
        while path.len() < 10 {
            let Some(last) = path.last() else {
                break;
            };
            let Some((_, Some(upstream))) = server_map.get(last) else {
                break;
            };
            let leaf = resolve_leaf_node(upstream, groups, 0);
            if !is_tunnel_node(&leaf, groups, nodes) || path.contains(&leaf) {
                break;
            }
            path.push(leaf);
        }
        path.reverse();
    }
    path
}

fn collect_ranked_globe_paths<'a>(
    mode: crate::VpnMode,
    server_map: &HashMap<String, (String, Option<String>)>,
    groups: &[ProxyGroup],
    nodes: &HashMap<String, ProxyNode>,
    connections: impl ExactSizeIterator<Item = (&'a [String], usize)>,
) -> (Vec<(Vec<String>, usize)>, bool) {
    let mut counts = HashMap::<Vec<String>, usize>::new();
    let mut add = |path: Vec<String>, count: usize| {
        let expanded = expand_dialer_chain(path, server_map, groups, nodes);
        if !expanded.is_empty() {
            *counts.entry(expanded).or_default() += count;
        }
    };

    let has_connections = connections.len() > 0;
    for (chains, count) in connections {
        // Mihomo reports exit first, followed by upstream nodes and group selectors.
        let path = chains
            .iter()
            .enumerate()
            .rev()
            .filter(|(i, name)| {
                (*i == 0 || nodes.contains_key(*name) || server_map.contains_key(*name))
                    && is_tunnel_node(name, groups, nodes)
            })
            .map(|(_, name)| name.clone())
            .collect();
        add(path, count);
    }

    let mut candidate_groups: Vec<&ProxyGroup> = groups
        .iter()
        .filter(|group| {
            group.name.eq_ignore_ascii_case("GLOBAL") == (mode == crate::VpnMode::Global)
                && (!group.hidden || mode == crate::VpnMode::Global)
        })
        .collect();
    candidate_groups.sort_by_key(|g| crate::models::proxy_group_priority_tier(g));
    for group in candidate_groups {
        let leaf = resolve_leaf_node(&group.now, groups, 0);
        if is_tunnel_node(&leaf, groups, nodes) {
            add(vec![leaf], 0);
            break;
        }
    }

    let mut ranked: Vec<_> = counts.into_iter().collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    (ranked, has_connections)
}

fn build_globe_routes(
    origin: Option<&GlobePoint>,
    geoip: Option<&LocalGeoIp>,
    server_map: &HashMap<String, (String, Option<String>)>,
    nodes: &HashMap<String, ProxyNode>,
    ranked: &[(Vec<String>, usize)],
) -> (Vec<GlobeRoute>, Vec<String>) {
    let mut routes = Vec::new();
    let mut pending_nodes = Vec::new();
    let mut chained = std::collections::HashSet::new();

    for (path, count) in ranked.iter().take(12) {
        let Some(from) = origin else {
            for name in path {
                if !pending_nodes.contains(name) {
                    pending_nodes.push(name.clone());
                }
            }
            continue;
        };
        let mut located = Vec::new();
        for name in path {
            if let Some(point) = resolve_node_point(name, server_map, geoip) {
                located.push((name, point));
            } else if !pending_nodes.contains(name) {
                pending_nodes.push(name.clone());
            }
        }
        let Some((exit, to)) = located.pop() else {
            continue;
        };
        let names: Vec<_> = located
            .iter()
            .map(|(name, _)| name.as_str())
            .chain(std::iter::once(exit.as_str()))
            .collect();
        if names.len() > 1 {
            chained.extend(names.iter().copied());
        }
        let id = serde_json::to_string(&names).unwrap_or_else(|_| names.join("|"));
        if routes.iter().any(|r: &GlobeRoute| r.id == id) {
            continue;
        }
        routes.push(GlobeRoute {
            id,
            name: names.join(" → "),
            color_index: routes.len(),
            from: from.clone(),
            to,
            is_chain_segment: !located.is_empty(),
            hops: located.into_iter().map(|(_, point)| point).collect(),
            delay: nodes.get(exit).and_then(|n| n.delay).filter(|&d| d > 0),
            active_connections: *count,
        });
    }
    routes.retain(|route| route.is_chain_segment || !chained.contains(route.name.as_str()));
    for (i, route) in routes.iter_mut().enumerate() {
        route.color_index = i;
    }
    (routes, pending_nodes)
}

fn globe_status_note(
    has_origin: bool,
    has_routes: bool,
    has_ranked: bool,
    has_connections: bool,
    geoip: Option<&LocalGeoIp>,
) -> Option<String> {
    if !has_origin {
        Some("originUnavailable".into())
    } else if has_routes {
        None
    } else if !has_ranked && has_connections {
        Some("direct".into())
    } else if geoip.is_some_and(|g| g.is_available()) {
        Some("locating".into())
    } else {
        Some("geoipUnavailable".into())
    }
}

pub fn resolve_globe_chains<'a>(
    origin: Option<GlobePoint>,
    geoip: Option<&LocalGeoIp>,
    server_map: &HashMap<String, (String, Option<String>)>,
    groups: &[ProxyGroup],
    nodes: &HashMap<String, ProxyNode>,
    connections: impl ExactSizeIterator<Item = (&'a [String], usize)>,
    active_mode: Option<crate::VpnMode>,
) -> GlobeLocations {
    let Some(mode) = active_mode else {
        return GlobeLocations {
            origin,
            ..Default::default()
        };
    };
    if mode == crate::VpnMode::Direct {
        return GlobeLocations {
            origin,
            status_note: Some("direct".into()),
            ..Default::default()
        };
    }

    let (ranked, has_connections) =
        collect_ranked_globe_paths(mode, server_map, groups, nodes, connections);
    let (routes, pending_nodes) =
        build_globe_routes(origin.as_ref(), geoip, server_map, nodes, &ranked);
    let status_note = globe_status_note(
        origin.is_some(),
        !routes.is_empty(),
        !ranked.is_empty(),
        has_connections,
        geoip,
    );
    GlobeLocations {
        origin,
        routes,
        pending_nodes,
        status_note,
    }
}

fn resolve_leaf_node(name: &str, groups: &[ProxyGroup], depth: usize) -> String {
    if depth > 6 {
        return name.to_string();
    }
    if let Some(g) = groups.iter().find(|g| g.name == name) {
        if !g.now.is_empty() && g.now != name {
            return resolve_leaf_node(&g.now, groups, depth + 1);
        }
    }
    name.to_string()
}

fn resolve_node_point(
    node_name: &str,
    server_map: &HashMap<String, (String, Option<String>)>,
    geoip: Option<&LocalGeoIp>,
) -> Option<GlobePoint> {
    if let Some((server, _)) = server_map.get(node_name) {
        if let Some(g) = geoip {
            if let Some(mut pt) = g.lookup_ip(server) {
                if pt.label.is_empty() {
                    pt.label = node_name.to_string();
                }
                return Some(pt);
            }
        }
    }

    if let Some(cc) = guess_country_from_name(node_name) {
        if let Some((lat, lon)) = lookup_country_center(&cc) {
            return Some(GlobePoint {
                lat,
                lon,
                label: cc.clone(),
                country_code: Some(cc),
                city: None,
            });
        }
    }
    None
}

#[cfg(test)]
mod globe_tests {
    use super::*;
    use crate::VpnMode;

    fn connection(names: &[&str]) -> ConnectionItem {
        ConnectionItem {
            chains: names.iter().map(|name| name.to_string()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn chain_names_follow_entry_to_exit_and_skip_selectors() {
        let servers = HashMap::from([("Berlin".into(), ("".into(), None))]);
        let connections = [
            connection(&["Tokyo", "Berlin", "Selector"]),
            connection(&["Tokyo", "Berlin", "Selector"]),
            connection(&["Berlin"]),
        ];
        let result = resolve_globe_locations_for_mode(
            Some(GlobePoint::default()),
            None,
            &servers,
            &[],
            &HashMap::new(),
            &connections,
            Some(VpnMode::Rule),
        );
        assert_eq!(result.routes.len(), 1);
        let route = &result.routes[0];
        assert_eq!(route.name, "Berlin → Tokyo");
        assert_eq!(route.hops.len(), 1);
        assert_eq!(route.active_connections, 2);
        assert!(result.pending_nodes.is_empty());
    }

    #[test]
    fn pending_names_survive_missing_origin_and_exclude_builtins() {
        let connections = [
            connection(&["Tunnel A"]),
            connection(&["DIRECT"]),
            connection(&["DNS-OUT"]),
        ];
        for origin in [None, Some(GlobePoint::default())] {
            let result = resolve_globe_locations_for_mode(
                origin,
                None,
                &HashMap::new(),
                &[],
                &HashMap::new(),
                &connections,
                Some(VpnMode::Rule),
            );
            assert_eq!(result.pending_nodes, ["Tunnel A"]);
            assert!(result.routes.is_empty());
        }
    }

    #[test]
    fn selected_dialer_chain_is_cycle_safe_and_hidden_in_direct_mode() {
        let servers = HashMap::from([
            ("Tokyo".into(), ("".into(), Some("Berlin".into()))),
            ("Berlin".into(), ("".into(), Some("Tokyo".into()))),
        ]);
        let groups = [ProxyGroup {
            name: "GLOBAL".into(),
            now: "Tokyo".into(),
            ..Default::default()
        }];
        let resolve = |mode| {
            resolve_globe_locations_for_mode(
                Some(GlobePoint::default()),
                None,
                &servers,
                &groups,
                &HashMap::new(),
                &[],
                Some(mode),
            )
        };
        assert_eq!(resolve(VpnMode::Global).routes[0].name, "Berlin → Tokyo");
        assert!(resolve(VpnMode::Direct).routes.is_empty());
    }

    #[test]
    fn color_index_is_contiguous_after_pruning_chained_single_node() {
        let servers = HashMap::from([("Berlin".into(), ("".into(), None))]);
        let connections = [
            connection(&["Berlin"]),
            connection(&["Berlin"]),
            connection(&["Berlin"]),
            connection(&["Tokyo", "Berlin", "Selector"]),
            connection(&["Tokyo", "Berlin", "Selector"]),
            connection(&["Paris"]),
        ];
        let result = resolve_globe_locations_for_mode(
            Some(GlobePoint::default()),
            None,
            &servers,
            &[],
            &HashMap::new(),
            &connections,
            Some(VpnMode::Rule),
        );
        assert_eq!(result.routes.len(), 2);
        let indices: Vec<usize> = result.routes.iter().map(|r| r.color_index).collect();
        assert_eq!(indices, vec![0, 1]);
        assert_eq!(result.routes[0].name, "Berlin → Tokyo");
        assert_eq!(result.routes[1].name, "Paris");
    }

    #[tokio::test]
    async fn fetch_json_capped_rejects_oversized_response_and_parses_valid_json() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let valid_body =
                r#"{"success":true,"latitude":52.52,"longitude":13.40,"country":"Germany"}"#;
            for (cl, body) in [
                (MAX_ORIGIN_JSON_BYTES + 1, ""),
                (valid_body.len(), valid_body),
            ] {
                let (mut sock, _) = listener.accept().await.unwrap();
                let mut buf = [0u8; 512];
                let _ = sock.read(&mut buf).await;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {cl}\r\nConnection: close\r\n\r\n{body}"
                );
                let _ = sock.write_all(resp.as_bytes()).await;
                let _ = sock.shutdown().await;
            }
        });

        let client = build_client(HttpClientOpts {
            no_proxy: true,
            timeout: Some(Duration::from_secs(2)),
            ..Default::default()
        })
        .unwrap();
        assert!(fetch_json_capped(&client, &format!("http://{addr}/big"))
            .await
            .is_none());
        let ok = fetch_json_capped(&client, &format!("http://{addr}/ok"))
            .await
            .unwrap();
        assert_eq!(ok["country"], "Germany");
        server.await.unwrap();
    }

    #[test]
    fn cached_globe_origin_roundtrip_validation_and_freshness() {
        let dir = tempfile::tempdir().unwrap();
        assert!(load_cached_globe_origin(dir.path()).is_none());

        let point = GlobePoint {
            lat: 55.7558,
            lon: 37.6173,
            label: "Moscow, Russia".into(),
            country_code: Some("RU".into()),
            city: Some("Moscow".into()),
        };
        save_cached_globe_origin(dir.path(), &point).unwrap();

        let loaded = load_cached_globe_origin(dir.path()).unwrap();
        assert_eq!(loaded.point, point);
        assert!(is_cached_origin_fresh(&loaded, GLOBE_ORIGIN_CACHE_TTL));

        let expired = CachedGlobeOrigin {
            point: point.clone(),
            fetched_at_unix: loaded.fetched_at_unix.saturating_sub(24 * 3600),
        };
        assert!(!is_cached_origin_fresh(&expired, GLOBE_ORIGIN_CACHE_TTL));

        let future_skew = CachedGlobeOrigin {
            point: point.clone(),
            fetched_at_unix: loaded.fetched_at_unix.saturating_add(3600),
        };
        assert!(!is_cached_origin_fresh(
            &future_skew,
            GLOBE_ORIGIN_CACHE_TTL
        ));

        // Invalid coordinates must be rejected both on save and load
        let invalid = GlobePoint {
            lat: 999.0,
            lon: 0.0,
            label: "Mars".into(),
            country_code: None,
            city: None,
        };
        assert!(save_cached_globe_origin(dir.path(), &invalid).is_err());

        std::fs::write(
            dir.path().join(GLOBE_ORIGIN_CACHE_FILE),
            br#"{"point":{"lat":120.0,"lon":0.0,"label":"Bad"},"fetchedAtUnix":1700000000}"#,
        )
        .unwrap();
        assert!(load_cached_globe_origin(dir.path()).is_none());
    }

    #[tokio::test]
    async fn origin_fetch_via_authenticated_proxy_sends_proxy_authorization() {
        use base64::Engine as _;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let proxy_port = listener.local_addr().unwrap().port();
        let expected_auth = format!(
            "Basic {}",
            base64::engine::general_purpose::STANDARD.encode("qzyrium:probe-secret")
        );
        let expected_auth_clone = expected_auth.clone();

        let proxy = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 4096];
            let n = sock.read(&mut buf).await.unwrap();
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            let body = r#"{"success":true,"latitude":55.75,"longitude":37.62,"country":"Russia","country_code":"RU","city":"Moscow"}"#;
            let resp = if req.lines().any(|l| {
                l.eq_ignore_ascii_case(&format!("proxy-authorization: {expected_auth_clone}"))
            }) {
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                )
            } else {
                "HTTP/1.1 407 Proxy Authentication Required\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
            };
            let _ = sock.write_all(resp.as_bytes()).await;
            let _ = sock.shutdown().await;
            req
        });

        let proxy_url =
            crate::config_builder::format_direct_probe_proxy_url(proxy_port, "probe-secret")
                .unwrap();
        let client = build_client(HttpClientOpts {
            user_agent: None,
            timeout: Some(Duration::from_secs(3)),
            proxy_url: Some(&proxy_url),
            no_proxy: false,
            allow_idle_pool: false,
            ..Default::default()
        })
        .unwrap();
        let pt = fetch_origin_with_client(
            &client,
            "http://ipwho.example/",
            "http://ipapi.example/json/",
        )
        .await
        .expect("authenticated proxy must return origin point");
        assert_eq!(pt.country_code.as_deref(), Some("RU"));
        assert_eq!(pt.city.as_deref(), Some("Moscow"));
        let raw_req = proxy.await.unwrap();
        assert!(raw_req.to_ascii_lowercase().contains(&format!(
            "proxy-authorization: {}",
            expected_auth.to_ascii_lowercase()
        )));
    }
}
