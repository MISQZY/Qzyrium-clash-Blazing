use super::http::try_apply_mirror;
use crate::atomic::write_atomic;
use crate::net::{
    fetch_external_safe, read_response_capped, validate_external_url, with_proxy_fallback,
    SafeFetchOpts, APP_USER_AGENT,
};
use anyhow::{bail, Context, Result};
use reqwest::header::HeaderMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub const DEFAULT_GEO_COUNTRY_URL: &str =
    "https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest/country.mmdb";
pub const DEFAULT_GEO_GEOIP_URL: &str =
    "https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest/geoip.dat";
pub const DEFAULT_GEO_GEOSITE_URL: &str =
    "https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest/geosite.dat";

const MAX_GEO_FILE_BYTES: usize = 80 * 1024 * 1024;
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

/// Download a GeoIP/GeoSite resource file atomically and report mirror/proxy metadata.
pub async fn download_geo_file_with_proxy_detailed(
    url: &str,
    mirror: &str,
    dest_path: &Path,
    fallback_proxy: Option<&str>,
) -> Result<GeoDownloadOutcome> {
    let final_url = try_apply_mirror(url, mirror)?;
    let used_mirror = !mirror.trim().is_empty() && final_url != url;
    let parsed = reqwest::Url::parse(&final_url).context("Invalid geodata URL")?;
    let used_proxy = AtomicBool::new(false);
    let bytes = with_proxy_fallback(fallback_proxy, |proxy| {
        used_proxy.store(proxy.is_some(), Ordering::Relaxed);
        let parsed = parsed.clone();
        async move {
            let resp = fetch_external_safe(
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
            read_response_capped(resp, MAX_GEO_FILE_BYTES).await
        }
    })
    .await?;
    if bytes.len() < MIN_GEO_FILE_BYTES {
        bail!(
            "Downloaded geodata file is suspiciously small ({} bytes)",
            bytes.len()
        );
    }
    let len = bytes.len();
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
    tokio::task::spawn_blocking(move || write_atomic(&dest, &bytes, false))
        .await
        .context("Geo file save task panicked")??;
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
