use crate::models::{
    ConnectionItem, ConnectionsSnapshot, ProxyGroup, ProxyNode, RuleItem,
};
use anyhow::Result;
use reqwest::Client;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, RwLock};
use std::time::Duration;
use tokio::sync::Semaphore;

#[derive(Clone)]
struct ApiEndpoint {
    base_url: String,
    ws_url: String,
    secret: Option<String>,
}

#[derive(Clone)]
pub struct MihomoApiClient {
    client: Client,
    endpoint: Arc<RwLock<ApiEndpoint>>,
}

impl MihomoApiClient {
    pub fn new(port: u16, secret: Option<String>) -> Self {
        let client = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(10))
            .build()
            .unwrap_or_default();

        Self {
            client,
            endpoint: Arc::new(RwLock::new(ApiEndpoint {
                base_url: format!("http://127.0.0.1:{}", port),
                ws_url: format!("ws://127.0.0.1:{}", port),
                secret,
            })),
        }
    }

    pub fn reconfigure(&self, port: u16, secret: Option<String>) {
        if let Ok(mut ep) = self.endpoint.write() {
            ep.base_url = format!("http://127.0.0.1:{}", port);
            ep.ws_url = format!("ws://127.0.0.1:{}", port);
            ep.secret = secret;
        }
    }

    pub fn base_url(&self) -> String {
        self.endpoint
            .read()
            .map(|e| e.base_url.clone())
            .unwrap_or_else(|_| "http://127.0.0.1:9095".to_string())
    }

    pub fn ws_url(&self) -> String {
        self.endpoint
            .read()
            .map(|e| e.ws_url.clone())
            .unwrap_or_else(|_| "ws://127.0.0.1:9095".to_string())
    }

    pub fn secret(&self) -> Option<String> {
        self.endpoint.read().ok().and_then(|e| e.secret.clone())
    }

    fn request(&self, builder: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        if let Some(sec) = self.secret() {
            if !sec.is_empty() {
                return builder.header("Authorization", format!("Bearer {}", sec));
            }
        }
        builder
    }

    pub async fn get_version(&self) -> Result<String> {
        let url = format!("{}/version", self.base_url());
        let resp = self
            .request(self.client.get(&url))
            .send()
            .await?
            .error_for_status()?
            .json::<Value>()
            .await?;
        Ok(resp["version"].as_str().unwrap_or("unknown").to_string())
    }

    pub async fn get_configs(&self) -> Result<Value> {
        let url = format!("{}/configs", self.base_url());
        let resp = self
            .request(self.client.get(&url))
            .send()
            .await?
            .error_for_status()?
            .json::<Value>()
            .await?;
        Ok(resp)
    }

    pub async fn patch_configs(&self, patch: Value) -> Result<()> {
        let url = format!("{}/configs", self.base_url());
        self.request(self.client.patch(&url).json(&patch))
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    pub async fn reload_config(&self, config_path: &str) -> Result<()> {
        let url = format!("{}/configs?force=true", self.base_url());
        let body = serde_json::json!({ "path": config_path });
        self.request(self.client.put(&url).json(&body))
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    pub async fn get_proxies(&self) -> Result<(Vec<ProxyGroup>, Vec<ProxyNode>)> {
        let url = format!("{}/proxies", self.base_url());
        let resp = self
            .request(self.client.get(&url))
            .send()
            .await?
            .error_for_status()?
            .json::<Value>()
            .await?;
        let mut group_map: HashMap<String, ProxyGroup> = HashMap::new();
        let mut nodes = Vec::new();
        let mut global_order: Vec<String> = Vec::new();

        if let Some(proxies) = resp.get("proxies").and_then(|v| v.as_object()) {
            if let Some(global_all) = proxies
                .get("GLOBAL")
                .and_then(|g| g.get("all"))
                .and_then(|a| a.as_array())
            {
                global_order = global_all
                    .iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect();
            }

            for (name, data) in proxies {
                let p_type = data["type"].as_str().unwrap_or("").to_string();
                let icon = data["icon"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from);
                let hidden = data["hidden"].as_bool().unwrap_or(false);

                if matches!(
                    p_type.as_str(),
                    "Selector" | "URLTest" | "Fallback" | "LoadBalance" | "Relay"
                ) || data.get("all").and_then(|v| v.as_array()).is_some()
                {
                    let now = data["now"].as_str().unwrap_or("").to_string();
                    let all = data["all"]
                        .as_array()
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|v| v.as_str().map(String::from))
                                .collect()
                        })
                        .unwrap_or_default();
                    group_map.insert(
                        name.clone(),
                        ProxyGroup {
                            name: name.clone(),
                            group_type: p_type,
                            now,
                            all,
                            icon,
                            hidden,
                        },
                    );
                } else {
                    let delay = data["history"]
                        .as_array()
                        .and_then(|h| h.last())
                        .and_then(|item| item["delay"].as_u64())
                        .map(|d| d as u32);
                    let udp = data["udp"].as_bool().unwrap_or(false);
                    nodes.push(ProxyNode {
                        name: name.clone(),
                        node_type: p_type,
                        delay,
                        udp,
                        icon,
                        hidden,
                    });
                }
            }
        }

        // Preserve Mihomo GLOBAL.all ordering first, then remaining groups alphabetically
        let mut groups = Vec::with_capacity(group_map.len());
        let mut used = HashSet::new();
        for name in &global_order {
            if let Some(g) = group_map.remove(name) {
                used.insert(g.name.clone());
                groups.push(g);
            }
        }
        let mut rest: Vec<ProxyGroup> = group_map.into_values().collect();
        rest.sort_by(|a, b| a.name.cmp(&b.name));
        groups.extend(rest);

        Ok((groups, nodes))
    }

    pub async fn select_proxy(&self, group: &str, proxy: &str) -> Result<()> {
        let url = format!("{}/proxies/{}", self.base_url(), urlencoding::encode(group));
        let body = serde_json::json!({ "name": proxy });
        self.request(self.client.put(&url).json(&body))
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    pub async fn test_delay(&self, name: &str, url: Option<&str>, timeout: Option<u64>) -> Result<u32> {
        let test_url = url.unwrap_or("https://www.gstatic.com/generate_204");
        let timeout_ms = timeout.unwrap_or(5000);
        let endpoint = format!(
            "{}/proxies/{}/delay?url={}&timeout={}",
            self.base_url(),
            urlencoding::encode(name),
            urlencoding::encode(test_url),
            timeout_ms
        );
        let req_timeout = Duration::from_millis(timeout_ms.saturating_add(2500));
        let resp = self
            .request(self.client.get(&endpoint).timeout(req_timeout))
            .send()
            .await?;

        if resp.status().as_u16() == 404 {
            // Fallback: check if node lives inside a proxy provider
            if let Ok(providers) = self.get_proxy_providers().await {
                if let Some(map) = providers.get("providers").and_then(|v| v.as_object()) {
                    for (prov_name, prov) in map {
                        let has_node = prov
                            .get("proxies")
                            .and_then(|p| p.as_array())
                            .map(|arr| {
                                arr.iter()
                                    .any(|n| n.get("name").and_then(|s| s.as_str()) == Some(name))
                            })
                            .unwrap_or(false);
                        if has_node {
                            let hc = format!(
                                "{}/providers/proxies/{}/{}/healthcheck?url={}&timeout={}",
                                self.base_url(),
                                urlencoding::encode(prov_name),
                                urlencoding::encode(name),
                                urlencoding::encode(test_url),
                                timeout_ms
                            );
                            let hc_resp = self
                                .request(self.client.get(&hc).timeout(req_timeout))
                                .send()
                                .await?
                                .error_for_status()?
                                .json::<Value>()
                                .await?;
                            return Ok(hc_resp["delay"].as_u64().unwrap_or(0) as u32);
                        }
                    }
                }
            }
        }

        let body = resp.error_for_status()?.json::<Value>().await?;
        let delay = body["delay"].as_u64().unwrap_or(0) as u32;
        Ok(delay)
    }

    pub async fn test_delays_concurrent(
        &self,
        names: Vec<String>,
        url: Option<String>,
        timeout: Option<u64>,
        concurrency: usize,
    ) -> Vec<(String, u32)> {
        let sem = Arc::new(Semaphore::new(concurrency.clamp(1, 32)));
        let mut handles = Vec::with_capacity(names.len());
        for name in names {
            let permit_sem = sem.clone();
            let api = self.clone();
            let u = url.clone();
            handles.push(tokio::spawn(async move {
                let _permit = permit_sem.acquire().await;
                let delay = api
                    .test_delay(&name, u.as_deref(), timeout)
                    .await
                    .unwrap_or(0);
                (name, delay)
            }));
        }
        let mut results = Vec::with_capacity(handles.len());
        for h in handles {
            if let Ok(res) = h.await {
                results.push(res);
            }
        }
        results
    }

    pub async fn get_rules(&self) -> Result<Vec<RuleItem>> {
        let url = format!("{}/rules", self.base_url());
        let resp = self
            .request(self.client.get(&url))
            .send()
            .await?
            .error_for_status()?
            .json::<Value>()
            .await?;
        let mut list = Vec::new();
        if let Some(rules) = resp.get("rules").and_then(|v| v.as_array()) {
            for item in rules {
                list.push(RuleItem {
                    rule_type: item["type"].as_str().unwrap_or("").to_string(),
                    payload: item["payload"].as_str().unwrap_or("").to_string(),
                    proxy: item["proxy"].as_str().unwrap_or("").to_string(),
                });
            }
        }
        Ok(list)
    }

    pub async fn get_connections_snapshot(&self) -> Result<ConnectionsSnapshot> {
        let url = format!("{}/connections", self.base_url());
        let resp = self
            .request(self.client.get(&url))
            .send()
            .await?
            .error_for_status()?
            .json::<Value>()
            .await?;

        let download_total = resp["downloadTotal"].as_u64().unwrap_or(0);
        let upload_total = resp["uploadTotal"].as_u64().unwrap_or(0);
        let mut list = Vec::new();

        if let Some(conns) = resp.get("connections").and_then(|v| v.as_array()) {
            for item in conns {
                let id = item["id"].as_str().unwrap_or("").to_string();
                let metadata = &item["metadata"];
                let host = metadata["host"].as_str().unwrap_or("").to_string();
                let sniff_host = metadata["sniffHost"].as_str().unwrap_or("").to_string();
                let network = metadata["network"].as_str().unwrap_or("").to_string();
                let conn_type = metadata["type"].as_str().unwrap_or("").to_string();
                let destination_ip = metadata["destinationIP"].as_str().unwrap_or("").to_string();
                let destination_port = metadata["destinationPort"].as_str().unwrap_or("").to_string();
                let destination = if destination_port.is_empty() {
                    destination_ip.clone()
                } else {
                    format!("{}:{}", destination_ip, destination_port)
                };
                let remote_destination = metadata["remoteDestination"]
                    .as_str()
                    .unwrap_or("")
                    .to_string();
                let destination_ip_asn = metadata["destinationIPASN"]
                    .as_str()
                    .unwrap_or("")
                    .to_string();
                let destination_geoip = metadata["destinationGeoIP"]
                    .as_array()
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|v| v.as_str().map(String::from))
                            .collect()
                    })
                    .unwrap_or_default();
                let source_ip = metadata["sourceIP"].as_str().unwrap_or("").to_string();
                let source_port = metadata["sourcePort"].as_str().unwrap_or("").to_string();
                let inbound_ip = metadata["inboundIP"].as_str().unwrap_or("").to_string();
                let inbound_port = metadata["inboundPort"].as_str().unwrap_or("").to_string();
                let inbound_name = metadata["inboundName"].as_str().unwrap_or("").to_string();
                let inbound_user = metadata["inboundUser"].as_str().unwrap_or("").to_string();
                let process = metadata["process"].as_str().unwrap_or("").to_string();
                let process_path = metadata["processPath"].as_str().unwrap_or("").to_string();
                let dns_mode = metadata["dnsMode"].as_str().unwrap_or("").to_string();

                let upload = item["upload"].as_u64().unwrap_or(0);
                let download = item["download"].as_u64().unwrap_or(0);
                let rule = item["rule"].as_str().unwrap_or("").to_string();
                let rule_payload = item["rulePayload"].as_str().unwrap_or("").to_string();
                let start = item["start"].as_str().unwrap_or("").to_string();
                let chains = item["chains"]
                    .as_array()
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|v| v.as_str().map(String::from))
                            .collect()
                    })
                    .unwrap_or_default();

                list.push(ConnectionItem {
                    id,
                    host,
                    network,
                    upload,
                    download,
                    destination,
                    rule,
                    chains,
                    rule_payload,
                    start,
                    conn_type,
                    sniff_host,
                    destination_ip,
                    destination_port,
                    remote_destination,
                    destination_ip_asn,
                    destination_geoip,
                    source_ip,
                    source_port,
                    inbound_ip,
                    inbound_port,
                    inbound_name,
                    inbound_user,
                    process,
                    process_path,
                    dns_mode,
                });
            }
        }
        Ok(ConnectionsSnapshot {
            download_total,
            upload_total,
            connections: list,
        })
    }

    pub async fn get_connections(&self) -> Result<Vec<ConnectionItem>> {
        Ok(self.get_connections_snapshot().await?.connections)
    }

    pub async fn close_connection(&self, id: &str) -> Result<()> {
        let url = format!("{}/connections/{}", self.base_url(), urlencoding::encode(id));
        self.request(self.client.delete(&url))
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    pub async fn close_all_connections(&self) -> Result<()> {
        let url = format!("{}/connections", self.base_url());
        self.request(self.client.delete(&url))
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    pub async fn resolve_host(&self, host: &str) -> Result<Vec<String>> {
        let url = format!(
            "{}/dns/query?name={}&type=A",
            self.base_url(),
            urlencoding::encode(host)
        );
        let resp = self
            .request(self.client.get(&url))
            .send()
            .await?
            .error_for_status()?
            .json::<Value>()
            .await?;
        let mut ips = Vec::new();
        if let Some(answers) = resp.get("Answer").and_then(|v| v.as_array()) {
            for ans in answers {
                if let Some(data) = ans.get("data").and_then(|v| v.as_str()) {
                    if data.parse::<std::net::IpAddr>().is_ok() {
                        ips.push(data.to_string());
                    }
                }
            }
        }
        Ok(ips)
    }

    pub async fn get_proxy_providers(&self) -> Result<Value> {
        let url = format!("{}/providers/proxies", self.base_url());
        let resp = self
            .request(self.client.get(&url))
            .send()
            .await?
            .error_for_status()?
            .json::<Value>()
            .await?;
        Ok(resp)
    }

    pub async fn update_proxy_provider(&self, name: &str) -> Result<()> {
        let url = format!(
            "{}/providers/proxies/{}",
            self.base_url(),
            urlencoding::encode(name)
        );
        self.request(self.client.put(&url))
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    pub async fn get_rule_providers(&self) -> Result<Value> {
        let url = format!("{}/providers/rules", self.base_url());
        let resp = self
            .request(self.client.get(&url))
            .send()
            .await?
            .error_for_status()?
            .json::<Value>()
            .await?;
        Ok(resp)
    }

    pub async fn update_rule_provider(&self, name: &str) -> Result<()> {
        let url = format!(
            "{}/providers/rules/{}",
            self.base_url(),
            urlencoding::encode(name)
        );
        self.request(self.client.put(&url))
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }
}
