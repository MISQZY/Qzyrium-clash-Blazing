use crate::models::{
    ConnectionItem, GlobeLocations, GlobePoint, GlobeRoute, ProxyGroup, ProxyNode,
};
use reqwest::Client;
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashMap;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, RwLock};
use std::time::{Duration, SystemTime};

const COUNTRY_CENTERS_JSON: &str = include_str!("../assets/country-centers.json");

static COUNTRY_CENTERS: OnceLock<HashMap<String, (f32, f32)>> = OnceLock::new();

/// Cached parsed `LocalGeoIp` keyed by (path, mtime) so we NEVER re-read Country.mmdb on every poll!
type CachedGeoIp = (PathBuf, Option<SystemTime>, Arc<LocalGeoIp>);
static CACHED_GEOIP: OnceLock<RwLock<Option<CachedGeoIp>>> = OnceLock::new();

fn country_centers() -> &'static HashMap<String, (f32, f32)> {
    COUNTRY_CENTERS.get_or_init(|| {
        let parsed: HashMap<String, [f32; 2]> =
            serde_json::from_str(COUNTRY_CENTERS_JSON).unwrap_or_default();
        // country-centers.json is [lon, lat]; store as (lat, lon)
        parsed
            .into_iter()
            .map(|(code, pair)| (code.to_ascii_uppercase(), (pair[1], pair[0])))
            .collect()
    })
}

pub fn lookup_country_center(code: &str) -> Option<(f32, f32)> {
    let up = code.trim().to_ascii_uppercase();
    country_centers().get(&up).copied()
}

/// Extract ISO-2 country code from regional indicator flag emoji (e.g. 🇩🇪 -> DE) or proxy name keywords.
/// Uses pre-lowercased patterns with zero inner-loop heap allocations.
pub fn guess_country_from_name(name: &str) -> Option<String> {
    use unicode_segmentation::UnicodeSegmentation;
    if name.chars().any(|c| ('\u{1f1e6}'..='\u{1f1ff}').contains(&c)) {
        for code in name.graphemes(true).filter_map(crate::converter::flag_code) {
            if lookup_country_center(&code).is_some() {
                return Some(code);
            }
        }
    }

    // 2. Check common country / city keywords (case-insensitive via single uppercase pass)
    let upper = name.to_uppercase();
    const PATTERNS: &[(&[&str], &str)] = &[
        (
            &["GERMANY", "FRANKFURT", "BERLIN", "MUNICH", "ГЕРМАН"],
            "DE",
        ),
        (&["NETHERLANDS", "AMSTERDAM", "HOLLAND", "НИДЕРЛАНД"], "NL"),
        (
            &[
                "UNITED STATES",
                "USA",
                "NEW YORK",
                "LOS ANGELES",
                "DALLAS",
                "MIAMI",
                "SEATTLE",
                "ASHBURN",
                "США",
            ],
            "US",
        ),
        (&["UNITED KINGDOM", "LONDON", "BRITAIN", "ВЕЛИКОБРИТ"], "GB"),
        (&["FINLAND", "HELSINKI", "ФИНЛЯНД"], "FI"),
        (&["SWEDEN", "STOCKHOLM", "ШВЕЦ"], "SE"),
        (&["NORWAY", "OSLO", "НОРВЕГ"], "NO"),
        (&["FRANCE", "PARIS", "ФРАНЦ"], "FR"),
        (&["SINGAPORE", "СИНГАПУР"], "SG"),
        (&["JAPAN", "TOKYO", "OSAKA", "ЯПОН"], "JP"),
        (&["HONG KONG", "ГОНКОНГ"], "HK"),
        (&["KOREA", "SEOUL", "КОРЕ"], "KR"),
        (&["TURKEY", "ISTANBUL", "ТУРЦ"], "TR"),
        (&["POLAND", "WARSAW", "ПОЛЬШ"], "PL"),
        (&["SWITZERLAND", "ZURICH", "ШВЕЙЦАР"], "CH"),
        (&["AUSTRIA", "VIENNA", "АВСТР"], "AT"),
        (&["CANADA", "TORONTO", "MONTREAL", "КАНАД"], "CA"),
        (&["ESTONIA", "TALLINN", "ЭСТОН"], "EE"),
        (&["LATVIA", "RIGA", "ЛАТВ"], "LV"),
        (&["LITHUANIA", "VILNIUS", "ЛИТВ"], "LT"),
        (&["CZECH", "PRAGUE", "ЧЕХ"], "CZ"),
        (&["ITALY", "MILAN", "ROME", "ИТАЛ"], "IT"),
        (&["SPAIN", "MADRID", "ИСПАНИ"], "ES"),
        (&["KAZAKHSTAN", "ALMATY", "КАЗАХСТАН"], "KZ"),
        (&["RUSSIA", "MOSCOW", "SPB", "РОССИ"], "RU"),
        (&["UKRAINE", "KYIV", "УКРАИН"], "UA"),
        (&["UNITED ARAB EMIRATES", "DUBAI", "ОАЭ"], "AE"),
        (&["ISRAEL", "TEL AVIV", "ИЗРАИЛ"], "IL"),
        (&["INDIA", "MUMBAI", "ИНДИ"], "IN"),
        (&["AUSTRALIA", "SYDNEY", "АВСТРАЛ"], "AU"),
        (&["BRAZIL", "SAO PAULO", "БРАЗИЛ"], "BR"),
        (&["TAIWAN", "TAIPEI", "ТАЙВАН"], "TW"),
        (&["VIETNAM", "ВЬЕТНАМ"], "VN"),
        (&["THAILAND", "BANGKOK", "ТАИЛАНД"], "TH"),
        (&["ROMANIA", "BUCHAREST", "РУМЫН"], "RO"),
        (&["BULGARIA", "SOFIA", "БОЛГАР"], "BG"),
        (&["IRELAND", "DUBLIN", "ИРЛАНД"], "IE"),
        (&["BELGIUM", "BRUSSELS", "БЕЛЬГ"], "BE"),
        (&["DENMARK", "COPENHAGEN", "ДАНИ"], "DK"),
        (&["PORTUGAL", "LISBON", "ПОРТУГАЛ"], "PT"),
        (&["HUNGARY", "BUDAPEST", "ВЕНГР"], "HU"),
        (&["SERBIA", "BELGRADE", "СЕРБ"], "RS"),
        (&["MOLDOVA", "МОЛДОВ"], "MD"),
        (&["GEORGIA", "TBILISI", "ГРУЗ"], "GE"),
        (&["ARMENIA", "YEREVAN", "АРМЕН"], "AM"),
    ];
    for (keys, code) in PATTERNS {
        if keys.iter().any(|k| upper.contains(k)) {
            return Some((*code).to_string());
        }
    }

    // 3. Check standalone ISO-2 tokens like "DE-1", "[NL]", "US 01"
    for token in upper.split(|c: char| !c.is_ascii_alphanumeric()) {
        if token.len() == 2
            && lookup_country_center(token).is_some()
            && !matches!(
                token,
                "V2" | "SS"
                    | "IP"
                    | "WS"
                    | "H2"
                    | "UP"
                    | "OK"
                    | "NO"
                    | "ON"
                    | "TV"
                    | "AI"
                    | "IN"
                    | "AT"
                    | "TO"
                    | "BY"
                    | "IS"
                    | "IT"
                    | "MY"
                    | "ME"
                    | "AM"
                    | "DO"
                    | "ID"
                    | "BE"
                    | "SO"
                    | "OR"
                    | "AS"
                    | "OF"
                    | "IF"
                    | "AN"
                    | "GO"
            )
        {
            return Some(token.to_string());
        }
    }
    None
}

pub struct LocalGeoIp {
    reader: Option<maxminddb::Reader<Vec<u8>>>,
}

impl LocalGeoIp {
    pub fn open(mmdb_path: &Path) -> Self {
        let reader = maxminddb::Reader::open_readfile(mmdb_path).ok();
        Self { reader }
    }

    /// Drop the cached memory-mapped GeoIP database (releases file handle & mapped pages).
    pub fn clear_cache() {
        if let Some(lock) = CACHED_GEOIP.get() {
            if let Ok(mut guard) = lock.write() {
                *guard = None;
            }
        }
    }

    /// Return a cached `Arc<LocalGeoIp>` for `mmdb_path`, reloading only if path or mtime changed.
    pub fn open_cached(mmdb_path: &Path) -> Arc<Self> {
        let mtime = std::fs::metadata(mmdb_path).and_then(|m| m.modified()).ok();
        let lock = CACHED_GEOIP.get_or_init(|| RwLock::new(None));
        if let Ok(guard) = lock.read() {
            if let Some((ref p, ref mt, ref geo)) = *guard {
                if p == mmdb_path && *mt == mtime {
                    return geo.clone();
                }
            }
        }
        let fresh = Arc::new(Self::open(mmdb_path));
        if let Ok(mut guard) = lock.write() {
            *guard = Some((mmdb_path.to_path_buf(), mtime, fresh.clone()));
        }
        fresh
    }

    pub fn is_available(&self) -> bool {
        self.reader.is_some()
    }

    pub fn lookup_ip(&self, ip_str: &str) -> Option<GlobePoint> {
        let ip: IpAddr = ip_str.trim().parse().ok()?;
        let reader = self.reader.as_ref()?;

        if let Ok(city) = reader.lookup::<maxminddb::geoip2::City>(ip) {
            let code = city
                .country
                .as_ref()
                .and_then(|c| c.iso_code)
                .map(|s| s.to_ascii_uppercase());
            let country_name = city
                .country
                .as_ref()
                .and_then(|c| c.names.as_ref())
                .and_then(|n| n.get("en"))
                .map(|s| (*s).to_string());
            let city_name = city
                .city
                .as_ref()
                .and_then(|c| c.names.as_ref())
                .and_then(|n| n.get("en"))
                .map(|s| (*s).to_string());

            let coords = city
                .location
                .as_ref()
                .and_then(|loc| Some((loc.latitude? as f32, loc.longitude? as f32)))
                .or_else(|| code.as_deref().and_then(lookup_country_center));

            if let Some((lat, lon)) = coords {
                let label = match (&city_name, &country_name, &code) {
                    (Some(ci), Some(co), _) => format!("{}, {}", ci, co),
                    (None, Some(co), _) => co.clone(),
                    (_, None, Some(cc)) => cc.clone(),
                    _ => ip_str.to_string(),
                };
                return Some(GlobePoint {
                    lat,
                    lon,
                    label,
                    country_code: code,
                    city: city_name,
                });
            }
        }

        if let Ok(country) = reader.lookup::<maxminddb::geoip2::Country>(ip) {
            let code = country
                .country
                .as_ref()
                .and_then(|c| c.iso_code)
                .map(|s| s.to_ascii_uppercase())?;
            let (lat, lon) = lookup_country_center(&code)?;
            let label = country
                .country
                .as_ref()
                .and_then(|c| c.names.as_ref())
                .and_then(|n| n.get("en"))
                .map(|s| (*s).to_string())
                .unwrap_or_else(|| code.clone());
            return Some(GlobePoint {
                lat,
                lon,
                label,
                country_code: Some(code),
                city: None,
            });
        }

        None
    }
}

/// Fast typed YAML header parser that skips the huge `rules:` array completely!
#[derive(Debug, Clone, Default)]
pub struct CachedProfileHeader {
    pub mixed_port: Option<u16>,
    pub log_level: Option<String>,
    pub server_map: HashMap<String, (String, Option<String>)>,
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

fn null_to_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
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
    let cleaned = profile_yaml.strip_prefix('\u{feff}').unwrap_or(profile_yaml);
    if cleaned.trim().is_empty() {
        return CachedProfileHeader::default();
    }
    let Ok(doc) = serde_yaml::from_str::<MinimalProfileDoc>(cleaned) else {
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
                server_map.entry(full_name).or_insert((p.server, p.dialer_proxy));
            }
        }
    }
    CachedProfileHeader {
        mixed_port: doc.mixed_port,
        log_level: doc.log_level,
        server_map,
    }
}

/// Resolve user's real direct origin geolocation (using ipwho.is / ipapi.co without proxy).
pub async fn fetch_direct_origin() -> Option<GlobePoint> {
    static DIRECT_CLIENT: OnceLock<Option<Client>> = OnceLock::new();
    let client = DIRECT_CLIENT
        .get_or_init(|| {
            Client::builder()
                .no_proxy()
                .timeout(Duration::from_secs(6))
                .build()
                .ok()
        })
        .as_ref()?;

    if let Ok(resp) = client.get("https://ipwho.is/").send().await {
        if let Ok(val) = resp.json::<Value>().await {
            if val["success"].as_bool().unwrap_or(false) {
                if let (Some(lat), Some(lon)) =
                    (val["latitude"].as_f64(), val["longitude"].as_f64())
                {
                    if (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon) {
                        let city = val["city"].as_str().map(String::from);
                        let country = val["country"].as_str().map(String::from);
                        let code = val["country_code"].as_str().map(|s| s.to_ascii_uppercase());
                        let label = match (&city, &country) {
                            (Some(ci), Some(co)) if !ci.is_empty() => format!("{}, {}", ci, co),
                            (_, Some(co)) => co.clone(),
                            _ => code.clone().unwrap_or_else(|| "Origin".to_string()),
                        };
                        return Some(GlobePoint {
                            lat: lat as f32,
                            lon: lon as f32,
                            label,
                            country_code: code,
                            city,
                        });
                    }
                }
            }
        }
    }

    if let Ok(resp) = client.get("https://ipapi.co/json/").send().await {
        if let Ok(val) = resp.json::<Value>().await {
            if let (Some(lat), Some(lon)) = (val["latitude"].as_f64(), val["longitude"].as_f64()) {
                if (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon) {
                    let city = val["city"].as_str().map(String::from);
                    let country = val["country_name"].as_str().map(String::from);
                    let code = val["country_code"].as_str().map(|s| s.to_ascii_uppercase());
                    let label = match (&city, &country) {
                        (Some(ci), Some(co)) if !ci.is_empty() => format!("{}, {}", ci, co),
                        (_, Some(co)) => co.clone(),
                        _ => code.clone().unwrap_or_else(|| "Origin".to_string()),
                    };
                    return Some(GlobePoint {
                        lat: lat as f32,
                        lon: lon as f32,
                        label,
                        country_code: code,
                        city,
                    });
                }
            }
        }
    }

    None
}

/// Fast zero-disk-I/O Globe route resolver using cached `LocalGeoIp` & pre-parsed `server_map`.
pub fn resolve_globe_locations_cached(
    origin: Option<GlobePoint>,
    geoip: Option<&LocalGeoIp>,
    server_map: &HashMap<String, (String, Option<String>)>,
    groups: &[ProxyGroup],
    nodes: &HashMap<String, ProxyNode>,
    connections: &[ConnectionItem],
    core_running: bool,
) -> GlobeLocations {
    resolve_globe_locations_for_mode(
        origin,
        geoip,
        server_map,
        groups,
        nodes,
        connections,
        core_running.then_some(crate::VpnMode::Rule),
    )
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
    resolve_globe_chains(origin, geoip, server_map, groups, nodes,
        connections.iter().map(|c| (c.chains.as_slice(), 1)), active_mode)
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
        return GlobeLocations { origin, ..Default::default() };
    };
    if mode == crate::VpnMode::Direct {
        return GlobeLocations {
            origin,
            status_note: Some("direct".into()),
            ..Default::default()
        };
    }

    let builtin = |name: &str| {
        matches!(
            name.to_ascii_uppercase().as_str(),
            "" | "DIRECT"
                | "REJECT"
                | "REJECT-DROP"
                | "REJECTDROP"
                | "PASS"
                | "PASS-RULE"
                | "PASSRULE"
                | "PATHRULE"
                | "COMPATIBLE"
                | "DNS"
                | "DNS-OUT"
        )
    };
    let is_tunnel = |name: &str| {
        !builtin(name)
            && !groups.iter().any(|g| g.name == name)
            && !nodes
                .get(name)
                .is_some_and(|node| !node.node_type.is_empty() && builtin(&node.node_type))
    };
    let mut counts = HashMap::<Vec<String>, usize>::new();
    let mut add = |mut path: Vec<String>, count: usize| {
        if path.len() == 1 {
            // A dialer may be absent from the live chain. Follow its upstreams once.
            while path.len() < 10 {
                let Some((_, Some(upstream))) = server_map.get(path.last().unwrap()) else {
                    break;
                };
                let leaf = resolve_leaf_node(upstream, groups, 0);
                if !is_tunnel(&leaf) || path.contains(&leaf) {
                    break;
                }
                path.push(leaf);
            }
            path.reverse();
        }
        if !path.is_empty() {
            *counts.entry(path).or_default() += count;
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
                    && is_tunnel(name)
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
        if is_tunnel(&leaf) {
            add(vec![leaf], 0);
            break;
        }
    }

    let mut ranked: Vec<_> = counts.into_iter().collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let mut routes = Vec::new();
    let mut pending_nodes = Vec::new();
    let mut chained = std::collections::HashSet::new();
    for (path, count) in ranked.iter().take(12) {
        let Some(from) = origin.as_ref() else {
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
        let id = serde_json::to_string(&names).unwrap();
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
    let status_note = if origin.is_none() {
        Some("originUnavailable".into())
    } else if !routes.is_empty() {
        None
    } else if ranked.is_empty() && has_connections {
        Some("direct".into())
    } else if geoip.is_some_and(|g| g.is_available()) {
        Some("locating".into())
    } else {
        Some("geoipUnavailable".into())
    };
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
}
