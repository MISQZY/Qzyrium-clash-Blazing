use super::models::{ConnectionItem, LogMessage, ProxyGroup, ProxyNode, RuleItem, TrafficSample};
use anyhow::Result;
use futures_util::StreamExt;
use reqwest::Client;
use serde_json::Value;
use std::time::Duration;
use tokio::sync::{broadcast, watch};
use tokio_tungstenite::connect_async;
use tracing::debug;

#[derive(Clone)]
pub struct MihomoApiClient {
    client: Client,
    pub base_url: String,
    pub ws_url: String,
    secret: Option<String>,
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
            base_url: format!("http://127.0.0.1:{}", port),
            ws_url: format!("ws://127.0.0.1:{}", port),
            secret,
        }
    }

    fn request(&self, builder: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        if let Some(ref sec) = self.secret {
            if !sec.is_empty() {
                return builder.header("Authorization", format!("Bearer {}", sec));
            }
        }
        builder
    }

    pub async fn get_version(&self) -> Result<String> {
        let url = format!("{}/version", self.base_url);
        let resp = self.request(self.client.get(&url)).send().await?.json::<Value>().await?;
        Ok(resp["version"].as_str().unwrap_or("unknown").to_string())
    }

    pub async fn get_configs(&self) -> Result<Value> {
        let url = format!("{}/configs", self.base_url);
        let resp = self.request(self.client.get(&url)).send().await?.error_for_status()?.json::<Value>().await?;
        Ok(resp)
    }

    pub async fn patch_configs(&self, patch: Value) -> Result<()> {
        let url = format!("{}/configs", self.base_url);
        self.request(self.client.patch(&url).json(&patch)).send().await?.error_for_status()?;
        Ok(())
    }

    pub async fn get_proxies(&self) -> Result<(Vec<ProxyGroup>, Vec<ProxyNode>)> {
        let url = format!("{}/proxies", self.base_url);
        let resp = self.request(self.client.get(&url)).send().await?.error_for_status()?.json::<Value>().await?;
        let mut groups = Vec::new();
        let mut nodes = Vec::new();

        if let Some(proxies) = resp.get("proxies").and_then(|v| v.as_object()) {
            for (name, data) in proxies {
                let p_type = data["type"].as_str().unwrap_or("").to_string();
                if ["Selector", "URLTest", "Fallback", "LoadBalance"].contains(&p_type.as_str()) {
                    let now = data["now"].as_str().unwrap_or("").to_string();
                    let all = data["all"]
                        .as_array()
                        .map(|arr| arr.iter().filter_map(|v| v.as_str().map(String::from)).collect())
                        .unwrap_or_default();
                    groups.push(ProxyGroup {
                        name: name.clone(),
                        group_type: p_type,
                        now,
                        all,
                    });
                } else if !["Direct", "Reject", "Pass", "Compatible"].contains(&p_type.as_str()) {
                    let delay = data["history"]
                        .as_array()
                        .and_then(|h| h.last())
                        .and_then(|item| item["delay"].as_u64())
                        .map(|d| d as u32);
                    nodes.push(ProxyNode {
                        name: name.clone(),
                        node_type: p_type,
                        delay,
                    });
                }
            }
        }
        Ok((groups, nodes))
    }

    pub async fn select_proxy(&self, group: &str, proxy: &str) -> Result<()> {
        let url = format!("{}/proxies/{}", self.base_url, urlencoding::encode(group));
        let body = serde_json::json!({ "name": proxy });
        self.request(self.client.put(&url).json(&body)).send().await?.error_for_status()?;
        Ok(())
    }

    pub async fn test_delay(&self, name: &str, url: Option<&str>, timeout: Option<u64>) -> Result<u32> {
        let test_url = url.unwrap_or("http://www.gstatic.com/generate_204");
        let timeout_ms = timeout.unwrap_or(5000);
        let endpoint = format!(
            "{}/proxies/{}/delay?url={}&timeout={}",
            self.base_url,
            urlencoding::encode(name),
            urlencoding::encode(test_url),
            timeout_ms
        );
        let resp = self.request(self.client.get(&endpoint)).send().await?.error_for_status()?.json::<Value>().await?;
        let delay = resp["delay"].as_u64().unwrap_or(0) as u32;
        Ok(delay)
    }

    pub async fn get_rules(&self) -> Result<Vec<RuleItem>> {
        let url = format!("{}/rules", self.base_url);
        let resp = self.request(self.client.get(&url)).send().await?.error_for_status()?.json::<Value>().await?;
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

    pub async fn get_connections(&self) -> Result<Vec<ConnectionItem>> {
        let url = format!("{}/connections", self.base_url);
        let resp = self.request(self.client.get(&url)).send().await?.error_for_status()?.json::<Value>().await?;
        let mut list = Vec::new();
        if let Some(conns) = resp.get("connections").and_then(|v| v.as_array()) {
            for item in conns {
                let id = item["id"].as_str().unwrap_or("").to_string();
                let metadata = &item["metadata"];
                let host = metadata["host"].as_str().unwrap_or("").to_string();
                let network = metadata["network"].as_str().unwrap_or("").to_string();
                let destination = format!(
                    "{}:{}",
                    metadata["destinationIP"].as_str().unwrap_or(""),
                    metadata["destinationPort"].as_str().unwrap_or("")
                );
                let upload = item["upload"].as_u64().unwrap_or(0);
                let download = item["download"].as_u64().unwrap_or(0);
                let rule = item["rule"].as_str().unwrap_or("").to_string();
                let chains = item["chains"]
                    .as_array()
                    .map(|arr| arr.iter().filter_map(|v| v.as_str().map(String::from)).collect())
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
                });
            }
        }
        Ok(list)
    }

    pub async fn close_connection(&self, id: &str) -> Result<()> {
        let url = format!("{}/connections/{}", self.base_url, id);
        self.request(self.client.delete(&url)).send().await?.error_for_status()?;
        Ok(())
    }

    pub async fn get_proxy_providers(&self) -> Result<Value> {
        let url = format!("{}/providers/proxies", self.base_url);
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
            self.base_url,
            urlencoding::encode(name)
        );
        self.request(self.client.put(&url))
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    pub async fn get_rule_providers(&self) -> Result<Value> {
        let url = format!("{}/providers/rules", self.base_url);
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
            self.base_url,
            urlencoding::encode(name)
        );
        self.request(self.client.put(&url))
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    pub fn start_traffic_stream(&self) -> watch::Receiver<TrafficSample> {
        let (tx, rx) = watch::channel(TrafficSample::default());
        let ws_url = format!("{}/traffic", self.ws_url);
        let secret = self.secret.clone();

        tokio::spawn(async move {
            loop {
                let mut ws_req = match tokio_tungstenite::tungstenite::client::IntoClientRequest::into_client_request(&ws_url) {
                    Ok(r) => r,
                    Err(_) => break,
                };
                if let Some(ref sec) = secret {
                    if !sec.is_empty() {
                        ws_req.headers_mut().insert(
                            "Authorization",
                            format!("Bearer {}", sec).parse().unwrap(),
                        );
                    }
                }

                if let Ok((mut ws_stream, _)) = connect_async(ws_req).await {
                    debug!("Connected to Mihomo traffic WebSocket");
                    while let Some(msg) = ws_stream.next().await {
                        if let Ok(msg) = msg {
                            if msg.is_text() {
                                if let Ok(val) = serde_json::from_str::<Value>(&msg.to_string()) {
                                    let sample = TrafficSample {
                                        up: val["up"].as_u64().unwrap_or(0),
                                        down: val["down"].as_u64().unwrap_or(0),
                                    };
                                    let _ = tx.send(sample);
                                }
                            }
                        } else {
                            break;
                        }
                    }
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        });

        rx
    }

    pub fn start_logs_stream(&self) -> broadcast::Receiver<LogMessage> {
        let (tx, rx) = broadcast::channel(256);
        let ws_url = format!("{}/logs", self.ws_url);
        let secret = self.secret.clone();

        tokio::spawn(async move {
            loop {
                let mut ws_req = match tokio_tungstenite::tungstenite::client::IntoClientRequest::into_client_request(&ws_url) {
                    Ok(r) => r,
                    Err(_) => break,
                };
                if let Some(ref sec) = secret {
                    if !sec.is_empty() {
                        ws_req.headers_mut().insert(
                            "Authorization",
                            format!("Bearer {}", sec).parse().unwrap(),
                        );
                    }
                }

                if let Ok((mut ws_stream, _)) = connect_async(ws_req).await {
                    debug!("Connected to Mihomo logs WebSocket");
                    while let Some(msg) = ws_stream.next().await {
                        if let Ok(msg) = msg {
                            if msg.is_text() {
                                if let Ok(val) = serde_json::from_str::<Value>(&msg.to_string()) {
                                    let log_entry = LogMessage {
                                        log_type: val["type"].as_str().unwrap_or("info").to_string(),
                                        payload: val["payload"].as_str().unwrap_or("").to_string(),
                                        time: chrono::Local::now().format("%H:%M:%S").to_string(),
                                    };
                                    let _ = tx.send(log_entry);
                                }
                            }
                        } else {
                            break;
                        }
                    }
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        });

        rx
    }
}
