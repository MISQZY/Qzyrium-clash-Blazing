use super::types::{
    parse_sha256sums_entry, stable_release_for_target, AppReleaseTarget, GithubRelease,
};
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

pub(super) async fn fetch_stable_releases(
    client: &Client,
    repo: &str,
    target: AppReleaseTarget,
    timeout: Duration,
    mut should_stop: impl FnMut(&[GithubRelease]) -> bool,
) -> Result<Vec<GithubRelease>> {
    let mut matching = Vec::new();
    for page in 1..=5 {
        let batch: Vec<GithubRelease> = github_json(
            client,
            format!("https://api.github.com/repos/{repo}/releases?per_page=100&page={page}"),
            timeout,
        )
        .await?;
        let last = batch.len() < 100;
        matching.extend(
            batch
                .into_iter()
                .filter(|r| stable_release_for_target(r, target)),
        );
        if last || should_stop(&matching) {
            break;
        }
    }
    Ok(matching)
}

pub(super) fn lookup_sha256_in_sums_bytes(bytes: &[u8], asset_name: &str) -> Option<String> {
    let text = String::from_utf8_lossy(bytes);
    parse_sha256sums_entry(&text, asset_name)
}

pub fn apply_mirror(url: &str, mirror: &str) -> String {
    let m = mirror.trim().trim_end_matches('/');
    if m.is_empty() {
        url.to_string()
    } else {
        format!("{}/{}", m, url)
    }
}
