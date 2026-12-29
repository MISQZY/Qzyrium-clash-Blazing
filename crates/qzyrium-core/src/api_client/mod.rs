mod wire;

use crate::models::{ConnectionItem, ConnectionsSnapshot, ProxyGroup, ProxyNode, RuleItem};
use crate::net::{build_client, HttpClientOpts};
use crate::settings::{DEFAULT_CONTROLLER_PORT, DEFAULT_DELAY_TEST_URL};
use anyhow::Result;
use reqwest::{Client, RequestBuilder};
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};
use wire::{ConnectionRows, ProxyRows, RuleRows};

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
            follow_redirects: false,
            ..Default::default()
        })
        .unwrap_or_else(|err| {
            tracing::warn!(
                "Failed to initialize custom Mihomo HTTP client, using no-proxy fallback: {err}"
            );
            Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(10))
                .build()
                .expect("reqwest no-proxy fallback client")
        });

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
            .unwrap_or_else(|_| format!("http://127.0.0.1:{}", DEFAULT_CONTROLLER_PORT))
    }

    pub fn ws_url(&self) -> String {
        self.endpoint
            .read()
            .map(|e| e.ws_url.clone())
            .unwrap_or_else(|_| format!("ws://127.0.0.1:{}", DEFAULT_CONTROLLER_PORT))
    }

    pub fn secret(&self) -> Option<String> {
        self.endpoint.read().ok().and_then(|e| e.secret.clone())
    }

    fn endpoint_snapshot(&self) -> (String, Option<String>) {
        self.endpoint
            .read()
            .map(|e| (e.base_url.clone(), e.secret.clone()))
            .unwrap_or_else(|_| {
                (
                    format!("http://127.0.0.1:{}", DEFAULT_CONTROLLER_PORT),
                    None,
                )
            })
    }

    fn request_for(&self, method: reqwest::Method, path: &str) -> RequestBuilder {
        let (base_url, secret) = self.endpoint_snapshot();
        let builder = self.client.request(method, format!("{base_url}{path}"));
        if let Some(sec) = secret {
            if !sec.is_empty() {
                return builder.header("Authorization", format!("Bearer {}", sec));
            }
        }
        builder
    }

    async fn get_json<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        Ok(self
            .request_for(reqwest::Method::GET, path)
            .send()
            .await?
            .error_for_status()?
            .json::<T>()
            .await?)
    }

    async fn send_ok(&self, req: RequestBuilder) -> Result<()> {
        req.send().await?.error_for_status()?;
        Ok(())
    }

    pub async fn get_version(&self) -> Result<String> {
        let resp: Value = self.get_json("/version").await?;
        Ok(resp["version"].as_str().unwrap_or("unknown").to_string())
    }

    pub async fn get_configs(&self) -> Result<Value> {
        self.get_json("/configs").await
    }

    pub async fn patch_configs(&self, patch: Value) -> Result<()> {
        self.request_for(reqwest::Method::PATCH, "/configs")
            .json(&patch)
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    pub async fn reload_config(&self, config_path: &str) -> Result<()> {
        let body = serde_json::json!({ "path": config_path });
        self.request_for(reqwest::Method::PUT, "/configs?force=true")
            .json(&body)
            .send()
            .await?
            .error_for_status()?;
        self.invalidate_provider_index();
        Ok(())
    }

    pub async fn get_proxies(&self) -> Result<(Vec<ProxyGroup>, Vec<ProxyNode>)> {
        let resp: ProxyRows = self.get_json("/proxies").await?;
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
                    "Selector" | "URLTest" | "Fallback" | "LoadBalance" | "Relay" | "Smart"
                )
            {
                let fixed = data
                    .fixed
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty());
                group_map.insert(
                    name.clone(),
                    ProxyGroup {
                        name,
                        group_type: data.kind,
                        now: data.now.unwrap_or_default(),
                        fixed,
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
        let body = serde_json::json!({ "name": proxy });
        self.send_ok(
            self.request_for(reqwest::Method::PUT, &format!("/proxies/{}", encoded_group))
                .json(&body),
        )
        .await
    }

    /// Clear a manual `fixed` override on a `Fallback` or `URLTest` group (`DELETE /proxies/{group}`)
    /// so Mihomo resumes automatic node selection.
    pub async fn clear_fixed_proxy(&self, group: &str) -> Result<()> {
        let encoded_group = Self::encode_path_segment(group)?;
        self.send_ok(self.request_for(
            reqwest::Method::DELETE,
            &format!("/proxies/{}", encoded_group),
        ))
        .await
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
        let test_url = url.unwrap_or(DEFAULT_DELAY_TEST_URL);
        let timeout_ms = timeout.unwrap_or(5000).clamp(100, 60_000);
        let path = format!(
            "/proxies/{}/delay?url={}&timeout={}",
            encoded_name,
            urlencoding::encode(test_url),
            timeout_ms
        );
        let req_timeout = Duration::from_millis(timeout_ms.saturating_add(2500));
        let resp = self
            .request_for(reqwest::Method::GET, &path)
            .timeout(req_timeout)
            .send()
            .await?;

        if resp.status().as_u16() == 404 {
            // Fallback: check cached provider index if node lives inside a proxy provider
            if let Some(prov_name) = self.lookup_provider_for_proxy(name).await {
                if let Ok(encoded_prov) = Self::encode_path_segment(&prov_name) {
                    let hc_path = format!(
                        "/providers/proxies/{}/{}/healthcheck?url={}&timeout={}",
                        encoded_prov,
                        encoded_name,
                        urlencoding::encode(test_url),
                        timeout_ms
                    );
                    let hc_resp = self
                        .request_for(reqwest::Method::GET, &hc_path)
                        .timeout(req_timeout)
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
        use futures_util::stream::{self, StreamExt};

        let limit = concurrency.clamp(1, 32);
        stream::iter(names)
            .map(|name| {
                let api = self.clone();
                let u = url.clone();
                async move {
                    let delay = api
                        .test_delay(&name, u.as_deref(), timeout)
                        .await
                        .unwrap_or(0);
                    (name, delay)
                }
            })
            .buffer_unordered(limit)
            .collect()
            .await
    }

    pub async fn get_rules(&self) -> Result<Vec<RuleItem>> {
        let resp: RuleRows = self.get_json("/rules").await?;
        Ok(resp.rules.unwrap_or_default())
    }

    pub async fn get_connection_usage(&self) -> Result<crate::UsageSnapshot> {
        self.get_json("/connections").await
    }

    pub async fn get_connections_snapshot(&self) -> Result<ConnectionsSnapshot> {
        let resp: ConnectionRows = self.get_json("/connections").await?;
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
        self.send_ok(self.request_for(
            reqwest::Method::DELETE,
            &format!("/connections/{}", encoded_id),
        ))
        .await
    }

    /// Close a single connection, treating HTTP 404 (already closed) as success.
    pub async fn close_connection_or_gone(&self, id: &str) -> Result<()> {
        let encoded_id = Self::encode_path_segment(id)?;
        let resp = self
            .request_for(
                reqwest::Method::DELETE,
                &format!("/connections/{}", encoded_id),
            )
            .send()
            .await?;
        let status = resp.status();
        if status.is_success() || status == reqwest::StatusCode::NOT_FOUND {
            Ok(())
        } else {
            anyhow::bail!("HTTP {}", status)
        }
    }

    pub async fn close_all_connections(&self) -> Result<()> {
        self.send_ok(self.request_for(reqwest::Method::DELETE, "/connections"))
            .await
    }

    pub async fn resolve_host(&self, host: &str) -> Result<Vec<String>> {
        let mut ips = Vec::new();
        let encoded_host = urlencoding::encode(host);
        for qtype in ["A", "AAAA"] {
            let Ok(body) = self
                .get_json::<Value>(&format!("/dns/query?name={}&type={}", encoded_host, qtype))
                .await
            else {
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
        self.get_json("/providers/proxies").await
    }

    pub async fn update_proxy_provider(&self, name: &str) -> Result<()> {
        let encoded_name = Self::encode_path_segment(name)?;
        self.send_ok(
            self.request_for(
                reqwest::Method::PUT,
                &format!("/providers/proxies/{}", encoded_name),
            )
            .timeout(Duration::from_secs(60)),
        )
        .await?;
        self.invalidate_provider_index();
        Ok(())
    }

    pub async fn get_rule_providers(&self) -> Result<Value> {
        self.get_json("/providers/rules").await
    }

    pub async fn update_rule_provider(&self, name: &str) -> Result<()> {
        let encoded_name = Self::encode_path_segment(name)?;
        self.send_ok(
            self.request_for(
                reqwest::Method::PUT,
                &format!("/providers/rules/{}", encoded_name),
            )
            .timeout(Duration::from_secs(60)),
        )
        .await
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
        let _ =
            tokio::time::timeout(Duration::from_millis(800), self.close_all_connections()).await;
        #[cfg(windows)]
        if tun_disabled {
            tokio::time::sleep(Duration::from_millis(350)).await;
        }
        #[cfg(not(windows))]
        let _ = tun_disabled;
    }

    /// Poll `/version` and `/proxies` until Mihomo controller is ready, `timeout` elapses,
    /// or `is_alive()` returns `false`. Every probe and sleep is bounded by the remaining deadline.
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
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            if remaining.is_zero() {
                anyhow::bail!("Timed out waiting for Mihomo controller API");
            }
            let ver_budget = remaining.min(Duration::from_secs(1));
            if let Ok(Ok(ver)) = tokio::time::timeout(ver_budget, self.get_version()).await {
                let remaining_after_ver =
                    deadline.saturating_duration_since(tokio::time::Instant::now());
                if remaining_after_ver.is_zero() {
                    anyhow::bail!("Timed out waiting for Mihomo controller API");
                }
                let proxies_budget = remaining_after_ver.min(Duration::from_secs(2));
                if let Ok(Ok(_)) = tokio::time::timeout(proxies_budget, self.get_proxies()).await {
                    return Ok(ver);
                }
            }
            let sleep_budget = deadline.saturating_duration_since(tokio::time::Instant::now());
            if sleep_budget.is_zero() {
                anyhow::bail!("Timed out waiting for Mihomo controller API");
            }
            tokio::time::sleep(Duration::from_millis(120).min(sleep_budget)).await;
        }
    }
}

#[cfg(test)]
mod wait_ready_tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn wait_ready_enforces_overall_deadline_on_hanging_version_and_proxies() {
        // Case 1: /version hangs silently after accepting TCP
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let srv = tokio::spawn(async move {
            loop {
                if let Ok((mut sock, _)) = listener.accept().await {
                    tokio::spawn(async move {
                        let mut buf = [0u8; 512];
                        let _ = sock.read(&mut buf).await;
                        tokio::time::sleep(Duration::from_secs(10)).await;
                    });
                }
            }
        });
        let client = MihomoApiClient::new(port, None);
        let started = tokio::time::Instant::now();
        let err = client
            .wait_ready(Duration::from_millis(400), || true)
            .await
            .unwrap_err();
        let elapsed = started.elapsed();
        srv.abort();
        assert!(err.to_string().contains("Timed out"));
        assert!(
            elapsed < Duration::from_secs(2),
            "wait_ready overshot deadline: {elapsed:?}"
        );

        // Case 2: /version succeeds immediately, /proxies hangs
        let listener2 = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port2 = listener2.local_addr().unwrap().port();
        let srv2 = tokio::spawn(async move {
            loop {
                if let Ok((mut sock, _)) = listener2.accept().await {
                    tokio::spawn(async move {
                        let mut buf = [0u8; 1024];
                        let n = sock.read(&mut buf).await.unwrap_or(0);
                        let req = String::from_utf8_lossy(&buf[..n]);
                        if req.starts_with("GET /version") {
                            let body = r#"{"version":"v1.19.0"}"#;
                            let resp = format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                                body.len(),
                                body
                            );
                            let _ = sock.write_all(resp.as_bytes()).await;
                        } else {
                            tokio::time::sleep(Duration::from_secs(10)).await;
                        }
                    });
                }
            }
        });
        let client2 = MihomoApiClient::new(port2, None);
        let started2 = tokio::time::Instant::now();
        let err2 = client2
            .wait_ready(Duration::from_millis(400), || true)
            .await
            .unwrap_err();
        let elapsed2 = started2.elapsed();
        srv2.abort();
        assert!(err2.to_string().contains("Timed out"));
        assert!(
            elapsed2 < Duration::from_secs(2),
            "wait_ready overshot deadline on /proxies: {elapsed2:?}"
        );
    }

    #[tokio::test]
    async fn wait_ready_exits_when_is_alive_returns_false() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let client = MihomoApiClient::new(port, None);
        let err = client
            .wait_ready(Duration::from_secs(5), || false)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("exited during startup"));
    }
}
