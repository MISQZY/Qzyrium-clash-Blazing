#[cfg(feature = "backup-zip")]
mod archive;
mod sources;

pub use sources::{
    is_valid_asset_prefix, is_valid_github_repo, is_valid_release_tag, normalize_core_channel,
    resolve_core_source, resolve_core_source_from_settings,
};

use super::http::{apply_mirror, github_json};
#[cfg(feature = "backup-zip")]
use super::http::lookup_sha256_in_sums_bytes;
#[cfg(feature = "backup-zip")]
use super::types::extract_github_asset_sha256;
#[cfg(feature = "backup-zip")]
use crate::atomic::verify_sha256;
use crate::models::CoreVersionInfo;
use crate::net::{
    build_client, fetch_external_safe, is_security_policy_error, read_response_capped,
    shared_client, validate_external_url, with_proxy_fallback, HttpClientOpts, SafeFetchOpts,
};
#[cfg(any(feature = "backup-zip", test))]
use anyhow::bail;
use anyhow::{Context, Result};
#[cfg(feature = "backup-zip")]
use archive::unpack_core_archive;
use reqwest::header::HeaderMap;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sources::{
    extract_installed_version_token, is_official_repo_download_url, pick_core_asset,
    release_api_endpoint,
};
#[cfg(feature = "backup-zip")]
use std::path::Path;
use std::time::Duration;

pub const DEFAULT_MIHOMO_REPO: &str = "MetaCubeX/mihomo";
pub const PRIZRAK_CORE_REPO: &str = "legiz-ru/Prizrak-Core";
#[cfg(feature = "backup-zip")]
const MAX_CORE_ARCHIVE_BYTES: usize = 100 * 1024 * 1024;
const MAX_VERSION_TXT_BYTES: usize = 4 * 1024;
#[cfg(feature = "backup-zip")]
const MAX_CHECKSUMS_TXT_BYTES: usize = 2 * 1024 * 1024;

/// Decoupled descriptor for a Mihomo-compatible core release source on GitHub.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CoreSourceSpec {
    pub id: String,
    pub repo: String,
    pub tag: Option<String>,
    pub asset_prefix: String,
}

impl CoreSourceSpec {
    pub fn mihomo_stable() -> Self {
        Self {
            id: "stable".to_string(),
            repo: DEFAULT_MIHOMO_REPO.to_string(),
            tag: None,
            asset_prefix: "mihomo".to_string(),
        }
    }

    pub fn mihomo_alpha() -> Self {
        Self {
            id: "alpha".to_string(),
            repo: DEFAULT_MIHOMO_REPO.to_string(),
            tag: Some("Prerelease-Alpha".to_string()),
            asset_prefix: "mihomo".to_string(),
        }
    }

    pub fn prizrak_core() -> Self {
        Self {
            id: "prizrak".to_string(),
            repo: PRIZRAK_CORE_REPO.to_string(),
            tag: None,
            asset_prefix: "prizrak-core".to_string(),
        }
    }
}

fn env_https_proxy() -> Option<String> {
    for key in ["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"] {
        if let Ok(v) = std::env::var(key) {
            let trimmed = v.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

async fn fetch_https_capped_once(
    parsed: &reqwest::Url,
    timeout: Duration,
    max_bytes: usize,
    proxy_url: Option<&str>,
) -> Result<Vec<u8>> {
    let resp = fetch_external_safe(
        parsed,
        SafeFetchOpts {
            allow_http: false,
            max_redirects: 8,
            timeout,
            proxy_url,
            user_agent: Some("Qzyrium-Clash-Blaze"),
        },
        |u| validate_external_url(u, false),
        |_| HeaderMap::new(),
    )
    .await?
    .error_for_status()?;
    read_response_capped(resp, max_bytes).await
}

async fn fetch_https_capped(
    url_str: &str,
    timeout: Duration,
    max_bytes: usize,
    fallback_proxy: Option<&str>,
) -> Result<Vec<u8>> {
    let parsed = reqwest::Url::parse(url_str).context("Invalid HTTPS URL")?;
    validate_external_url(&parsed, false)?;
    let env_proxy = env_https_proxy();
    if let Some(ref proxy) = env_proxy {
        match fetch_https_capped_once(&parsed, timeout, max_bytes, Some(proxy)).await {
            Ok(bytes) => return Ok(bytes),
            Err(err) if is_security_policy_error(&err) => return Err(err),
            Err(_) => {}
        }
    }
    let dedup_fallback =
        fallback_proxy.filter(|p| env_proxy.as_deref() != Some(p.trim()));
    with_proxy_fallback(dedup_fallback, |proxy| {
        let parsed = parsed.clone();
        async move { fetch_https_capped_once(&parsed, timeout, max_bytes, proxy.as_deref()).await }
    })
    .await
}

async fn github_json_with_proxy<T: serde::de::DeserializeOwned>(
    url: &str,
    timeout: Duration,
    fallback_proxy: Option<&str>,
) -> Result<T> {
    with_proxy_fallback(fallback_proxy, |proxy| {
        let url = url.to_string();
        async move {
            let client = if let Some(ref p) = proxy {
                build_client(HttpClientOpts {
                    proxy_url: Some(p),
                    ..HttpClientOpts::default()
                })
                .context("Failed to create proxied GitHub API client")?
            } else {
                shared_client()?.clone()
            };
            github_json(&client, url, timeout).await
        }
    })
    .await
}

/// Check latest release for an explicit [`CoreSourceSpec`] (`MetaCubeX/mihomo`, `legiz-ru/Prizrak-Core`,
/// or a user-configured Mihomo-compatible GitHub repository), with optional fallback local proxy.
pub async fn check_core_release_for_source_with_proxy(
    installed_version: &str,
    source: &CoreSourceSpec,
    mirror: &str,
    fallback_proxy: Option<&str>,
) -> Result<CoreVersionInfo> {
    let api_url = release_api_endpoint(source);

    let resp: Value =
        github_json_with_proxy(&api_url, Duration::from_secs(15), fallback_proxy).await?;

    let mut latest = resp["tag_name"]
        .as_str()
        .or_else(|| resp["name"].as_str())
        .unwrap_or("unknown")
        .to_string();

    // Rolling channels (e.g. Prerelease-Alpha) publish exact build string in `version.txt`
    if source.tag.is_some() {
        if let Some(assets) = resp["assets"].as_array() {
            if let Some(ver_url) = assets
                .iter()
                .find(|a| {
                    a["name"]
                        .as_str()
                        .is_some_and(|n| n.eq_ignore_ascii_case("version.txt"))
                })
                .and_then(|a| a["browser_download_url"].as_str())
                .filter(|u| is_official_repo_download_url(u, &source.repo))
            {
                let mut candidates = Vec::new();
                let mirrored = apply_mirror(ver_url, mirror);
                if mirrored != ver_url {
                    candidates.push(mirrored);
                }
                candidates.push(ver_url.to_string());
                for cand in candidates {
                    if let Ok(bytes) = fetch_https_capped(
                        &cand,
                        Duration::from_secs(10),
                        MAX_VERSION_TXT_BYTES,
                        fallback_proxy,
                    )
                    .await
                    {
                        if let Ok(txt) = std::str::from_utf8(&bytes) {
                            let t = txt.trim();
                            if !t.is_empty() && t.len() <= 64 && is_valid_release_tag(t) {
                                latest = t.to_string();
                                break;
                            }
                        }
                    }
                }
            }
        }
    }

    let picked_asset = resp["assets"]
        .as_array()
        .and_then(|assets| pick_core_asset(assets, &source.asset_prefix));
    let download_url = picked_asset
        .and_then(|asset| asset["browser_download_url"].as_str())
        .map(|u| apply_mirror(u, mirror));

    let norm_latest = latest.trim_start_matches(['v', 'V']);
    let installed_token = extract_installed_version_token(installed_version);
    let update_available = download_url.is_some()
        && !norm_latest.is_empty()
        && installed_token
            .as_deref()
            .is_none_or(|tok| !tok.eq_ignore_ascii_case(norm_latest));

    Ok(CoreVersionInfo {
        installed_version: installed_version.to_string(),
        channel: source.id.clone(),
        latest_version: Some(latest),
        update_available,
        download_url,
        binary_path: None,
    })
}

#[cfg(feature = "backup-zip")]
async fn fetch_official_core_sha256(
    source: &CoreSourceSpec,
    asset_name: &str,
    fallback_proxy: Option<&str>,
) -> Result<String> {
    // Only query the exact release endpoint for this source (never fall back to /releases/latest
    // when a specific tag is pinned, preventing cross-tag digest confusion).
    let endpoint = release_api_endpoint(source);
    let json: Value =
        github_json_with_proxy(&endpoint, Duration::from_secs(15), fallback_proxy).await?;
    let Some(assets) = json["assets"].as_array() else {
        bail!(
            "No assets found on {} release for '{}'",
            source.repo,
            asset_name
        );
    };

    // 1. Check GitHub native asset digest (`sha256:...`)
    if let Some(hash) = assets
        .iter()
        .find(|a| a["name"].as_str() == Some(asset_name))
        .and_then(extract_github_asset_sha256)
    {
        return Ok(hash);
    }

    // 2. Fallback: inspect all checksum files (`checksums.txt`, `sha256sums*`, `SHA256SUMS*`)
    // directly from official github.com (never via mirror, capped at 2 MiB, SSRF-checked).
    for asset in assets {
        let Some(name) = asset["name"].as_str() else {
            continue;
        };
        let lower = name.to_ascii_lowercase();
        if lower != "checksums.txt" && !lower.starts_with("sha256sums") {
            continue;
        }
        let Some(cs_url) = asset["browser_download_url"].as_str() else {
            continue;
        };
        if !is_official_repo_download_url(cs_url, &source.repo) {
            continue;
        }
        if let Ok(bytes) = fetch_https_capped(
            cs_url,
            Duration::from_secs(15),
            MAX_CHECKSUMS_TXT_BYTES,
            fallback_proxy,
        )
        .await
        {
            if let Some(hash) = lookup_sha256_in_sums_bytes(&bytes, asset_name) {
                return Ok(hash);
            }
        }
    }

    bail!(
        "Could not verify official SHA-256 checksum for {} asset '{}'",
        source.repo,
        asset_name
    )
}

#[cfg(any(feature = "backup-zip", test))]
fn extract_matching_asset_from_url(parsed: &reqwest::Url, expected_prefix: &str) -> Option<String> {
    let raw_seg = parsed.path_segments().and_then(|mut s| s.next_back())?;
    let decoded_seg = urlencoding::decode(raw_seg)
        .map(|s| s.into_owned())
        .unwrap_or_else(|_| raw_seg.to_string());
    let seg_lower = decoded_seg.to_ascii_lowercase();
    if seg_lower.starts_with(expected_prefix)
        && (seg_lower.ends_with(".zip") || seg_lower.ends_with(".gz"))
    {
        Some(decoded_seg)
    } else {
        None
    }
}

#[cfg(any(feature = "backup-zip", test))]
fn extract_core_asset_name(parsed: &reqwest::Url, asset_prefix: &str) -> Result<String> {
    let expected_prefix = format!("{}-", asset_prefix.to_ascii_lowercase());
    if let Some(name) = extract_matching_asset_from_url(parsed, &expected_prefix) {
        return Ok(name);
    }
    for (k, v) in parsed.query_pairs() {
        if k.eq_ignore_ascii_case("url") {
            if let Ok(inner_url) = reqwest::Url::parse(v.trim()) {
                if validate_external_url(&inner_url, false).is_ok() {
                    if let Some(name) =
                        extract_matching_asset_from_url(&inner_url, &expected_prefix)
                    {
                        return Ok(name);
                    }
                }
            }
        }
    }
    bail!(
        "Core download URL does not point to a recognized '{}' archive",
        asset_prefix
    )
}

/// Download a core release archive for `source`, verify its official SHA-256 digest from GitHub,
/// and extract the executable atomically to `dest_binary`, with optional fallback local proxy.
#[cfg(feature = "backup-zip")]
pub async fn download_and_install_core_for_source_with_proxy(
    download_url: &str,
    source: &CoreSourceSpec,
    dest_binary: &Path,
    fallback_proxy: Option<&str>,
) -> Result<()> {
    let parsed = reqwest::Url::parse(download_url).context("Invalid core download URL")?;
    validate_external_url(&parsed, false).context("Core download URL failed security validation")?;

    let asset_name = extract_core_asset_name(&parsed, &source.asset_prefix)?;

    let expected_sha256 =
        fetch_official_core_sha256(source, &asset_name, fallback_proxy).await?;

    let bytes = fetch_https_capped(
        download_url,
        Duration::from_secs(120),
        MAX_CORE_ARCHIVE_BYTES,
        fallback_proxy,
    )
    .await?;

    let dest = dest_binary.to_path_buf();
    let is_zip = asset_name.to_ascii_lowercase().ends_with(".zip");
    let pref_lower = source.asset_prefix.to_ascii_lowercase();
    tokio::task::spawn_blocking(move || {
        verify_sha256(&bytes, &expected_sha256, "Core archive")?;
        unpack_core_archive(bytes, is_zip, &pref_lower, &dest)
    })
    .await
    .context("Core unpack task panicked")?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn fetch_https_capped_rejects_blocked_ip_even_with_proxy() {
        let err = fetch_https_capped(
            "https://127.0.0.1/mihomo.zip",
            Duration::from_secs(2),
            1024,
            Some("http://127.0.0.1:7895"),
        )
        .await
        .unwrap_err();
        assert!(is_security_policy_error(&err), "{err:#}");
    }

    #[test]
    fn extract_core_asset_name_handles_direct_and_query_url_mirror() {
        let direct = reqwest::Url::parse(
            "https://github.com/MetaCubeX/mihomo/releases/download/v1.19.0/mihomo-windows-amd64-v1-v1.19.0.zip",
        )
        .unwrap();
        assert_eq!(
            extract_core_asset_name(&direct, "mihomo").unwrap(),
            "mihomo-windows-amd64-v1-v1.19.0.zip"
        );

        let query_mirror = reqwest::Url::parse(
            "https://mirror.example.com/dl?url=https%3A%2F%2Fgithub.com%2FMetaCubeX%2Fmihomo%2Freleases%2Fdownload%2Fv1.19.0%2Fmihomo-linux-amd64-v1-v1.19.0.gz",
        )
        .unwrap();
        assert_eq!(
            extract_core_asset_name(&query_mirror, "mihomo").unwrap(),
            "mihomo-linux-amd64-v1-v1.19.0.gz"
        );

        let bad = reqwest::Url::parse(
            "https://mirror.example.com/dl?url=https%3A%2F%2Fexample.com%2Fnot-mihomo.exe",
        )
        .unwrap();
        assert!(extract_core_asset_name(&bad, "mihomo").is_err());
    }
}
