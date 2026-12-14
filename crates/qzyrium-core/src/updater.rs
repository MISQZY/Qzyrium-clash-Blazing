use crate::atomic::write_atomic;
use crate::models::{CoreVersionInfo, WhatsNewRelease};
use anyhow::{bail, Context, Result};
use reqwest::Client;
use serde_json::Value;
use std::io::Read;
use std::path::Path;
use std::time::Duration;

/// Remote GitHub repository for application updates.
const APP_REPO: Option<&str> = Some("MISQZY/Qzyrium-clash-Blazing");
const MIHOMO_REPO: &str = "MetaCubeX/mihomo";

fn build_http_client(timeout_secs: u64) -> Client {
    Client::builder()
        .timeout(Duration::from_secs(timeout_secs))
        .user_agent(format!("Qzyrium-clash/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .unwrap_or_default()
}

pub fn apply_mirror(url: &str, mirror: &str) -> String {
    let m = mirror.trim().trim_end_matches('/');
    if m.is_empty() {
        url.to_string()
    } else {
        format!("{}/{}", m, url)
    }
}

/// Fetch release notes ("What's New") from GitHub Releases when a remote app repository is configured.
pub async fn fetch_whats_new_releases(limit: usize) -> Result<Vec<WhatsNewRelease>> {
    let Some(repo) = APP_REPO else {
        return Ok(Vec::new());
    };
    let client = build_http_client(12);
    let url = format!(
        "https://api.github.com/repos/{}/releases?per_page={}",
        repo,
        limit.clamp(1, 10)
    );
    let resp = client
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await?
        .error_for_status()?
        .json::<Value>()
        .await?;

    let mut releases = Vec::new();
    if let Some(arr) = resp.as_array() {
        for item in arr {
            let tag = item["tag_name"].as_str().unwrap_or("").trim_start_matches('v').to_string();
            let title = item["name"].as_str().unwrap_or(&tag).to_string();
            let date = item["published_at"]
                .as_str()
                .unwrap_or("")
                .split('T')
                .next()
                .unwrap_or("")
                .to_string();
            let body = item["body"].as_str().unwrap_or("").trim().to_string();
            let html_url = item["html_url"].as_str().map(String::from);
            if !tag.is_empty() {
                releases.push(WhatsNewRelease {
                    version: tag,
                    title,
                    date,
                    body,
                    url: html_url,
                });
            }
        }
    }
    Ok(releases)
}

#[derive(Debug, Clone)]
pub struct AppUpdateStatus {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub release_url: Option<String>,
    pub notes: String,
}

/// Check latest GitHub release against `CARGO_PKG_VERSION` when a remote app repository is configured.
pub async fn check_app_update() -> Result<AppUpdateStatus> {
    let current = env!("CARGO_PKG_VERSION").to_string();
    let Some(repo) = APP_REPO else {
        return Ok(AppUpdateStatus {
            current_version: current.clone(),
            latest_version: current,
            update_available: false,
            release_url: None,
            notes: String::new(),
        });
    };
    let client = build_http_client(12);
    let url = format!("https://api.github.com/repos/{}/releases/latest", repo);
    let resp = client
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await?
        .error_for_status()?
        .json::<Value>()
        .await?;

    let latest = resp["tag_name"]
        .as_str()
        .unwrap_or(&current)
        .trim_start_matches('v')
        .to_string();
    let update_available = compare_semver(&latest, &current) == std::cmp::Ordering::Greater;
    Ok(AppUpdateStatus {
        current_version: current,
        latest_version: latest,
        update_available,
        release_url: resp["html_url"].as_str().map(String::from),
        notes: resp["body"].as_str().unwrap_or("").to_string(),
    })
}

fn compare_semver(a: &str, b: &str) -> std::cmp::Ordering {
    let parse = |s: &str| -> (u32, u32, u32) {
        let core = s.split('-').next().unwrap_or(s);
        let mut parts = core.split('.');
        let maj = parts.next().and_then(|x| x.parse().ok()).unwrap_or(0);
        let min = parts.next().and_then(|x| x.parse().ok()).unwrap_or(0);
        let pat = parts.next().and_then(|x| x.parse().ok()).unwrap_or(0);
        (maj, min, pat)
    };
    parse(a).cmp(&parse(b))
}

/// Check latest Mihomo core release for channel `"stable"` or `"alpha"`.
pub async fn check_core_release(
    installed_version: &str,
    channel: &str,
    mirror: &str,
) -> Result<CoreVersionInfo> {
    let client = build_http_client(15);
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

    let resp = client
        .get(&api_url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await?
        .error_for_status()?
        .json::<Value>()
        .await?;

    let latest = resp["tag_name"]
        .as_str()
        .or_else(|| resp["name"].as_str())
        .unwrap_or("unknown")
        .to_string();

    // Pick Windows amd64 zip asset
    let target_needle = if cfg!(target_os = "windows") && cfg!(target_arch = "x86_64") {
        "mihomo-windows-amd64-v"
    } else if cfg!(target_os = "windows") && cfg!(target_arch = "aarch64") {
        "mihomo-windows-arm64"
    } else {
        "mihomo-linux-amd64"
    };

    let mut download_url = None;
    if let Some(assets) = resp["assets"].as_array() {
        for asset in assets {
            let name = asset["name"].as_str().unwrap_or("");
            if name.contains(target_needle) && name.ends_with(".zip") && !name.contains("compatible") {
                if let Some(u) = asset["browser_download_url"].as_str() {
                    download_url = Some(apply_mirror(u, mirror));
                    break;
                }
            }
        }
        // Fallback: any windows-amd64 .zip
        if cfg!(all(windows, target_arch = "x86_64")) && download_url.is_none() {
            for asset in assets {
                let name = asset["name"].as_str().unwrap_or("");
                if name.contains("mihomo-windows-amd64") && name.ends_with(".zip") {
                    if let Some(u) = asset["browser_download_url"].as_str() {
                        download_url = Some(apply_mirror(u, mirror));
                        break;
                    }
                }
            }
        }
    }

    let update_available = download_url.is_some() && !latest.is_empty()
        && !installed_version.contains(latest.trim_start_matches('v'));

    Ok(CoreVersionInfo {
        installed_version: installed_version.to_string(),
        channel: channel.to_string(),
        latest_version: Some(latest),
        update_available,
        download_url,
        binary_path: None,
    })
}

/// Download a Mihomo `.zip` release and extract the `.exe` binary atomically to `dest_binary`.
pub async fn download_and_install_core(download_url: &str, dest_binary: &Path) -> Result<()> {
    let client = build_http_client(120);
    let bytes = client
        .get(download_url)
        .send()
        .await?
        .error_for_status()?
        .bytes()
        .await?;

    let cursor = std::io::Cursor::new(bytes);
    let mut archive = zip::ZipArchive::new(cursor).context("Invalid Mihomo zip archive")?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let name = entry.name().to_ascii_lowercase();
        if name.ends_with(".exe") || (!cfg!(windows) && !name.ends_with('/')) {
            let mut bin_bytes = Vec::new();
            entry.read_to_end(&mut bin_bytes)?;
            write_atomic(dest_binary, &bin_bytes, true)?;
            return Ok(());
        }
    }
    bail!("No executable found inside Mihomo zip archive")
}

/// Download a GeoIP/GeoSite resource file atomically.
pub async fn download_geo_file(url: &str, mirror: &str, dest_path: &Path) -> Result<usize> {
    let final_url = apply_mirror(url, mirror);
    let client = build_http_client(90);
    let bytes = client
        .get(&final_url)
        .send()
        .await?
        .error_for_status()?
        .bytes()
        .await?;
    write_atomic(dest_path, &bytes, false)?;
    Ok(bytes.len())
}
