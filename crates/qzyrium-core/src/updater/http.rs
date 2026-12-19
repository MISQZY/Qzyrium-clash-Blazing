use crate::net::read_response_capped;
use anyhow::Result;
use reqwest::Client;
use std::time::Duration;

pub(super) async fn github_json<T: serde::de::DeserializeOwned>(
    client: &Client,
    url: String,
    timeout: Duration,
) -> Result<T> {
    let resp = client
        .get(url)
        .timeout(timeout)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await?
        .error_for_status()?;
    let bytes = read_response_capped(resp, 4 * 1024 * 1024).await?;
    Ok(serde_json::from_slice(&bytes)?)
}

pub fn apply_mirror(url: &str, mirror: &str) -> String {
    let m = mirror.trim().trim_end_matches('/');
    if m.is_empty() {
        url.to_string()
    } else {
        format!("{}/{}", m, url)
    }
}
