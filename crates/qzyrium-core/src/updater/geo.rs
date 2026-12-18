use super::http::{apply_mirror, read_response_capped, shared_http_client};
use crate::atomic::write_atomic;
use anyhow::{bail, Context, Result};
use std::path::Path;
use std::time::Duration;

const MAX_GEO_FILE_BYTES: usize = 80 * 1024 * 1024;
const MIN_GEO_FILE_BYTES: usize = 16 * 1024;

/// Download a GeoIP/GeoSite resource file atomically.
pub async fn download_geo_file(url: &str, mirror: &str, dest_path: &Path) -> Result<usize> {
    let final_url = apply_mirror(url, mirror);
    let parsed = reqwest::Url::parse(&final_url).context("Invalid geodata URL")?;
    crate::profile_manager::validate_external_url(&parsed, false)?;
    let client = shared_http_client()?;
    let resp = client
        .get(parsed)
        .timeout(Duration::from_secs(90))
        .send()
        .await?
        .error_for_status()?;
    crate::profile_manager::validate_external_url(resp.url(), false)?;
    let bytes = read_response_capped(resp, MAX_GEO_FILE_BYTES).await?;
    if bytes.len() < MIN_GEO_FILE_BYTES {
        bail!(
            "Downloaded geodata file is suspiciously small ({} bytes)",
            bytes.len()
        );
    }
    let len = bytes.len();
    let dest = dest_path.to_path_buf();
    tokio::task::spawn_blocking(move || write_atomic(&dest, &bytes, false))
        .await
        .context("Geo file save task panicked")??;
    if dest_path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("country.mmdb"))
    {
        crate::geo::LocalGeoIp::clear_cache();
    }
    Ok(len)
}
