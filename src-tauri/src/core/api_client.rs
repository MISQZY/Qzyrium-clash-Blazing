use anyhow::Result;
use futures_util::StreamExt;
use reqwest::Client;
use serde_json::Value;
use std::time::Duration;
use tokio::sync::{broadcast, watch};
use tokio_tungstenite::connect_async;
use tracing::{debug, info};

#[derive(Clone)]
pub struct MihomoApiClient {
    client: Client,
    base_url: String,
    secret: Option<String>,
    target_tx: watch::Sender<(u16, Option<String>)>,
}

impl MihomoApiClient {
    pub fn new(port: u16, secret: Option<String>) -> Self {
        let client = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(10))
            .build()
            .unwrap_or_default();

        let (target_tx, _) = watch::channel((port, secret.clone()));
        Self {
            target_tx,
            client,
            base_url: format!("http://127.0.0.1:{}", port),
            secret,
        }
    }

    pub fn update_target(&mut self, port: u16, secret: Option<String>) {
        self.base_url = format!("http://127.0.0.1:{}", port);
        self.secret = secret.clone();
        self.target_tx.send_if_modified(|target| {
            let next = (port, secret);
            if *target == next { return false; }
            *target = next;
            true
        });
    }

    fn request(&self, builder: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        if let Some(ref sec) = self.secret {
            builder.header("Authorization", format!("Bearer {}", sec))
        } else {
            builder
        }
    }

    pub async fn get_version(&self) -> Result<Value> {
        let url = format!("{}/version", self.base_url);
        let resp = self.request(self.client.get(&url)).send().await?.error_for_status()?.json::<Value>().await?;
        Ok(resp)
    }

    pub async fn get_configs(&self) -> Result<Value> {
        let url = format!("{}/configs", self.base_url);
        let resp = self.request(self.client.get(&url)).send().await?.error_for_status()?.json::<Value>().await?;
        Ok(resp)
    }

    pub async fn get_mixed_port(&self) -> Result<u16> {
        let config = self.get_configs().await?;
        config["mixed-port"].as_u64()
            .filter(|port| (1..=65535).contains(port))
            .map(|port| port as u16)
            .ok_or_else(|| anyhow::anyhow!("Invalid running core proxy port"))
    }

    pub async fn patch_configs(&self, patch: Value) -> Result<()> {
        let url = format!("{}/configs", self.base_url);
        self.request(self.client.patch(&url).json(&patch)).send().await?.error_for_status()?;
        Ok(())
    }

    pub async fn get_proxies(&self) -> Result<Value> {
        let url = format!("{}/proxies", self.base_url);
        let resp = self.request(self.client.get(&url)).send().await?.error_for_status()?.json::<Value>().await?;
        Ok(resp.get("proxies").filter(|value| value.is_object()).cloned().unwrap_or(Value::Object(Default::default())))
    }

    pub async fn select_proxy(&self, group: &str, proxy: &str) -> Result<()> {
        let url = format!("{}/proxies/{}", self.base_url, urlencoding::encode(group));
        let body = serde_json::json!({ "name": proxy });
        self.request(self.client.put(&url).json(&body)).send().await?.error_for_status()?;
        Ok(())
    }

    pub async fn test_delay(&self, name: &str, url: Option<&str>, timeout: Option<u64>) -> Result<u64> {
        let test_url = url.unwrap_or("http://www.gstatic.com/generate_204");
        let timeout_ms = timeout.unwrap_or(5000);
        if !(100..=60000).contains(&timeout_ms) { anyhow::bail!("Invalid latency test timeout"); }
        let endpoint = format!(
            "{}/proxies/{}/delay?url={}&timeout={}",
            self.base_url,
            urlencoding::encode(name),
            urlencoding::encode(test_url),
            timeout_ms
        );
        let resp = self.request(self.client.get(&endpoint)
            .timeout(Duration::from_millis(timeout_ms + 1000)))
            .send().await?.error_for_status()?.json::<Value>().await?;
        let delay = resp.get("delay").and_then(|v| v.as_u64())
            .ok_or_else(|| anyhow::anyhow!("Mihomo returned no delay measurement"))?;
        Ok(delay)
    }

    pub async fn check_services(&self, name: &str) -> Result<Value> {
        let targets = [
            ("youtube", "https://www.youtube.com"),
            ("netflix", "https://www.netflix.com"),
            ("google", "https://www.google.com"),
            ("openai", "https://chatgpt.com"),
            ("telegram", "https://web.telegram.org"),
            ("github", "https://github.com"),
        ];

        let mut results = Vec::new();
        for (id, url) in targets {
            let delay_res = self.test_delay(name, Some(url), Some(7000)).await;
            match delay_res {
                Ok(delay) => {
                    results.push(serde_json::json!({
                        "id": id,
                        "status": "available",
                        "delay": delay
                    }));
                }
                Err(_) => {
                    results.push(serde_json::json!({
                        "id": id,
                        "status": "unreachable"
                    }));
                }
            }
        }
        Ok(Value::Array(results))
    }

    pub async fn get_rules(&self) -> Result<Value> {
        let url = format!("{}/rules", self.base_url);
        let resp = self.request(self.client.get(&url)).send().await?.error_for_status()?.json::<Value>().await?;
        Ok(resp.get("rules").filter(|value| value.is_array()).cloned().unwrap_or(Value::Array(Default::default())))
    }

    pub async fn get_connections(&self) -> Result<Value> {
        let url = format!("{}/connections", self.base_url);
        let mut resp = self.request(self.client.get(&url)).send().await?.error_for_status()?.json::<Value>().await?;
        if !resp.is_object() { anyhow::bail!("Invalid connections response"); }
        // Mihomo serializes an empty Go slice as null; the renderer requires an array.
        if !resp["connections"].is_array() { resp["connections"] = serde_json::json!([]); }
        Ok(resp)
    }

    pub async fn close_connection(&self, id: &str) -> Result<()> {
        let url = format!("{}/connections/{}", self.base_url, urlencoding::encode(id));
        self.request(self.client.delete(&url)).send().await?.error_for_status()?;
        Ok(())
    }

    pub async fn close_all_connections(&self) -> Result<()> {
        let url = format!("{}/connections", self.base_url);
        self.request(self.client.delete(&url)).send().await?.error_for_status()?;
        Ok(())
    }

    pub async fn get_providers(&self, kind: &str) -> Result<Value> {
        if !["proxies", "rules"].contains(&kind) { anyhow::bail!("Invalid provider kind"); }
        let url = format!("{}/providers/{}", self.base_url, kind);
        let resp = self.request(self.client.get(&url)).send().await?.error_for_status()?.json::<Value>().await?;
        let summaries: Vec<Value> = resp.get("providers").and_then(Value::as_object).into_iter()
            .flat_map(|providers| providers.iter()).map(|(name, provider)| serde_json::json!({
                "name": name,
                "vehicleType": provider.get("vehicleType").and_then(Value::as_str).unwrap_or("Unknown"),
                "updatedAt": provider.get("updatedAt"),
                "itemCount": if kind == "rules" { provider.get("ruleCount").and_then(Value::as_u64).unwrap_or(0) }
                    else { provider.get("proxies").and_then(Value::as_array).map_or(0, |items| items.len() as u64) }
            })).collect();
        Ok(Value::Array(summaries))
    }

    pub async fn update_provider(&self, kind: &str, name: &str) -> Result<()> {
        if !["proxies", "rules"].contains(&kind) { anyhow::bail!("Invalid provider kind"); }
        let url = format!("{}/providers/{}/{}", self.base_url, kind, urlencoding::encode(name));
        self.request(self.client.put(&url)).send().await?.error_for_status()?;
        Ok(())
    }

    pub fn start_traffic_ws(&self, tx: broadcast::Sender<Value>) {
        self.start_ws("traffic", tx);
    }

    pub fn start_logs_ws(&self, tx: broadcast::Sender<Value>) {
        self.start_ws("logs", tx);
    }

    fn start_ws(&self, endpoint: &'static str, tx: broadcast::Sender<Value>) {
        let mut target_rx = self.target_tx.subscribe();
        tauri::async_runtime::spawn(async move {
            loop {
                let (port, secret) = target_rx.borrow_and_update().clone();
                let mut ws_url = format!("ws://127.0.0.1:{}/{}", port, endpoint);
                if let Some(secret) = secret {
                    ws_url.push_str("?token=");
                    ws_url.push_str(&urlencoding::encode(&secret));
                }
                // A target change cancels connection, reading, or retry delay immediately.
                tokio::select! {
                    changed = target_rx.changed() => {
                        if changed.is_err() { break; }
                    }
                    _ = async {
                        match tokio::time::timeout(Duration::from_secs(10), connect_async(&ws_url)).await {
                            Ok(Ok((ws_stream, _))) => {
                                info!("Connected to Mihomo {} WebSocket", endpoint);
                                let (_, mut read) = ws_stream.split();
                                while let Some(msg_result) = read.next().await {
                                    match msg_result {
                                        Ok(msg) if msg.is_text() => {
                                            if let Ok(val) = serde_json::from_str::<Value>(&msg.to_string()) {
                                                let _ = tx.send(val);
                                            }
                                        }
                                        Ok(msg) if msg.is_close() => break,
                                        Err(_) => break,
                                        _ => {}
                                    }
                                }
                            }
                            _ => debug!("Mihomo {} WebSocket unavailable; retrying", endpoint),
                        }
                        tokio::time::sleep(Duration::from_secs(3)).await;
                    } => {}
                }
            }
        });
    }
}
