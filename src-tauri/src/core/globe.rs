use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Arc;
use tokio::sync::Mutex;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GeoLocation {
    pub ip: String,
    pub longitude: f64,
    pub latitude: f64,
    pub city: String,
    pub country: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub country_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub precision: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GeoRoute {
    pub node: String,
    pub location: GeoLocation,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GlobeLocations {
    pub origin: Option<GeoLocation>,
    pub routes: Vec<GeoRoute>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending_nodes: Option<Vec<String>>,
}

pub fn is_public_ip(ip_str: &str) -> bool {
    let Ok(addr) = ip_str.parse::<IpAddr>() else {
        return false;
    };
    match addr {
        IpAddr::V4(ipv4) => {
            let octets = ipv4.octets();
            let a = octets[0];
            let b = octets[1];
            !(a == 0
                || a == 10
                || a == 127
                || a >= 224
                || (a == 169 && b == 254)
                || (a == 172 && (16..=31).contains(&b))
                || (a == 192 && b == 168)
                || (a == 100 && (64..=127).contains(&b))
                || (a == 198 && (b == 18 || b == 19)))
        }
        IpAddr::V6(ipv6) => {
            let segs = ipv6.segments();
            // Globally routable unicast typically starts with 2xxx or 3xxx
            (segs[0] & 0xe000) == 0x2000
        }
    }
}

pub struct GeoIpService {
    origin: Mutex<Option<GeoLocation>>,
    cache: Mutex<HashMap<String, GeoLocation>>,
}

impl GeoIpService {
    pub fn new() -> Self {
        Self {
            origin: Mutex::new(None),
            cache: Mutex::new(HashMap::new()),
        }
    }

    pub async fn get_origin(&self) -> Option<GeoLocation> {
        self.origin.lock().await.clone()
    }

    pub async fn set_cached(&self, ip: &str, loc: GeoLocation) {
        self.cache.lock().await.insert(ip.to_string(), loc);
    }

    pub async fn get_cached(&self, ip: &str) -> Option<GeoLocation> {
        self.cache.lock().await.get(ip).cloned()
    }

    pub async fn capture_origin(&self) -> Option<GeoLocation> {
        let client = match reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(3))
            .build()
        {
            Ok(c) => c,
            Err(_) => return None,
        };

        // Try direct public IP endpoints
        let mut public_ip: Option<String> = None;
        for url in ["https://api.ipify.org?format=json", "https://checkip.amazonaws.com/"] {
            if let Ok(res) = client.get(url).send().await {
                if res.status().is_success() {
                    if let Ok(text) = res.text().await {
                        let trimmed = text.trim();
                        if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) {
                            if let Some(ip) = val.get("ip").and_then(|i| i.as_str()) {
                                if is_public_ip(ip) {
                                    public_ip = Some(ip.to_string());
                                    break;
                                }
                            }
                        } else if is_public_ip(trimmed) {
                            public_ip = Some(trimmed.to_string());
                            break;
                        }
                    }
                }
            }
        }

        let ip_to_locate = public_ip.unwrap_or_default();
        let loc = self.locate_ip(&ip_to_locate).await?;
        *self.origin.lock().await = Some(loc.clone());
        Some(loc)
    }

    pub async fn locate_host(&self, host: &str) -> Option<GeoLocation> {
        let trimmed = host.trim();
        if trimmed.is_empty() || trimmed.len() > 253 {
            return None;
        }

        if let Ok(_) = trimmed.parse::<IpAddr>() {
            if is_public_ip(trimmed) {
                return self.locate_ip(trimmed).await;
            }
            return None;
        }

        // Hostname: resolve IP via tokio dns lookup
        if let Ok(mut addrs) = tokio::net::lookup_host(format!("{trimmed}:80")).await {
            if let Some(socket_addr) = addrs.next() {
                let ip_str = socket_addr.ip().to_string();
                if is_public_ip(&ip_str) {
                    return self.locate_ip(&ip_str).await;
                }
            }
        }

        None
    }

    async fn locate_ip(&self, ip: &str) -> Option<GeoLocation> {
        if let Some(cached) = self.cache.lock().await.get(ip).cloned() {
            return Some(cached);
        }

        let client = match reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(4))
            .build()
        {
            Ok(c) => c,
            Err(_) => return None,
        };

        let encoded = urlencoding::encode(ip);
        let urls = [
            format!("https://ipwho.is/{encoded}"),
            format!("https://ipapi.co/{}/json/", if ip.is_empty() { "" } else { &encoded }),
        ];

        for url in urls {
            if let Ok(res) = client.get(&url).send().await {
                if res.status().is_success() {
                    if let Ok(val) = res.json::<serde_json::Value>().await {
                        if val.get("success").and_then(|s| s.as_bool()) == Some(false)
                            || val.get("error").is_some()
                        {
                            continue;
                        }

                        let res_ip = val
                            .get("ip")
                            .and_then(|v| v.as_str())
                            .unwrap_or(ip)
                            .to_string();
                        let lon = val.get("longitude").and_then(|v| v.as_f64());
                        let lat = val.get("latitude").and_then(|v| v.as_f64());

                        if let (Some(longitude), Some(latitude)) = (lon, lat) {
                            if (-180.0..=180.0).contains(&longitude) && (-90.0..=90.0).contains(&latitude) {
                                let city = val
                                    .get("city")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_string();
                                let country = val
                                    .get("country_name")
                                    .or_else(|| val.get("country"))
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_string();
                                let country_code = val
                                    .get("country_code")
                                    .or_else(|| val.get("countryCode"))
                                    .and_then(|v| v.as_str())
                                    .map(|s| s.to_string());
                                let precision = if !city.is_empty() {
                                    Some("city".to_string())
                                } else {
                                    Some("country".to_string())
                                };

                                let loc = GeoLocation {
                                    ip: res_ip,
                                    longitude,
                                    latitude,
                                    city,
                                    country,
                                    country_code,
                                    precision,
                                };

                                let mut guard = self.cache.lock().await;
                                if guard.len() > 512 {
                                    if let Some(oldest) = guard.keys().next().cloned() {
                                        guard.remove(&oldest);
                                    }
                                }
                                guard.insert(ip.to_string(), loc.clone());
                                return Some(loc);
                            }
                        }
                    }
                }
            }
        }

        None
    }
}

pub struct GlobeResolver {
    pub geo_ip: Arc<GeoIpService>,
}

impl GlobeResolver {
    pub fn new() -> Self {
        Self {
            geo_ip: Arc::new(GeoIpService::new()),
        }
    }

    pub async fn get_locations(&self, state: &crate::commands::AppState) -> GlobeLocations {
        let is_running = state.process_mgr.get_state().await == crate::core::CoreState::Running;
        let origin = self.geo_ip.get_origin().await;

        if !is_running {
            return GlobeLocations {
                origin,
                routes: Vec::new(),
                status: None,
                pending_nodes: Some(Vec::new()),
            };
        }

        let settings = state.settings_service.get_value().await;
        let mode = settings.pointer("/kernel/mode").and_then(|v| v.as_str()).unwrap_or("rule");

        if mode == "direct" {
            return GlobeLocations {
                origin,
                routes: Vec::new(),
                status: Some("direct".to_string()),
                pending_nodes: Some(Vec::new()),
            };
        }

        let tun_enable = settings.pointer("/kernel/tun/enable").and_then(|v| v.as_bool()).unwrap_or(false);
        if origin.is_none() && !tun_enable {
            let _ = self.geo_ip.capture_origin().await;
        }

        let origin = self.geo_ip.get_origin().await;

        // Collect proxy servers from active profile
        let mut candidate_servers: HashMap<String, Vec<String>> = HashMap::new();

        if let Some(active) = state.profile_repo.get_active().await {
            if let Ok(Some(yaml_str)) = state.profile_repo.get_raw_config(&active.id).await {
                if let Ok(val) = serde_yaml::from_str::<serde_json::Value>(&yaml_str) {
                    if let Some(proxies) = val.get("proxies").and_then(|p| p.as_array()) {
                        for p in proxies {
                            if let (Some(name), Some(server)) = (
                                p.get("name").and_then(|n| n.as_str()),
                                p.get("server").and_then(|s| s.as_str()),
                            ) {
                                candidate_servers.entry(name.to_string()).or_default().push(server.to_string());
                            }
                        }
                    }
                }
            }
        }

        let mut routes = Vec::new();
        let mut pending_nodes = Vec::new();

        for (node, servers) in candidate_servers {
            let mut resolved = None;
            for server in servers {
                if let Some(loc) = self.geo_ip.locate_host(&server).await {
                    resolved = Some(loc);
                    break;
                }
            }
            if let Some(loc) = resolved {
                routes.push(GeoRoute {
                    node,
                    location: loc,
                });
            } else {
                pending_nodes.push(node);
            }
        }

        let status = if origin.is_none() {
            "origin-unavailable"
        } else if !routes.is_empty() {
            "ready"
        } else {
            "geoip-unavailable"
        };

        GlobeLocations {
            origin,
            routes,
            status: Some(status.to_string()),
            pending_nodes: Some(pending_nodes),
        }
    }
}
