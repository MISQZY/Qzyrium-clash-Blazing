use anyhow::Result;
use futures_util::StreamExt;
use reqwest::Client;
use serde_json::Value;
use std::time::Duration;
use tokio::sync::broadcast;
use tokio_tungstenite::connect_async;
use tracing::{debug, info};

#[derive(Clone)]
pub struct MihomoApiClient {
    client: Client,
    base_url: String,
    secret: Option<String>,
}

impl MihomoApiClient {
    pub fn new(port: u16, secret: Option<String>) -> Self {
        let client = Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
            .unwrap_or_default();

        Self {
            client,
            base_url: format!("http://127.0.0.1:{}", port),
            secret,
        }
    }

    pub fn update_target(&mut self, port: u16, secret: Option<String>) {
        self.base_url = format!("http://127.0.0.1:{}", port);
        self.secret = secret;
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
        let resp = self.request(self.client.get(&url)).send().await?.json::<Value>().await?;
        Ok(resp)
    }

    pub async fn get_configs(&self) -> Result<Value> {
        let url = format!("{}/configs", self.base_url);
        let resp = self.request(self.client.get(&url)).send().await?.json::<Value>().await?;
        Ok(resp)
    }

    pub async fn patch_configs(&self, patch: Value) -> Result<()> {
        let url = format!("{}/configs", self.base_url);
        self.request(self.client.patch(&url).json(&patch)).send().await?.error_for_status()?;
        Ok(())
    }

    pub async fn get_proxies(&self) -> Result<Value> {
        let url = format!("{}/proxies", self.base_url);
        let resp = self.request(self.client.get(&url)).send().await?.json::<Value>().await?;
        Ok(resp.get("proxies").cloned().unwrap_or(Value::Object(Default::default())))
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
        let endpoint = format!(
            "{}/proxies/{}/delay?url={}&timeout={}",
            self.base_url,
            urlencoding::encode(name),
            urlencoding::encode(test_url),
            timeout_ms
        );
        let resp = self.request(self.client.get(&endpoint)).send().await?.json::<Value>().await?;
        let delay = resp.get("delay").and_then(|v| v.as_u64()).unwrap_or(0);
        Ok(delay)
    }

    pub async fn get_rules(&self) -> Result<Value> {
        let url = format!("{}/rules", self.base_url);
        let resp = self.request(self.client.get(&url)).send().await?.json::<Value>().await?;
        Ok(resp.get("rules").cloned().unwrap_or(Value::Array(Default::default())))
    }

    pub async fn get_connections(&self) -> Result<Value> {
        let url = format!("{}/connections", self.base_url);
        let resp = self.request(self.client.get(&url)).send().await?.json::<Value>().await?;
        Ok(resp)
    }

    pub async fn close_connection(&self, id: &str) -> Result<()> {
        let url = format!("{}/connections/{}", self.base_url, id);
        self.request(self.client.delete(&url)).send().await?.error_for_status()?;
        Ok(())
    }

    pub async fn close_all_connections(&self) -> Result<()> {
        let url = format!("{}/connections", self.base_url);
        self.request(self.client.delete(&url)).send().await?.error_for_status()?;
        Ok(())
    }

    pub async fn get_providers(&self, kind: &str) -> Result<Value> {
        let url = format!("{}/providers/{}", self.base_url, kind);
        let resp = self.request(self.client.get(&url)).send().await?.json::<Value>().await?;
        Ok(resp.get("providers").cloned().unwrap_or(Value::Object(Default::default())))
    }

    pub async fn update_provider(&self, kind: &str, name: &str) -> Result<()> {
        let url = format!("{}/providers/{}/{}", self.base_url, kind, urlencoding::encode(name));
        self.request(self.client.put(&url)).send().await?.error_for_status()?;
        Ok(())
    }

    pub fn start_traffic_ws(&self, port: u16, secret: Option<String>, tx: broadcast::Sender<Value>) {
        let ws_url = if let Some(ref sec) = secret {
            format!("ws://127.0.0.1:{}/traffic?token={}", port, sec)
        } else {
            format!("ws://127.0.0.1:{}/traffic", port)
        };
        tauri::async_runtime::spawn(async move {
            loop {
                match connect_async(&ws_url).await {
                    Ok((ws_stream, _)) => {
                        info!("Connected to Mihomo traffic WebSocket");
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
                    Err(e) => {
                        debug!("Traffic WebSocket connection retry in 3s: {}", e);
                    }
                }
                tokio::time::sleep(Duration::from_secs(3)).await;
            }
        });
    }

    pub fn start_logs_ws(&self, port: u16, tx: broadcast::Sender<Value>) {
        let ws_url = format!("ws://127.0.0.1:{}/logs", port);
        tauri::async_runtime::spawn(async move {
            loop {
                match connect_async(&ws_url).await {
                    Ok((ws_stream, _)) => {
                        info!("Connected to Mihomo logs WebSocket");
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
                    Err(e) => {
                        debug!("Logs WebSocket connection retry in 2s: {}", e);
                    }
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        });
    }
}
