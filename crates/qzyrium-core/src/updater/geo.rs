use super::http::try_apply_mirror;
use crate::atomic::is_valid_sha256_hex;
use crate::net::{
    fetch_external_safe, read_response_capped, validate_external_url, with_proxy_fallback,
    SafeFetchOpts, APP_USER_AGENT,
};
use anyhow::{bail, Context, Result};
use reqwest::header::HeaderMap;
use ring::digest::{Context as DigestContext, SHA256};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::io::AsyncWriteExt;

pub const DEFAULT_GEO_COUNTRY_URL: &str =
    "https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest/country.mmdb";
pub const DEFAULT_GEO_GEOIP_URL: &str =
    "https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest/geoip.dat";
pub const DEFAULT_GEO_GEOSITE_URL: &str =
    "https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest/geosite.dat";

pub const MAX_GEO_FILE_BYTES: usize = 80 * 1024 * 1024;
const MIN_GEO_FILE_BYTES: usize = 16 * 1024;
const MAX_CHECKSUM_BYTES: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GeoDownloadOutcome {
    pub bytes: usize,
    pub used_mirror: bool,
    pub used_proxy: bool,
}

fn official_meta_rules_sha256_url(raw_url: &str) -> Option<reqwest::Url> {
    let parsed = reqwest::Url::parse(raw_url.trim()).ok()?;
    if parsed.scheme() != "https" {
        return None;
    }
    let host = parsed.host_str()?.to_ascii_lowercase();
    if host != "github.com" {
        return None;
    }
    let path = parsed.path();
    let lower_path = path.to_ascii_lowercase();
    if !lower_path.starts_with("/metacubex/meta-rules-dat/releases/download/") {
        return None;
    }
    if lower_path.ends_with(".sha256sum") {
        return None;
    }
    let new_path = format!("{}.sha256sum", parsed.path());
    let mut sum_url = parsed;
    sum_url.set_path(&new_path);
    Some(sum_url)
}

fn parse_sha256sum_line(body: &str) -> Result<String> {
    let token = body
        .split_whitespace()
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if !is_valid_sha256_hex(&token) {
        bail!("Invalid SHA-256 checksum response from geodata release");
    }
    Ok(token)
}

async fn fetch_official_geo_sha256(
    sum_url: &reqwest::Url,
    fallback_proxy: Option<&str>,
) -> Result<String> {
    // Always fetch `.sha256sum` directly from official GitHub (never through a third-party
    // mirror) so a compromised mirror cannot forge both the geodata payload and its digest.
    with_proxy_fallback(fallback_proxy, |proxy| {
        let sum_url = sum_url.clone();
        async move {
            let resp = fetch_external_safe(
                &sum_url,
                SafeFetchOpts {
                    allow_http: false,
                    max_redirects: 8,
                    timeout: Duration::from_secs(30),
                    proxy_url: proxy.as_deref(),
                    user_agent: Some(APP_USER_AGENT),
                },
                |u| validate_external_url(u, false),
                |_| HeaderMap::new(),
            )
            .await?
            .error_for_status()?;
            let bytes = read_response_capped(resp, MAX_CHECKSUM_BYTES).await?;
            let text = String::from_utf8(bytes)
                .context("Official geodata .sha256sum response is not valid UTF-8")?;
            parse_sha256sum_line(&text)
        }
    })
    .await
    .with_context(|| format!("Failed to fetch official geodata SHA-256 from {sum_url}"))
}

/// Download a GeoIP/GeoSite resource file atomically without a fallback proxy.
pub async fn download_geo_file(url: &str, mirror: &str, dest_path: &Path) -> Result<usize> {
    download_geo_file_with_proxy(url, mirror, dest_path, None).await
}

/// Download a GeoIP/GeoSite resource file atomically, falling back to `fallback_proxy`
/// on transient network errors (never on SSRF / security policy rejections).
pub async fn download_geo_file_with_proxy(
    url: &str,
    mirror: &str,
    dest_path: &Path,
    fallback_proxy: Option<&str>,
) -> Result<usize> {
    download_geo_file_with_proxy_detailed(url, mirror, dest_path, fallback_proxy)
        .await
        .map(|outcome| outcome.bytes)
}

/// Download a GeoIP/GeoSite resource file atomically via streaming temp file and report mirror/proxy metadata.
pub async fn download_geo_file_with_proxy_detailed(
    url: &str,
    mirror: &str,
    dest_path: &Path,
    fallback_proxy: Option<&str>,
) -> Result<GeoDownloadOutcome> {
    let expected_sha256 = match official_meta_rules_sha256_url(url) {
        Some(sum_url) => Some(fetch_official_geo_sha256(&sum_url, fallback_proxy).await?),
        None => None,
    };

    let final_url = try_apply_mirror(url, mirror)?;
    let used_mirror = !mirror.trim().is_empty() && final_url != url;
    let parsed = reqwest::Url::parse(&final_url).context("Invalid geodata URL")?;
    let parent = dest_path.parent().unwrap_or_else(|| Path::new("."));
    let parent_owned = parent.to_path_buf();
    tokio::fs::create_dir_all(&parent_owned)
        .await
        .with_context(|| format!("Failed to create directory {}", parent_owned.display()))?;
    let used_proxy = AtomicBool::new(false);
    let (tmp_path, len, actual_sha256) = with_proxy_fallback(fallback_proxy, |proxy| {
        used_proxy.store(proxy.is_some(), Ordering::Relaxed);
        let parsed = parsed.clone();
        let parent_dir = parent_owned.clone();
        async move {
            let mut resp = fetch_external_safe(
                &parsed,
                SafeFetchOpts {
                    allow_http: false,
                    max_redirects: 8,
                    timeout: Duration::from_secs(90),
                    proxy_url: proxy.as_deref(),
                    user_agent: Some(APP_USER_AGENT),
                },
                |u| validate_external_url(u, false),
                |_| HeaderMap::new(),
            )
            .await?
            .error_for_status()?;
            if let Some(cl) = resp.content_length() {
                if cl > MAX_GEO_FILE_BYTES as u64 {
                    bail!(
                        "Response exceeds {} MiB size limit",
                        MAX_GEO_FILE_BYTES / (1024 * 1024)
                    );
                }
            }
            let tmp_file = tokio::task::spawn_blocking(move || {
                tempfile::Builder::new()
                    .prefix(".geo-dl-")
                    .suffix(".tmp")
                    .tempfile_in(&parent_dir)
                    .context("Failed to create temporary geodata file")
            })
            .await
            .context("Geo temp file task panicked")??;
            let async_std = tmp_file
                .as_file()
                .try_clone()
                .context("Failed to clone temporary geodata handle")?;
            let mut async_file = tokio::fs::File::from_std(async_std);
            let mut hasher = DigestContext::new(&SHA256);
            let mut total = 0usize;
            while let Some(chunk) = resp.chunk().await? {
                total = total.saturating_add(chunk.len());
                if total > MAX_GEO_FILE_BYTES {
                    bail!(
                        "Response exceeds {} MiB size limit",
                        MAX_GEO_FILE_BYTES / (1024 * 1024)
                    );
                }
                hasher.update(&chunk);
                async_file
                    .write_all(&chunk)
                    .await
                    .context("Failed to write geodata chunk")?;
            }
            async_file
                .flush()
                .await
                .context("Failed to flush geodata buffer")?;
            async_file
                .sync_all()
                .await
                .context("Failed to sync geodata file")?;
            drop(async_file);
            let digest_hex = hex::encode(hasher.finish().as_ref());
            Ok((tmp_file, total, digest_hex))
        }
    })
    .await?;
    if len < MIN_GEO_FILE_BYTES {
        bail!("Downloaded geodata file is suspiciously small ({len} bytes)");
    }
    if let Some(expected) = expected_sha256.as_deref() {
        if !actual_sha256.eq_ignore_ascii_case(expected) {
            bail!("Downloaded geodata SHA-256 mismatch (expected {expected}, got {actual_sha256})");
        }
    }
    #[cfg(feature = "geo-mmdb")]
    let is_country_mmdb = dest_path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("country.mmdb"));
    #[cfg(feature = "geo-mmdb")]
    if is_country_mmdb {
        let probe_path = tmp_path.path().to_path_buf();
        tokio::task::spawn_blocking(move || {
            maxminddb::Reader::open_readfile(&probe_path)
                .map(|_| ())
                .context("Downloaded country.mmdb failed MaxMind DB validation")
        })
        .await
        .context("MMDB validation task panicked")??;
        crate::geo::LocalGeoIp::clear_cache();
    }
    let dest = dest_path.to_path_buf();
    tokio::task::spawn_blocking(move || crate::atomic::persist_with_retry(tmp_path, &dest))
        .await
        .context("Geo file persist task panicked")??;
    #[cfg(feature = "geo-mmdb")]
    if is_country_mmdb {
        crate::geo::LocalGeoIp::clear_cache();
    }
    Ok(GeoDownloadOutcome {
        bytes: len,
        used_mirror,
        used_proxy: used_proxy.load(Ordering::Relaxed),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn official_meta_rules_sha256_url_matches_only_official_github_releases() {
        assert_eq!(
            official_meta_rules_sha256_url(DEFAULT_GEO_COUNTRY_URL)
                .unwrap()
                .as_str(),
            "https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest/country.mmdb.sha256sum"
        );
        assert!(official_meta_rules_sha256_url("https://example.com/country.mmdb").is_none());
        assert!(official_meta_rules_sha256_url(
            "http://github.com/MetaCubeX/meta-rules-dat/releases/download/latest/country.mmdb"
        )
        .is_none());
    }

    #[test]
    fn parse_sha256sum_line_accepts_standard_format_and_rejects_garbage() {
        let h = "a".repeat(64);
        assert_eq!(
            parse_sha256sum_line(&format!("{h}  country.mmdb\n")).unwrap(),
            h
        );
        assert!(parse_sha256sum_line("not-a-hash  country.mmdb").is_err());
        assert!(parse_sha256sum_line("").is_err());
    }
}
