use super::http::{apply_mirror, github_json};
use super::types::{extract_github_asset_sha256, parse_sha256sums_entry};
use crate::atomic::{verify_sha256, write_atomic_executable};
use crate::models::CoreVersionInfo;
use crate::net::{read_response_capped, shared_client};
use anyhow::{bail, Context, Result};
use reqwest::Client;
use serde_json::Value;
use std::io::Read;
use std::path::Path;
use std::time::Duration;

const MIHOMO_REPO: &str = "MetaCubeX/mihomo";
const MAX_CORE_ARCHIVE_BYTES: usize = 100 * 1024 * 1024;
const MAX_CORE_BINARY_BYTES: usize = 200 * 1024 * 1024;

fn pick_mihomo_asset(assets: &[Value]) -> Option<&Value> {
    let is_go_legacy = |name: &str| {
        name.contains("-go1")
            && name
                .split("-go1")
                .nth(1)
                .and_then(|s| s.chars().next())
                .is_some_and(|c| c.is_ascii_digit())
    };
    let ext = if cfg!(windows) { ".zip" } else { ".gz" };

    if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        // Prefer v1 (universal x86-64) -> compatible -> generic, avoiding AVX2 v3 SIGILL & go1xx
        let candidates: [&dyn Fn(&str) -> bool; 4] = [
            &|n| n.starts_with("mihomo-windows-amd64-v1-") && n.ends_with(".zip") && !is_go_legacy(n),
            &|n| {
                n.starts_with("mihomo-windows-amd64-compatible-")
                    && n.ends_with(".zip")
                    && !is_go_legacy(n)
            },
            &|n| {
                n.starts_with("mihomo-windows-amd64-")
                    && !n.contains("-v2-")
                    && !n.contains("-v3-")
                    && n.ends_with(".zip")
                    && !is_go_legacy(n)
            },
            &|n| n.starts_with("mihomo-windows-amd64-") && n.ends_with(".zip"),
        ];
        for pred in candidates {
            if let Some(a) = assets
                .iter()
                .find(|a| a["name"].as_str().is_some_and(pred))
            {
                return Some(a);
            }
        }
        return None;
    }

    let prefix = if cfg!(all(target_os = "windows", target_arch = "aarch64")) {
        "mihomo-windows-arm64-"
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        "mihomo-darwin-arm64-"
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        "mihomo-darwin-amd64-"
    } else if cfg!(all(target_os = "android", target_arch = "aarch64")) {
        "mihomo-android-arm64-"
    } else if cfg!(all(target_os = "android", target_arch = "arm")) {
        "mihomo-android-armv7-"
    } else if cfg!(all(target_os = "android", target_arch = "x86_64")) {
        "mihomo-android-amd64-"
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        "mihomo-linux-arm64-"
    } else {
        "mihomo-linux-amd64-"
    };

    assets
        .iter()
        .find(|a| {
            a["name"].as_str().is_some_and(|n| {
                n.starts_with(prefix)
                    && n.ends_with(ext)
                    && !n.contains("-v2-")
                    && !n.contains("-v3-")
                    && !is_go_legacy(n)
            })
        })
        .or_else(|| {
            assets.iter().find(|a| {
                a["name"]
                    .as_str()
                    .is_some_and(|n| n.starts_with(prefix) && n.ends_with(ext))
            })
        })
}

/// Check latest Mihomo core release for channel `"stable"` or `"alpha"`.
pub async fn check_core_release(
    installed_version: &str,
    channel: &str,
    mirror: &str,
) -> Result<CoreVersionInfo> {
    let client = shared_client()?;
    let api_url = if channel == "alpha" {
        format!(
            "https://api.github.com/repos/{}/releases/tags/Prerelease-Alpha",
            MIHOMO_REPO
        )
    } else {
        format!(
            "https://api.github.com/repos/{}/releases/latest",
            MIHOMO_REPO
        )
    };

    let resp: Value = github_json(client, api_url, Duration::from_secs(15)).await?;

    let mut latest = resp["tag_name"]
        .as_str()
        .or_else(|| resp["name"].as_str())
        .unwrap_or("unknown")
        .to_string();

    // For Alpha channel, read version.txt asset (contains actual alpha-<hash> build string)
    if channel == "alpha" {
        if let Some(assets) = resp["assets"].as_array() {
            if let Some(ver_url) = assets
                .iter()
                .find(|a| a["name"].as_str() == Some("version.txt"))
                .and_then(|a| a["browser_download_url"].as_str())
            {
                if let Ok(r) = client
                    .get(ver_url)
                    .timeout(Duration::from_secs(10))
                    .send()
                    .await
                {
                    if let Ok(txt) = r.text().await {
                        let t = txt.trim();
                        if !t.is_empty() && t.len() <= 64 {
                            latest = t.to_string();
                        }
                    }
                }
            }
        }
    }

    let download_url = resp["assets"]
        .as_array()
        .and_then(|assets| pick_mihomo_asset(assets))
        .and_then(|asset| asset["browser_download_url"].as_str())
        .map(|u| apply_mirror(u, mirror));

    let norm_latest = latest.trim_start_matches('v');
    let update_available = download_url.is_some()
        && !norm_latest.is_empty()
        && !installed_version.contains(norm_latest);

    Ok(CoreVersionInfo {
        installed_version: installed_version.to_string(),
        channel: channel.to_string(),
        latest_version: Some(latest),
        update_available,
        download_url,
        binary_path: None,
    })
}

async fn fetch_official_mihomo_sha256(client: &Client, asset_name: &str) -> Result<String> {
    let endpoints = [
        format!("https://api.github.com/repos/{}/releases/latest", MIHOMO_REPO),
        format!(
            "https://api.github.com/repos/{}/releases/tags/Prerelease-Alpha",
            MIHOMO_REPO
        ),
    ];
    for ep in endpoints {
        let Ok(json) = github_json::<Value>(client, ep, Duration::from_secs(15)).await else {
            continue;
        };
        let Some(assets) = json["assets"].as_array() else {
            continue;
        };
        // 1. Check GitHub native asset digest (`sha256:...`)
        if let Some(hash) = assets
            .iter()
            .find(|a| a["name"].as_str() == Some(asset_name))
            .and_then(extract_github_asset_sha256)
        {
            return Ok(hash);
        }
        // 2. Fallback: fetch checksums.txt directly from official github.com (never via mirror)
        if let Some(cs_url) = assets
            .iter()
            .find(|a| a["name"].as_str() == Some("checksums.txt"))
            .and_then(|a| a["browser_download_url"].as_str())
        {
            if cs_url.starts_with("https://github.com/MetaCubeX/mihomo/releases/download/") {
                if let Ok(r) = client
                    .get(cs_url)
                    .timeout(Duration::from_secs(15))
                    .send()
                    .await
                {
                    if let Ok(r) = r.error_for_status() {
                        if let Ok(text) = r.text().await {
                            if let Some(hash) = parse_sha256sums_entry(&text, asset_name) {
                                return Ok(hash);
                            }
                        }
                    }
                }
            }
        }
    }
    bail!(
        "Could not verify official SHA-256 checksum for Mihomo asset '{}'",
        asset_name
    )
}

/// Download a Mihomo release archive, verify its official SHA-256 digest from GitHub,
/// and extract the binary atomically to `dest_binary`.
pub async fn download_and_install_core(download_url: &str, dest_binary: &Path) -> Result<()> {
    let parsed = reqwest::Url::parse(download_url).context("Invalid core download URL")?;
    if parsed.scheme() != "https" {
        bail!("Core download URL must use HTTPS");
    }
    let asset_name = parsed
        .path_segments()
        .and_then(|mut s| s.next_back())
        .filter(|s| s.starts_with("mihomo-") && (s.ends_with(".zip") || s.ends_with(".gz")))
        .context("Core download URL does not point to a recognized Mihomo archive")?
        .to_string();

    let client = shared_client()?;
    let expected_sha256 = fetch_official_mihomo_sha256(client, &asset_name).await?;

    let resp = client
        .get(download_url)
        .timeout(Duration::from_secs(120))
        .send()
        .await?
        .error_for_status()?;
    let bytes = read_response_capped(resp, MAX_CORE_ARCHIVE_BYTES).await?;

    verify_sha256(&bytes, &expected_sha256, "Mihomo archive")?;

    let dest = dest_binary.to_path_buf();
    let is_zip = asset_name.ends_with(".zip");
    tokio::task::spawn_blocking(move || -> Result<()> {
        if is_zip {
            let cursor = std::io::Cursor::new(bytes);
            let mut archive =
                zip::ZipArchive::new(cursor).context("Invalid Mihomo zip archive")?;
            for i in 0..archive.len() {
                let entry = archive.by_index(i)?;
                let name = entry.name().to_ascii_lowercase();
                if name.ends_with(".exe") || (!cfg!(windows) && !name.ends_with('/')) {
                    if entry.size() as usize > MAX_CORE_BINARY_BYTES {
                        bail!("Mihomo binary inside archive exceeds size limit");
                    }
                    let mut bin_bytes =
                        Vec::with_capacity((entry.size() as usize).min(32 * 1024 * 1024));
                    entry
                        .take((MAX_CORE_BINARY_BYTES + 1) as u64)
                        .read_to_end(&mut bin_bytes)?;
                    if bin_bytes.len() > MAX_CORE_BINARY_BYTES {
                        bail!("Mihomo binary inside archive exceeds size limit");
                    }
                    write_atomic_executable(&dest, &bin_bytes, true)?;
                    return Ok(());
                }
            }
            bail!("No executable found inside Mihomo zip archive")
        } else {
            let cursor = std::io::Cursor::new(bytes);
            let mut decoder = flate2::read::GzDecoder::new(cursor);
            let mut bin_bytes = Vec::with_capacity(32 * 1024 * 1024);
            decoder
                .by_ref()
                .take((MAX_CORE_BINARY_BYTES + 1) as u64)
                .read_to_end(&mut bin_bytes)
                .context("Failed to decompress Mihomo .gz archive")?;
            if bin_bytes.is_empty() {
                bail!("Decompressed Mihomo .gz archive is empty");
            }
            if bin_bytes.len() > MAX_CORE_BINARY_BYTES {
                bail!("Decompressed Mihomo binary exceeds size limit");
            }
            write_atomic_executable(&dest, &bin_bytes, true)
        }
    })
    .await
    .context("Core unpack task panicked")?
}
