use super::http::{apply_mirror, github_json};
use super::types::{extract_github_asset_sha256, parse_sha256sums_entry};
use crate::atomic::{verify_sha256, write_atomic_executable};
use crate::models::CoreVersionInfo;
use crate::net::{read_response_capped, shared_client};
use anyhow::{bail, Context, Result};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::Read;
use std::path::Path;
use std::time::Duration;

pub const DEFAULT_MIHOMO_REPO: &str = "MetaCubeX/mihomo";
pub const PRIZRAK_CORE_REPO: &str = "legiz-ru/Prizrak-Core";
const MAX_CORE_ARCHIVE_BYTES: usize = 100 * 1024 * 1024;
const MAX_CORE_BINARY_BYTES: usize = 200 * 1024 * 1024;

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

pub fn is_valid_github_repo(repo: &str) -> bool {
    let trimmed = repo.trim();
    let Some((owner, name)) = trimmed.split_once('/') else {
        return false;
    };
    if name.contains('/') {
        return false;
    }
    let valid_part = |s: &str| {
        !s.is_empty()
            && s.len() <= 100
            && !s.contains("..")
            && !s.starts_with('.')
            && !s.ends_with('.')
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    };
    valid_part(owner) && valid_part(name)
}

pub fn is_valid_asset_prefix(prefix: &str) -> bool {
    let trimmed = prefix.trim();
    !trimmed.is_empty()
        && trimmed.len() <= 64
        && !trimmed.contains("..")
        && trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

pub fn is_valid_release_tag(tag: &str) -> bool {
    let trimmed = tag.trim();
    !trimmed.is_empty()
        && trimmed.len() <= 96
        && !trimmed.contains("..")
        && trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'+'))
}

/// Resolve a channel identifier (`stable`, `alpha`, `prizrak`, `custom`) + optional custom GitHub
/// overrides into a validated [`CoreSourceSpec`].
pub fn resolve_core_source(
    channel: &str,
    custom_repo: Option<&str>,
    custom_prefix: Option<&str>,
    custom_tag: Option<&str>,
) -> Result<CoreSourceSpec> {
    match channel.trim().to_ascii_lowercase().as_str() {
        "stable" | "release" | "" => Ok(CoreSourceSpec::mihomo_stable()),
        "alpha" => Ok(CoreSourceSpec::mihomo_alpha()),
        "prizrak" => Ok(CoreSourceSpec::prizrak_core()),
        "custom" => {
            let repo = custom_repo.unwrap_or("").trim();
            if !is_valid_github_repo(repo) {
                bail!(
                    "Invalid custom core GitHub repository '{}' (expected 'owner/repo')",
                    repo
                );
            }
            let default_prefix = repo
                .split_once('/')
                .map(|(_, name)| name.to_ascii_lowercase())
                .unwrap_or_else(|| "mihomo".to_string());
            let prefix_raw = custom_prefix.unwrap_or("").trim();
            let asset_prefix = if prefix_raw.is_empty() {
                default_prefix
            } else {
                prefix_raw.to_ascii_lowercase()
            };
            if !is_valid_asset_prefix(&asset_prefix) {
                bail!("Invalid custom core asset prefix '{}'", asset_prefix);
            }
            let tag_raw = custom_tag.unwrap_or("").trim();
            let tag = if tag_raw.is_empty() || tag_raw.eq_ignore_ascii_case("latest") {
                None
            } else {
                if !is_valid_release_tag(tag_raw) {
                    bail!("Invalid custom core release tag '{}'", tag_raw);
                }
                Some(tag_raw.to_string())
            };
            Ok(CoreSourceSpec {
                id: "custom".to_string(),
                repo: repo.to_string(),
                tag,
                asset_prefix,
            })
        }
        "local" => bail!("Local core channel uses a user-imported binary, not GitHub releases"),
        other => bail!("Unsupported core channel '{}'", other),
    }
}

/// Resolve a [`CoreSourceSpec`] directly from the `settings.json` `kernel` object.
pub fn resolve_core_source_from_settings(
    settings: &Value,
    channel_override: Option<&str>,
) -> Result<CoreSourceSpec> {
    let kernel = &settings["kernel"];
    let channel = channel_override
        .or_else(|| kernel["channel"].as_str())
        .unwrap_or("stable");
    let custom_repo = kernel["coreCustomRepo"].as_str();
    let custom_prefix = kernel["coreCustomAssetPrefix"].as_str();
    let custom_tag = kernel["coreCustomTag"].as_str();
    resolve_core_source(channel, custom_repo, custom_prefix, custom_tag)
}

fn pick_core_asset_for_target<'a>(
    assets: &'a [Value],
    asset_prefix: &str,
    target_os: &str,
    target_arch: &str,
) -> Option<&'a Value> {
    let is_go_legacy = |name: &str| {
        name.contains("-go1")
            && name
                .split("-go1")
                .nth(1)
                .and_then(|s| s.chars().next())
                .is_some_and(|c| c.is_ascii_digit())
    };
    let pref = asset_prefix.to_ascii_lowercase();
    let ext = if target_os == "windows" {
        ".zip"
    } else {
        ".gz"
    };

    if target_os == "windows" && target_arch == "x86_64" {
        let p_v1 = format!("{pref}-windows-amd64-v1-");
        let p_compat = format!("{pref}-windows-amd64-compatible-");
        let p_generic = format!("{pref}-windows-amd64-");
        // Prefer v1 (universal x86-64) -> compatible -> generic, avoiding AVX2 v3 SIGILL & go1xx
        let find_win = |pred: &dyn Fn(&str) -> bool| {
            assets
                .iter()
                .find(|a| a["name"].as_str().is_some_and(|n| pred(&n.to_ascii_lowercase())))
        };
        return find_win(&|n| n.starts_with(&p_v1) && n.ends_with(".zip") && !is_go_legacy(n))
            .or_else(|| {
                find_win(&|n| n.starts_with(&p_compat) && n.ends_with(".zip") && !is_go_legacy(n))
            })
            .or_else(|| {
                find_win(&|n| {
                    n.starts_with(&p_generic)
                        && !n.contains("-v2-")
                        && !n.contains("-v3-")
                        && n.ends_with(".zip")
                        && !is_go_legacy(n)
                })
            })
            .or_else(|| find_win(&|n| n.starts_with(&p_generic) && n.ends_with(".zip")));
    }

    let arch_prefix = match (target_os, target_arch) {
        ("windows", "aarch64") => format!("{pref}-windows-arm64-"),
        ("macos", "aarch64") => format!("{pref}-darwin-arm64-"),
        ("macos", "x86_64") => format!("{pref}-darwin-amd64-"),
        ("android", "aarch64") => format!("{pref}-android-arm64-"),
        ("android", "arm") => format!("{pref}-android-armv7-"),
        ("android", "x86_64") => format!("{pref}-android-amd64-"),
        ("linux", "aarch64") => format!("{pref}-linux-arm64-"),
        _ => format!("{pref}-linux-amd64-"),
    };

    // For x86_64 Unix builds, prefer universal `-v1-` -> `-compatible-` -> generic non-v2/v3
    if target_arch == "x86_64" && matches!(target_os, "linux" | "macos") {
        let p_v1 = format!("{arch_prefix}v1-");
        let p_compat = format!("{arch_prefix}compatible-");
        for needle in [&p_v1, &p_compat] {
            if let Some(a) = assets.iter().find(|a| {
                a["name"].as_str().is_some_and(|n| {
                    let nl = n.to_ascii_lowercase();
                    nl.starts_with(needle) && nl.ends_with(ext) && !is_go_legacy(&nl)
                })
            }) {
                return Some(a);
            }
        }
    }

    assets
        .iter()
        .find(|a| {
            a["name"].as_str().is_some_and(|n| {
                let nl = n.to_ascii_lowercase();
                nl.starts_with(&arch_prefix)
                    && nl.ends_with(ext)
                    && !nl.contains("-v2-")
                    && !nl.contains("-v3-")
                    && !is_go_legacy(&nl)
            })
        })
        .or_else(|| {
            assets.iter().find(|a| {
                a["name"].as_str().is_some_and(|n| {
                    let nl = n.to_ascii_lowercase();
                    nl.starts_with(&arch_prefix) && nl.ends_with(ext)
                })
            })
        })
}

fn pick_core_asset<'a>(assets: &'a [Value], asset_prefix: &str) -> Option<&'a Value> {
    pick_core_asset_for_target(
        assets,
        asset_prefix,
        std::env::consts::OS,
        std::env::consts::ARCH,
    )
}

fn release_api_endpoint(source: &CoreSourceSpec) -> String {
    match source.tag.as_deref() {
        Some(tag) if !tag.is_empty() => format!(
            "https://api.github.com/repos/{}/releases/tags/{}",
            source.repo,
            urlencoding::encode(tag)
        ),
        _ => format!("https://api.github.com/repos/{}/releases/latest", source.repo),
    }
}

/// Check latest release for an explicit [`CoreSourceSpec`] (`MetaCubeX/mihomo`, `legiz-ru/Prizrak-Core`,
/// or a user-configured Mihomo-compatible GitHub repository).
pub async fn check_core_release_for_source(
    installed_version: &str,
    source: &CoreSourceSpec,
    mirror: &str,
) -> Result<CoreVersionInfo> {
    let client = shared_client()?;
    let api_url = release_api_endpoint(source);

    let resp: Value = github_json(client, api_url, Duration::from_secs(15)).await?;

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
        .and_then(|assets| pick_core_asset(assets, &source.asset_prefix))
        .and_then(|asset| asset["browser_download_url"].as_str())
        .map(|u| apply_mirror(u, mirror));

    let norm_latest = latest.trim_start_matches('v');
    let installed_missing = matches!(
        installed_version.trim(),
        "" | "unknown" | "not installed"
    );
    let update_available = download_url.is_some()
        && !norm_latest.is_empty()
        && (installed_missing || !installed_version.contains(norm_latest));

    Ok(CoreVersionInfo {
        installed_version: installed_version.to_string(),
        channel: source.id.clone(),
        latest_version: Some(latest),
        update_available,
        download_url,
        binary_path: None,
    })
}

/// Check latest core release for a channel (`stable`, `alpha`, `prizrak`) with default settings.
pub async fn check_core_release(
    installed_version: &str,
    channel: &str,
    mirror: &str,
) -> Result<CoreVersionInfo> {
    let source = resolve_core_source(channel, None, None, None)?;
    check_core_release_for_source(installed_version, &source, mirror).await
}

async fn fetch_official_core_sha256(
    client: &Client,
    source: &CoreSourceSpec,
    asset_name: &str,
) -> Result<String> {
    let mut endpoints = vec![release_api_endpoint(source)];
    let latest_ep = format!("https://api.github.com/repos/{}/releases/latest", source.repo);
    if !endpoints.contains(&latest_ep) {
        endpoints.push(latest_ep);
    }
    let official_dl_prefix = format!("https://github.com/{}/releases/download/", source.repo);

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
            .find(|a| {
                a["name"]
                    .as_str()
                    .is_some_and(|n| n.eq_ignore_ascii_case("checksums.txt") || n.starts_with("SHA256SUMS"))
            })
            .and_then(|a| a["browser_download_url"].as_str())
        {
            if cs_url.starts_with(&official_dl_prefix) {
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
        "Could not verify official SHA-256 checksum for {} asset '{}'",
        source.repo,
        asset_name
    )
}

/// Download a core release archive for `source`, verify its official SHA-256 digest from GitHub,
/// and extract the executable atomically to `dest_binary`.
pub async fn download_and_install_core_for_source(
    download_url: &str,
    source: &CoreSourceSpec,
    dest_binary: &Path,
) -> Result<()> {
    let parsed = reqwest::Url::parse(download_url).context("Invalid core download URL")?;
    if parsed.scheme() != "https" {
        bail!("Core download URL must use HTTPS");
    }
    let expected_prefix = format!("{}-", source.asset_prefix.to_ascii_lowercase());
    let asset_name = parsed
        .path_segments()
        .and_then(|mut s| s.next_back())
        .filter(|s| {
            let sl = s.to_ascii_lowercase();
            sl.starts_with(&expected_prefix) && (sl.ends_with(".zip") || sl.ends_with(".gz"))
        })
        .with_context(|| {
            format!(
                "Core download URL does not point to a recognized '{}' archive",
                source.asset_prefix
            )
        })?
        .to_string();

    let client = shared_client()?;
    let expected_sha256 = fetch_official_core_sha256(client, source, &asset_name).await?;

    let resp = client
        .get(download_url)
        .timeout(Duration::from_secs(120))
        .send()
        .await?
        .error_for_status()?;
    let bytes = read_response_capped(resp, MAX_CORE_ARCHIVE_BYTES).await?;

    verify_sha256(&bytes, &expected_sha256, "Core archive")?;

    let dest = dest_binary.to_path_buf();
    let is_zip = asset_name.to_ascii_lowercase().ends_with(".zip");
    tokio::task::spawn_blocking(move || -> Result<()> {
        if is_zip {
            let cursor = std::io::Cursor::new(bytes);
            let mut archive =
                zip::ZipArchive::new(cursor).context("Invalid core zip archive")?;
            for i in 0..archive.len() {
                let entry = archive.by_index(i)?;
                let name = entry.name().to_ascii_lowercase();
                if name.ends_with(".exe") || (!cfg!(windows) && !name.ends_with('/')) {
                    if entry.size() as usize > MAX_CORE_BINARY_BYTES {
                        bail!("Core binary inside archive exceeds size limit");
                    }
                    let mut bin_bytes =
                        Vec::with_capacity((entry.size() as usize).min(32 * 1024 * 1024));
                    entry
                        .take((MAX_CORE_BINARY_BYTES + 1) as u64)
                        .read_to_end(&mut bin_bytes)?;
                    if bin_bytes.len() > MAX_CORE_BINARY_BYTES {
                        bail!("Core binary inside archive exceeds size limit");
                    }
                    write_atomic_executable(&dest, &bin_bytes, true)?;
                    return Ok(());
                }
            }
            bail!("No executable found inside core zip archive")
        } else {
            let cursor = std::io::Cursor::new(bytes);
            let mut decoder = flate2::read::GzDecoder::new(cursor);
            let mut bin_bytes = Vec::with_capacity(32 * 1024 * 1024);
            decoder
                .by_ref()
                .take((MAX_CORE_BINARY_BYTES + 1) as u64)
                .read_to_end(&mut bin_bytes)
                .context("Failed to decompress core .gz archive")?;
            if bin_bytes.is_empty() {
                bail!("Decompressed core .gz archive is empty");
            }
            if bin_bytes.len() > MAX_CORE_BINARY_BYTES {
                bail!("Decompressed core binary exceeds size limit");
            }
            write_atomic_executable(&dest, &bin_bytes, true)
        }
    })
    .await
    .context("Core unpack task panicked")?
}

/// Download a default Mihomo release archive, verify its official SHA-256 digest from GitHub,
/// and extract the binary atomically to `dest_binary`.
pub async fn download_and_install_core(download_url: &str, dest_binary: &Path) -> Result<()> {
    download_and_install_core_for_source(download_url, &CoreSourceSpec::mihomo_stable(), dest_binary)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn resolves_builtin_and_custom_core_sources() {
        let stable = resolve_core_source("stable", None, None, None).unwrap();
        assert_eq!(stable.repo, "MetaCubeX/mihomo");
        assert_eq!(stable.asset_prefix, "mihomo");
        assert_eq!(stable.tag, None);

        let prizrak = resolve_core_source("prizrak", None, None, None).unwrap();
        assert_eq!(prizrak.repo, "legiz-ru/Prizrak-Core");
        assert_eq!(prizrak.asset_prefix, "prizrak-core");
        assert_eq!(prizrak.tag, None);

        let custom = resolve_core_source("custom", Some("legiz-ru/Prizrak-Core"), None, Some("v1.19.35-r1")).unwrap();
        assert_eq!(custom.repo, "legiz-ru/Prizrak-Core");
        assert_eq!(custom.asset_prefix, "prizrak-core");
        assert_eq!(custom.tag.as_deref(), Some("v1.19.35-r1"));

        assert!(resolve_core_source("custom", Some("not-a-repo"), None, None).is_err());
        assert!(resolve_core_source("custom", Some("a/b/c"), None, None).is_err());
        assert!(resolve_core_source("custom", Some("../evil/repo"), None, None).is_err());
        assert!(resolve_core_source("local", None, None, None).is_err());
    }

    #[test]
    fn picks_prizrak_and_mihomo_assets_preferring_universal_v1() {
        let prizrak_assets = vec![
            json!({"name": "prizrak-core-windows-amd64-v3-v1.19.35-r1.zip"}),
            json!({"name": "prizrak-core-windows-amd64-v1-go124-v1.19.35-r1.zip"}),
            json!({"name": "prizrak-core-windows-amd64-v1-v1.19.35-r1.zip"}),
            json!({"name": "prizrak-core-windows-amd64-compatible-v1.19.35-r1.zip"}),
            json!({"name": "prizrak-core-linux-amd64-v3-v1.19.35-r1.gz"}),
            json!({"name": "prizrak-core-linux-amd64-v1-go123-v1.19.35-r1.gz"}),
            json!({"name": "prizrak-core-linux-amd64-v1-v1.19.35-r1.gz"}),
        ];
        let win = pick_core_asset_for_target(&prizrak_assets, "prizrak-core", "windows", "x86_64")
            .unwrap();
        assert_eq!(
            win["name"].as_str(),
            Some("prizrak-core-windows-amd64-v1-v1.19.35-r1.zip")
        );
        let linux = pick_core_asset_for_target(&prizrak_assets, "prizrak-core", "linux", "x86_64")
            .unwrap();
        assert_eq!(
            linux["name"].as_str(),
            Some("prizrak-core-linux-amd64-v1-v1.19.35-r1.gz")
        );
    }
}
