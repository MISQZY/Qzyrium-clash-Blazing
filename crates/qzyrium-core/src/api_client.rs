use crate::models::{
    null_to_default, ConnectionItem, ConnectionsSnapshot, ProxyGroup, ProxyNode, RuleItem,
};
use crate::net::{build_client, HttpClientOpts};
use anyhow::Result;
use reqwest::Client;
use serde::Deserialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;

#[derive(Deserialize)]
struct RuleRows {
    rules: Option<Vec<RuleItem>>,
}

#[derive(Deserialize)]
struct ProxyRows {
    #[serde(default)]
    proxies: BTreeMap<String, ProxyRow>,
}

#[derive(Deserialize)]
struct DelaySample {
    delay: Option<u32>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct ProxyRow {
    #[serde(rename = "type")]
    kind: String,
    now: Option<String>,
    all: Option<Vec<String>>,
    history: Option<Vec<DelaySample>>,
    icon: Option<String>,
    udp: bool,
    hidden: bool,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct ConnectionRows {
    download_total: u64,
    upload_total: u64,
    connections: Option<Vec<ApiConnection>>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct RawConnectionMetadata {
    #[serde(deserialize_with = "null_to_default")]
    host: String,
    #[serde(deserialize_with = "null_to_default")]
    sniff_host: String,
    #[serde(deserialize_with = "null_to_default")]
    network: String,
    #[serde(rename = "type", deserialize_with = "null_to_default")]
    conn_type: String,
    #[serde(rename = "destinationIP", deserialize_with = "null_to_default")]
    destination_ip: String,
    #[serde(deserialize_with = "null_to_default")]
    destination_port: String,
    #[serde(deserialize_with = "null_to_default")]
    remote_destination: String,
    #[serde(rename = "destinationIPASN", deserialize_with = "null_to_default")]
    destination_ip_asn: String,
    #[serde(rename = "destinationGeoIP", deserialize_with = "null_to_default")]
    destination_geoip: Vec<String>,
    #[serde(rename = "sourceIP", deserialize_with = "null_to_default")]
    source_ip: String,
    #[serde(deserialize_with = "null_to_default")]
    source_port: String,
    #[serde(rename = "inboundIP", deserialize_with = "null_to_default")]
    inbound_ip: String,
    #[serde(deserialize_with = "null_to_default")]
    inbound_port: String,
    #[serde(deserialize_with = "null_to_default")]
    inbound_name: String,
    #[serde(deserialize_with = "null_to_default")]
    inbound_user: String,
    #[serde(deserialize_with = "null_to_default")]
    process: String,
    #[serde(deserialize_with = "null_to_default")]
    process_path: String,
    #[serde(deserialize_with = "null_to_default")]
    dns_mode: String,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct RawApiConnection {
    #[serde(deserialize_with = "null_to_default")]
    id: String,
    #[serde(deserialize_with = "null_to_default")]
    metadata: RawConnectionMetadata,
    #[serde(deserialize_with = "null_to_default")]
    upload: u64,
    #[serde(deserialize_with = "null_to_default")]
    download: u64,
    #[serde(deserialize_with = "null_to_default")]
    rule: String,
    #[serde(deserialize_with = "null_to_default")]
    rule_payload: String,
    #[serde(deserialize_with = "null_to_default")]
    start: String,
    #[serde(deserialize_with = "null_to_default")]
    chains: Vec<String>,
}

// Decode directly into typed structs without intermediate serde_json::Value allocations.
#[derive(Deserialize)]
#[serde(from = "RawApiConnection")]
struct ApiConnection(ConnectionItem);

impl From<RawApiConnection> for ApiConnection {
    fn from(raw: RawApiConnection) -> Self {
        let m = raw.metadata;
        let destination = if m.destination_port.is_empty() {
            m.destination_ip.clone()
        } else {
            format!("{}:{}", m.destination_ip, m.destination_port)
        };
        Self(ConnectionItem {
            id: raw.id,
            host: m.host,
            network: m.network,
            upload: raw.upload,
            download: raw.download,
            destination,
            rule: raw.rule,
            chains: raw.chains,
            rule_payload: raw.rule_payload,
            start: raw.start,
            conn_type: m.conn_type,
            sniff_host: m.sniff_host,
            destination_ip: m.destination_ip,
            destination_port: m.destination_port,
            remote_destination: m.remote_destination,
            destination_ip_asn: m.destination_ip_asn,
            destination_geoip: m.destination_geoip,
            source_ip: m.source_ip,
            source_port: m.source_port,
            inbound_ip: m.inbound_ip,
            inbound_port: m.inbound_port,
            inbound_name: m.inbound_name,
            inbound_user: m.inbound_user,
            process: m.process,
            process_path: m.process_path,
            dns_mode: m.dns_mode,
        })
    }
}

#[derive(Clone)]
struct ApiEndpoint {
    base_url: String,
    ws_url: String,
    secret: Option<String>,
}

struct ProviderIndexCache {
    fetched_at: Instant,
    proxy_to_provider: HashMap<String, String>,
}

#[derive(Clone)]
pub struct MihomoApiClient {
    client: Client,
    endpoint: Arc<RwLock<ApiEndpoint>>,
    provider_index: Arc<RwLock<Option<ProviderIndexCache>>>,
}

impl MihomoApiClient {
    pub fn new(port: u16, secret: Option<String>) -> Self {
        let client = build_client(HttpClientOpts {
            user_agent: None,
            timeout: Some(Duration::from_secs(10)),
            no_proxy: true,
            ..Default::default()
        })
        .expect("Failed to initialize local Mihomo HTTP client");

        Self {
            client,
            endpoint: Arc::new(RwLock::new(ApiEndpoint {
                base_url: format!("http://127.0.0.1:{}", port),
                ws_url: format!("ws://127.0.0.1:{}", port),
                secret,
            })),
            provider_index: Arc::new(RwLock::new(None)),
        }
    }

    pub fn invalidate_provider_index(&self) {
        if let Ok(mut guard) = self.provider_index.write() {
            *guard = None;
        }
    }

    pub fn reconfigure(&self, port: u16, secret: Option<String>) {
        if let Ok(mut ep) = self.endpoint.write() {
            ep.base_url = format!("http://127.0.0.1:{}", port);
            ep.ws_url = format!("ws://127.0.0.1:{}", port);
            ep.secret = secret;
        }
        self.invalidate_provider_index();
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
        self.invalidate_provider_index();
        Ok(())
    }

    pub async fn get_proxies(&self) -> Result<(Vec<ProxyGroup>, Vec<ProxyNode>)> {
        let url = format!("{}/proxies", self.base_url());
        let resp = self
            .request(self.client.get(&url))
            .send()
            .await?
            .error_for_status()?
            .json::<ProxyRows>()
            .await?;
        let mut group_map = BTreeMap::new();
        let mut nodes = Vec::new();
        for (name, data) in resp.proxies {
            let icon = data
                .icon
                .filter(|s| !s.trim().is_empty())
                .map(|s| s.trim().to_owned());
            if data.all.is_some()
                || matches!(
                    data.kind.as_str(),
                    "Selector" | "URLTest" | "Fallback" | "LoadBalance" | "Relay"
                )
            {
                group_map.insert(
                    name.clone(),
                    ProxyGroup {
                        name,
                        group_type: data.kind,
                        now: data.now.unwrap_or_default(),
                        all: data.all.unwrap_or_default(),
                        icon,
                        hidden: data.hidden,
                    },
                );
            } else {
                nodes.push(ProxyNode {
                    name,
                    node_type: data.kind,
                    delay: data.history.and_then(|mut h| h.pop()).and_then(|h| h.delay),
                    udp: data.udp,
                    icon,
                    hidden: data.hidden,
                });
            }
        }
        let mut groups = Vec::with_capacity(group_map.len());
        // Borrow GLOBAL's order instead of duplicating all node names.
        if let Some(global) = group_map.remove("GLOBAL") {
            for name in &global.all {
                if let Some(group) = group_map.remove(name) {
                    groups.push(group);
                }
            }
            group_map.insert(global.name.clone(), global);
        }
        groups.extend(group_map.into_values());
        Ok((groups, nodes))
    }

    fn encode_path_segment(segment: &str) -> Result<String> {
        if segment.is_empty() || segment == "." || segment == ".." {
            anyhow::bail!("Invalid Mihomo API path segment: {:?}", segment);
        }
        Ok(urlencoding::encode(segment).into_owned())
    }

    pub async fn select_proxy(&self, group: &str, proxy: &str) -> Result<()> {
        let encoded_group = Self::encode_path_segment(group)?;
        let url = format!("{}/proxies/{}", self.base_url(), encoded_group);
        let body = serde_json::json!({ "name": proxy });
        self.request(self.client.put(&url).json(&body))
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    async fn lookup_provider_for_proxy(&self, name: &str) -> Option<String> {
        const TTL: Duration = Duration::from_secs(10);
        if let Ok(guard) = self.provider_index.read() {
            if let Some(cache) = guard.as_ref() {
                if cache.fetched_at.elapsed() < TTL {
                    return cache.proxy_to_provider.get(name).cloned();
                }
            }
        }
        let providers = self.get_proxy_providers().await.ok()?;
        let mut index = HashMap::new();
        if let Some(map) = providers.get("providers").and_then(|v| v.as_object()) {
            for (prov_name, prov) in map {
                if let Some(arr) = prov.get("proxies").and_then(|p| p.as_array()) {
                    for node in arr {
                        if let Some(node_name) = node.get("name").and_then(|s| s.as_str()) {
                            index
                                .entry(node_name.to_string())
                                .or_insert_with(|| prov_name.clone());
                        }
                    }
                }
            }
        }
        let found = index.get(name).cloned();
        if let Ok(mut guard) = self.provider_index.write() {
            *guard = Some(ProviderIndexCache {
                fetched_at: Instant::now(),
                proxy_to_provider: index,
            });
        }
        found
    }

    pub async fn test_delay(
        &self,
        name: &str,
        url: Option<&str>,
        timeout: Option<u64>,
    ) -> Result<u32> {
        let encoded_name = Self::encode_path_segment(name)?;
        let test_url = url.unwrap_or("https://www.gstatic.com/generate_204");
        let timeout_ms = timeout.unwrap_or(5000);
        let endpoint = format!(
            "{}/proxies/{}/delay?url={}&timeout={}",
            self.base_url(),
            encoded_name,
            urlencoding::encode(test_url),
            timeout_ms
        );
        let req_timeout = Duration::from_millis(timeout_ms.saturating_add(2500));
        let resp = self
            .request(self.client.get(&endpoint).timeout(req_timeout))
            .send()
            .await?;

        if resp.status().as_u16() == 404 {
            // Fallback: check cached provider index if node lives inside a proxy provider
            if let Some(prov_name) = self.lookup_provider_for_proxy(name).await {
                if let Ok(encoded_prov) = Self::encode_path_segment(&prov_name) {
                    let hc = format!(
                        "{}/providers/proxies/{}/{}/healthcheck?url={}&timeout={}",
                        self.base_url(),
                        encoded_prov,
                        encoded_name,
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
            .json::<RuleRows>()
            .await?;
        Ok(resp.rules.unwrap_or_default())
    }

    pub async fn get_connection_usage(&self) -> Result<crate::UsageSnapshot> {
        Ok(self
            .request(self.client.get(format!("{}/connections", self.base_url())))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?)
    }

    pub async fn get_connections_snapshot(&self) -> Result<ConnectionsSnapshot> {
        let url = format!("{}/connections", self.base_url());
        let resp = self
            .request(self.client.get(url))
            .send()
            .await?
            .error_for_status()?
            .json::<ConnectionRows>()
            .await?;
        Ok(ConnectionsSnapshot {
            download_total: resp.download_total,
            upload_total: resp.upload_total,
            connections: resp
                .connections
                .unwrap_or_default()
                .into_iter()
                .map(|row| row.0)
                .collect(),
        })
    }

    pub async fn get_connections(&self) -> Result<Vec<ConnectionItem>> {
        Ok(self.get_connections_snapshot().await?.connections)
    }

    pub async fn close_connection(&self, id: &str) -> Result<()> {
        let encoded_id = Self::encode_path_segment(id)?;
        let url = format!("{}/connections/{}", self.base_url(), encoded_id);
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
        let mut ips = Vec::new();
        for qtype in ["A", "AAAA"] {
            let url = format!(
                "{}/dns/query?name={}&type={}",
                self.base_url(),
                urlencoding::encode(host),
                qtype
            );
            let Ok(resp) = self.request(self.client.get(&url)).send().await else {
                continue;
            };
            let Ok(resp) = resp.error_for_status() else {
                continue;
            };
            let Ok(body) = resp.json::<Value>().await else {
                continue;
            };
            if let Some(answers) = body.get("Answer").and_then(|v| v.as_array()) {
                for ans in answers {
                    if let Some(data) = ans.get("data").and_then(|v| v.as_str()) {
                        if data.parse::<std::net::IpAddr>().is_ok()
                            && !ips.iter().any(|existing| existing == data)
                        {
                            ips.push(data.to_string());
                        }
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
        let encoded_name = Self::encode_path_segment(name)?;
        let url = format!("{}/providers/proxies/{}", self.base_url(), encoded_name);
        self.request(self.client.put(&url).timeout(Duration::from_secs(60)))
            .send()
            .await?
            .error_for_status()?;
        self.invalidate_provider_index();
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
        let encoded_name = Self::encode_path_segment(name)?;
        let url = format!("{}/providers/rules/{}", self.base_url(), encoded_name);
        self.request(self.client.put(&url).timeout(Duration::from_secs(60)))
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    /// Gracefully disable TUN and close active connections before stopping the Mihomo process.
    /// On Windows, waits briefly for Wintun route/DNS teardown when TUN disable succeeded.
    pub async fn graceful_teardown_tun(&self) {
        let tun_disabled = matches!(
            tokio::time::timeout(
                Duration::from_millis(2000),
                self.patch_configs(serde_json::json!({ "tun": { "enable": false } })),
            )
            .await,
            Ok(Ok(()))
        );
        let _ = tokio::time::timeout(Duration::from_millis(800), self.close_all_connections())
            .await;
        #[cfg(windows)]
        if tun_disabled {
            tokio::time::sleep(Duration::from_millis(350)).await;
        }
        #[cfg(not(windows))]
        let _ = tun_disabled;
    }

    /// Poll `/version` and `/proxies` until Mihomo controller is ready, `timeout` elapses,
    /// or `is_alive()` returns `false`.
    pub async fn wait_ready<F: FnMut() -> bool>(
        &self,
        timeout: Duration,
        mut is_alive: F,
    ) -> Result<String> {
        let deadline = tokio::time::Instant::now() + timeout;
        loop {
            if !is_alive() {
                anyhow::bail!("Mihomo process exited during startup");
            }
            if let Ok(ver) = self.get_version().await {
                if self.get_proxies().await.is_ok() {
                    return Ok(ver);
                }
            }
            if tokio::time::Instant::now() >= deadline {
                anyhow::bail!("Timed out waiting for Mihomo controller API");
            }
            tokio::time::sleep(Duration::from_millis(120)).await;
        }
    }
}

#[cfg(test)]
mod snapshot_tests {
    use super::*;

    #[test]
    fn dashboard_and_details_share_counters_and_routes() {
        let json = r#"{"downloadTotal":50,"uploadTotal":10,"connections":[
          {"id":"a","download":40,"upload":10,"chains":["DE","EU"],"metadata":{"host":"example.org","destinationGeoIP":null}},
          {"id":"b","download":10,"chains":["DIRECT"],"metadata":{}}
        ]}"#;
        let usage: crate::UsageSnapshot = serde_json::from_str(json).unwrap();
        let full: ConnectionRows = serde_json::from_str(json).unwrap();
        assert_eq!(usage.download_total, full.download_total);
        assert_eq!(usage.upload_total, full.upload_total);
        let rows = usage.connections.unwrap();
        let mut details: Vec<_> = full.connections.unwrap().into_iter().map(|c| c.0).collect();
        assert_eq!(rows[0].chains.as_ref().unwrap(), &details[0].chains);
        assert_eq!(details[0].host, "example.org");
        let mut totals = crate::TrafficAccounting::default();
        totals.update_from_usage(&rows);
        details[0].download += 5;
        totals.update_from_connections(&details);
        assert_eq!(
            (totals.total_down, totals.vpn_down, totals.vpn_up),
            (55, 45, 10)
        );
        totals.reset();
        assert_eq!(totals.total_down, 0);
    }

    #[test]
    fn nullable_lists_and_rule_type() {
        let empty: ConnectionRows = serde_json::from_str(r#"{"connections":null}"#).unwrap();
        assert!(empty.connections.is_none());
        let proxies: ProxyRows = serde_json::from_str(
            r#"{"proxies":{"a":{"history":null,"all":null,"type":"Direct"}}}"#,
        )
        .unwrap();
        assert_eq!(proxies.proxies["a"].kind, "Direct");
        let rows: RuleRows =
            serde_json::from_str(r#"{"rules":[{"type":"Match","proxy":"DIRECT"}]}"#).unwrap();
        assert_eq!(rows.rules.unwrap()[0].rule_type, "Match");
    }
}
