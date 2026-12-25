use super::countries::{guess_country_from_name, lookup_country_center};
use super::mmdb::LocalGeoIp;
use super::DEFAULT_GEOIP_LOOKUP_URL;
use crate::models::{
    ConnectionItem, GlobeLocations, GlobePoint, GlobeRoute, ProxyGroup, ProxyNode,
};
use crate::net::{build_client, read_response_capped, HttpClientOpts};
use reqwest::Client;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::Duration;

const MAX_ORIGIN_JSON_BYTES: usize = 256 * 1024;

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

/// Resolve user's real direct origin geolocation (using ipwho.is / ipapi.co without proxy).
pub async fn fetch_direct_origin() -> Option<GlobePoint> {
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

    if let Some(val) = fetch_json_capped(client, DEFAULT_GEOIP_LOOKUP_URL).await {
        if val["success"].as_bool().unwrap_or(false) {
            if let Some(pt) = parse_origin_point(&val, "country") {
                return Some(pt);
            }
        }
    }

    if let Some(val) = fetch_json_capped(client, "https://ipapi.co/json/").await {
        if let Some(pt) = parse_origin_point(&val, "country_name") {
            return Some(pt);
        }
    }

    None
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

    for group in groups {
        if group.name.eq_ignore_ascii_case("GLOBAL") != (mode == crate::VpnMode::Global)
            || (group.hidden && mode != crate::VpnMode::Global)
        {
            continue;
        }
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
}
