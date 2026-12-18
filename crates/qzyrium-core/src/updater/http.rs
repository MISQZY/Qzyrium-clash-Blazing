use anyhow::{bail, Result};
use reqwest::Client;
use std::sync::OnceLock;
use std::time::Duration;

pub(super) fn build_http_client(proxy_url: Option<&str>) -> Result<Client> {
    build_http_client_with_pool(proxy_url, true)
}

pub(super) fn build_http_client_with_pool(
    proxy_url: Option<&str>,
    allow_idle_pool: bool,
) -> Result<Client> {
    let mut builder =
        Client::builder().user_agent(format!("Qzyrium-clash/{}", env!("CARGO_PKG_VERSION")));
    if !allow_idle_pool {
        builder = builder.pool_max_idle_per_host(0);
    }
    if let Some(proxy) = proxy_url.map(str::trim).filter(|s| !s.is_empty()) {
        builder = builder.proxy(reqwest::Proxy::all(proxy)?);
    }
    Ok(builder.build()?)
}

pub(super) fn shared_http_client() -> Result<&'static Client> {
    static CLIENT: OnceLock<std::result::Result<Client, String>> = OnceLock::new();
    match CLIENT.get_or_init(|| build_http_client(None).map_err(|e| e.to_string())) {
        Ok(c) => Ok(c),
        Err(msg) => bail!("Failed to create shared updater HTTP client: {}", msg),
    }
}

pub(super) async fn read_response_capped(
    resp: reqwest::Response,
    max_bytes: usize,
) -> Result<Vec<u8>> {
    read_response_capped_with_progress(resp, max_bytes, None).await
}

pub(super) async fn read_response_capped_with_progress(
    mut resp: reqwest::Response,
    max_bytes: usize,
    on_progress: Option<&(dyn Fn(u8) + Send + Sync)>,
) -> Result<Vec<u8>> {
    let total = resp.content_length();
    if let Some(cl) = total {
        if cl as usize > max_bytes {
            bail!(
                "Response exceeds {} MiB size limit",
                max_bytes / (1024 * 1024)
            );
        }
    }
    let mut out = Vec::with_capacity(
        total
            .map(|n| (n as usize).min(max_bytes))
            .unwrap_or(64 * 1024),
    );
    let mut last_pct: u8 = u8::MAX;
    while let Some(chunk) = resp.chunk().await? {
        if out.len().saturating_add(chunk.len()) > max_bytes {
            bail!(
                "Response exceeds {} MiB size limit",
                max_bytes / (1024 * 1024)
            );
        }
        out.extend_from_slice(&chunk);
        if let (Some(cb), Some(total)) = (on_progress, total) {
            if total > 0 {
                let pct = ((out.len() as u128 * 100) / total as u128).min(100) as u8;
                if pct != last_pct {
                    last_pct = pct;
                    cb(pct);
                }
            }
        }
    }
    Ok(out)
}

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
