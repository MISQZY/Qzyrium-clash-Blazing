use super::http::try_apply_mirror;
use crate::net::{
    fetch_external_safe, validate_external_url, with_proxy_fallback, SafeFetchOpts, APP_USER_AGENT,
};
use anyhow::{bail, Context, Result};
use reqwest::header::HeaderMap;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub const DEFAULT_GEO_COUNTRY_URL: &str =
    "https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest/country.mmdb";
pub const DEFAULT_GEO_GEOIP_URL: &str =
    "https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest/geoip.dat";
pub const DEFAULT_GEO_GEOSITE_URL: &str =
    "https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest/geosite.dat";

pub const MAX_GEO_FILE_BYTES: usize = 80 * 1024 * 1024;
const MIN_GEO_FILE_BYTES: usize = 16 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GeoDownloadOutcome {
    pub bytes: usize,
    pub used_mirror: bool,
    pub used_proxy: bool,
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
    let final_url = try_apply_mirror(url, mirror)?;
    let used_mirror = !mirror.trim().is_empty() && final_url != url;
    let parsed = reqwest::Url::parse(&final_url).context("Invalid geodata URL")?;
    let parent = dest_path.parent().unwrap_or_else(|| Path::new("."));
    let parent_owned = parent.to_path_buf();
    tokio::fs::create_dir_all(&parent_owned)
        .await
        .with_context(|| format!("Failed to create directory {}", parent_owned.display()))?;
    let used_proxy = AtomicBool::new(false);
    let (tmp_path, len) = with_proxy_fallback(fallback_proxy, |proxy| {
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
            let mut tmp_file = tokio::task::spawn_blocking(move || {
                tempfile::Builder::new()
                    .prefix(".geo-dl-")
                    .suffix(".tmp")
                    .tempfile_in(&parent_dir)
                    .context("Failed to create temporary geodata file")
            })
            .await
            .context("Geo temp file task panicked")??;
            let mut total = 0usize;
            {
                let mut sync_file = std::io::BufWriter::with_capacity(64 * 1024, tmp_file.as_file_mut());
                while let Some(chunk) = resp.chunk().await? {
                    total = total.saturating_add(chunk.len());
                    if total > MAX_GEO_FILE_BYTES {
                        bail!(
                            "Response exceeds {} MiB size limit",
                            MAX_GEO_FILE_BYTES / (1024 * 1024)
                        );
                    }
                    sync_file
                        .write_all(&chunk)
                        .context("Failed to write geodata chunk")?;
                }
                sync_file
                    .flush()
                    .context("Failed to flush geodata buffer")?;
            }
            let tmp_file = tokio::task::spawn_blocking(move || -> Result<tempfile::NamedTempFile> {
                tmp_file
                    .as_file()
                    .sync_all()
                    .context("Failed to sync geodata file")?;
                Ok(tmp_file)
            })
            .await
            .context("Geo sync task panicked")??;
            Ok((tmp_file, total))
        }
    })
    .await?;
    if len < MIN_GEO_FILE_BYTES {
        bail!("Downloaded geodata file is suspiciously small ({len} bytes)");
    }
    #[cfg(feature = "geo-mmdb")]
    let is_country_mmdb = dest_path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("country.mmdb"));
    #[cfg(feature = "geo-mmdb")]
    if is_country_mmdb {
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
