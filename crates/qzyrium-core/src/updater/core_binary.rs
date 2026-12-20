use super::http::{apply_mirror, github_json, lookup_sha256_in_sums_bytes};
use super::types::extract_github_asset_sha256;
use crate::atomic::{verify_sha256, write_atomic_executable};
use crate::models::CoreVersionInfo;
use crate::net::{
    build_client, fetch_external_safe, is_security_policy_error, read_response_capped,
    shared_client, validate_external_url, with_proxy_fallback, HttpClientOpts, SafeFetchOpts,
};
use anyhow::{bail, Context, Result};
use reqwest::header::HeaderMap;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::Read;
use std::path::Path;
use std::time::Duration;

pub const DEFAULT_MIHOMO_REPO: &str = "MetaCubeX/mihomo";
pub const PRIZRAK_CORE_REPO: &str = "legiz-ru/Prizrak-Core";
const MAX_CORE_ARCHIVE_BYTES: usize = 100 * 1024 * 1024;
const MAX_CORE_BINARY_BYTES: usize = 200 * 1024 * 1024;
const MAX_CORE_ZIP_ENTRIES: usize = 256;
const MAX_VERSION_TXT_BYTES: usize = 4 * 1024;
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

fn is_valid_slug(raw: &str, max_len: usize, allow_plus: bool) -> bool {
    !raw.is_empty()
        && raw.len() <= max_len
        && !raw.contains("..")
        && !raw.starts_with('.')
        && !raw.ends_with('.')
        && raw.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(b, b'-' | b'_' | b'.')
                || (allow_plus && b == b'+')
        })
}

pub fn is_valid_github_repo(repo: &str) -> bool {
    let trimmed = repo.trim();
    let Some((owner, name)) = trimmed.split_once('/') else {
        return false;
    };
    !name.contains('/') && is_valid_slug(owner, 100, false) && is_valid_slug(name, 100, false)
}

pub fn is_valid_asset_prefix(prefix: &str) -> bool {
    is_valid_slug(prefix.trim(), 64, false)
}

pub fn is_valid_release_tag(tag: &str) -> bool {
    is_valid_slug(tag.trim(), 96, true)
}

/// Normalize a raw core channel string into one of the canonical channel IDs
/// (`"stable"`, `"alpha"`, `"prizrak"`, `"custom"`, or `"local"`).
pub fn normalize_core_channel(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "alpha" => "alpha",
        "prizrak" => "prizrak",
        "custom" => "custom",
        "local" => "local",
        _ => "stable",
    }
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
    let is_compressed = |name: &str| name.contains("-compressed-");
    let pref = asset_prefix.to_ascii_lowercase();
    let ext = if target_os == "windows" {
        ".zip"
    } else {
        ".gz"
    };

    let arch_prefix = match (target_os, target_arch) {
        ("windows", "x86_64") => format!("{pref}-windows-amd64-"),
        ("windows", "aarch64") => format!("{pref}-windows-arm64-"),
        ("macos", "aarch64") => format!("{pref}-darwin-arm64-"),
        ("macos", "x86_64") => format!("{pref}-darwin-amd64-"),
        ("android", "aarch64") => format!("{pref}-android-arm64-"),
        ("android", "arm") => format!("{pref}-android-armv7-"),
        ("android", "x86_64") => format!("{pref}-android-amd64-"),
        ("linux", "aarch64") => format!("{pref}-linux-arm64-"),
        ("linux", "x86_64") => format!("{pref}-linux-amd64-"),
        _ => return None,
    };

    let find_asset = |pred: &dyn Fn(&str) -> bool| {
        assets.iter().find(|a| {
            a["name"]
                .as_str()
                .is_some_and(|n| pred(&n.to_ascii_lowercase()))
        })
    };

    // For x86_64 desktop builds, prefer universal `-v1-` -> `-compatible-` -> generic non-v2/v3/compressed
    // (avoiding AVX2 v3 SIGILL, UPX `-compressed-`, and legacy `-go1xx` builds).
    if target_arch == "x86_64" && matches!(target_os, "windows" | "linux" | "macos") {
        let p_v1 = format!("{arch_prefix}v1-");
        let p_compat = format!("{arch_prefix}compatible-");
        for needle in [&p_v1, &p_compat] {
            if let Some(a) = find_asset(&|nl| {
                nl.starts_with(needle)
                    && nl.ends_with(ext)
                    && !is_go_legacy(nl)
                    && !is_compressed(nl)
            }) {
                return Some(a);
            }
        }
    }

    find_asset(&|nl| {
        nl.starts_with(&arch_prefix)
            && nl.ends_with(ext)
            && !nl.contains("-v2-")
            && !nl.contains("-v3-")
            && !is_go_legacy(nl)
            && !is_compressed(nl)
    })
    .or_else(|| {
        find_asset(&|nl| {
            nl.starts_with(&arch_prefix)
                && nl.ends_with(ext)
                && !nl.contains("-v2-")
                && !nl.contains("-v3-")
                && !is_go_legacy(nl)
        })
    })
    .or_else(|| find_asset(&|nl| nl.starts_with(&arch_prefix) && nl.ends_with(ext)))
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

fn is_official_repo_download_url(raw: &str, repo: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(raw) else {
        return false;
    };
    if url.scheme() != "https" {
        return false;
    }
    if !url
        .host_str()
        .is_some_and(|h| h.eq_ignore_ascii_case("github.com"))
    {
        return false;
    }
    let expected_prefix = format!("/{}/releases/download/", repo.to_ascii_lowercase());
    url.path()
        .to_ascii_lowercase()
        .starts_with(&expected_prefix)
}

fn extract_installed_version_token(installed: &str) -> Option<String> {
    let trimmed = installed.trim();
    if matches!(trimmed, "" | "unknown" | "not installed") {
        return None;
    }
    for tok in trimmed.split_whitespace() {
        let lower = tok.to_ascii_lowercase();
        let looks_like_ver = (lower.starts_with('v')
            && lower.as_bytes().get(1).is_some_and(|b| b.is_ascii_digit()))
            || lower.starts_with("alpha-")
            || lower.starts_with("beta-")
            || (lower.as_bytes().first().is_some_and(|b| b.is_ascii_digit()) && lower.contains('.'));
        if looks_like_ver {
            let norm = tok.trim_start_matches(['v', 'V']);
            if !norm.is_empty() {
                return Some(norm.to_string());
            }
        }
    }
    None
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

fn is_non_binary_zip_entry(name_lower: &str) -> bool {
    if name_lower.ends_with('/') {
        return true;
    }
    let base = name_lower.rsplit('/').next().unwrap_or(name_lower);
    base.ends_with(".txt")
        || base.ends_with(".md")
        || base.ends_with(".json")
        || base.ends_with(".yaml")
        || base.ends_with(".yml")
        || base.ends_with(".sha256")
        || base.ends_with(".sig")
        || base.ends_with(".asc")
        || base.starts_with("readme")
        || base.starts_with("license")
        || base.starts_with("notice")
}

fn unpack_core_archive(
    bytes: Vec<u8>,
    is_zip: bool,
    pref_lower: &str,
    dest: &Path,
) -> Result<()> {
    if is_zip {
        let cursor = std::io::Cursor::new(bytes);
        let mut archive = zip::ZipArchive::new(cursor).context("Invalid core zip archive")?;
        if archive.len() > MAX_CORE_ZIP_ENTRIES {
            bail!(
                "Core zip archive contains too many entries (max {})",
                MAX_CORE_ZIP_ENTRIES
            );
        }
        // Pick best candidate index (Windows: first non-dir .exe; Unix: binary matching prefix or largest non-doc file)
        let mut chosen_idx: Option<usize> = None;
        let mut best_score: (u8, u64) = (0, 0);
        for i in 0..archive.len() {
            let entry = archive.by_index(i)?;
            if entry.is_dir() {
                continue;
            }
            let name_lower = entry.name().to_ascii_lowercase();
            if cfg!(windows) {
                if name_lower.ends_with(".exe") {
                    chosen_idx = Some(i);
                    break;
                }
            } else if !is_non_binary_zip_entry(&name_lower) {
                let base = name_lower.rsplit('/').next().unwrap_or(&name_lower);
                let rank = if base.starts_with(pref_lower)
                    || base.contains("mihomo")
                    || base.contains("prizrak")
                {
                    2u8
                } else {
                    1u8
                };
                let score = (rank, entry.size());
                if score > best_score {
                    best_score = score;
                    chosen_idx = Some(i);
                }
            }
        }
        let idx = chosen_idx.context("No executable found inside core zip archive")?;
        let entry = archive.by_index(idx)?;
        if entry.size() > MAX_CORE_BINARY_BYTES as u64 {
            bail!("Core binary inside archive exceeds size limit");
        }
        let cap = usize::try_from(entry.size())
            .unwrap_or(32 * 1024 * 1024)
            .min(32 * 1024 * 1024);
        let mut bin_bytes = Vec::with_capacity(cap);
        entry
            .take((MAX_CORE_BINARY_BYTES + 1) as u64)
            .read_to_end(&mut bin_bytes)?;
        if bin_bytes.len() > MAX_CORE_BINARY_BYTES {
            bail!("Core binary inside archive exceeds size limit");
        }
        write_atomic_executable(dest, &bin_bytes, true)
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
        write_atomic_executable(dest, &bin_bytes, true)
    }
}

/// Download a core release archive for `source`, verify its official SHA-256 digest from GitHub,
/// and extract the executable atomically to `dest_binary`, with optional fallback local proxy.
pub async fn download_and_install_core_for_source_with_proxy(
    download_url: &str,
    source: &CoreSourceSpec,
    dest_binary: &Path,
    fallback_proxy: Option<&str>,
) -> Result<()> {
    let parsed = reqwest::Url::parse(download_url).context("Invalid core download URL")?;
    validate_external_url(&parsed, false).context("Core download URL failed security validation")?;

    let expected_prefix = format!("{}-", source.asset_prefix.to_ascii_lowercase());
    let raw_seg = parsed
        .path_segments()
        .and_then(|mut s| s.next_back())
        .context("Core download URL is missing filename segment")?;
    let decoded_seg = urlencoding::decode(raw_seg)
        .map(|s| s.into_owned())
        .unwrap_or_else(|_| raw_seg.to_string());
    let seg_lower = decoded_seg.to_ascii_lowercase();
    if !seg_lower.starts_with(&expected_prefix)
        || (!seg_lower.ends_with(".zip") && !seg_lower.ends_with(".gz"))
    {
        bail!(
            "Core download URL does not point to a recognized '{}' archive",
            source.asset_prefix
        );
    }
    let asset_name = decoded_seg;

    let expected_sha256 =
        fetch_official_core_sha256(source, &asset_name, fallback_proxy).await?;

    let bytes = fetch_https_capped(
        download_url,
        Duration::from_secs(120),
        MAX_CORE_ARCHIVE_BYTES,
        fallback_proxy,
    )
    .await?;

    verify_sha256(&bytes, &expected_sha256, "Core archive")?;

    let dest = dest_binary.to_path_buf();
    let is_zip = asset_name.to_ascii_lowercase().ends_with(".zip");
    let pref_lower = source.asset_prefix.to_ascii_lowercase();
    tokio::task::spawn_blocking(move || unpack_core_archive(bytes, is_zip, &pref_lower, &dest))
        .await
        .context("Core unpack task panicked")?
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
        // Unsupported arch must return None instead of silently falling back to linux-amd64
        assert!(pick_core_asset_for_target(&prizrak_assets, "prizrak-core", "linux", "riscv64").is_none());

        // Non-compressed assets must be preferred over UPX -compressed- assets
        let kroha_assets = vec![
            json!({"name": "prizrak-kroha-linux-amd64-compressed-v1.19.35-r1.gz"}),
            json!({"name": "prizrak-kroha-linux-amd64-v1.19.35-r1.gz"}),
        ];
        let kroha = pick_core_asset_for_target(&kroha_assets, "prizrak-kroha", "linux", "x86_64")
            .unwrap();
        assert_eq!(
            kroha["name"].as_str(),
            Some("prizrak-kroha-linux-amd64-v1.19.35-r1.gz")
        );
    }

    #[test]
    fn adversarial_validation_and_version_token_checks() {
        assert!(!is_valid_release_tag("."));
        assert!(!is_valid_release_tag(".hidden"));
        assert!(!is_valid_asset_prefix("."));
        assert!(!is_valid_asset_prefix("foo."));
        assert!(is_valid_release_tag("v1.19.35+r1"));

        // Case-insensitive official repo URL check
        assert!(is_official_repo_download_url(
            "https://github.com/legiz-ru/Prizrak-Core/releases/download/v1.19.35-r1/sha256sums.txt",
            "legiz-ru/prizrak-core"
        ));
        assert!(!is_official_repo_download_url(
            "https://evil.com/legiz-ru/Prizrak-Core/releases/download/v1/sha256sums.txt",
            "legiz-ru/Prizrak-Core"
        ));

        // Exact version token extraction avoids substring false negatives ("1.19.35-r1" vs "1.19.35")
        assert_eq!(
            extract_installed_version_token("Mihomo Meta v1.19.35-r1 windows amd64 with go1.24"),
            Some("1.19.35-r1".to_string())
        );
        assert_ne!(
            extract_installed_version_token("Mihomo Meta v1.19.35-r1 windows amd64").as_deref(),
            Some("1.19.35")
        );
        assert_eq!(
            extract_installed_version_token("Mihomo Meta alpha-148bb6b windows amd64"),
            Some("alpha-148bb6b".to_string())
        );
        assert_eq!(extract_installed_version_token("not installed"), None);

        // Mirror URL SSRF & malformed checks
        assert!(crate::settings::validate_mirror_url("https://ghfast.top").is_ok());
        assert!(crate::settings::validate_mirror_url("https://127.0.0.1:8443").is_err());
        assert!(crate::settings::validate_mirror_url("https://localhost:9095").is_err());
        assert!(crate::settings::validate_mirror_url("https://169.254.169.254").is_err());
        assert!(crate::settings::validate_mirror_url("https://user:pass@ghfast.top").is_err());
        assert!(crate::settings::validate_mirror_url("https://ghfast.top?x=1").is_err());
        assert!(crate::settings::validate_mirror_url("https://").is_err());

        // Channel normalization
        assert_eq!(normalize_core_channel(" ALPHA "), "alpha");
        assert_eq!(normalize_core_channel("Prizrak"), "prizrak");
        assert_eq!(normalize_core_channel("custom"), "custom");
        assert_eq!(normalize_core_channel("LOCAL"), "local");
        assert_eq!(normalize_core_channel("release"), "stable");
        assert_eq!(normalize_core_channel(""), "stable");
    }

    #[test]
    fn unpack_core_archive_caps_zip_entries_and_skips_directories() {
        use std::io::Write;
        use zip::write::SimpleFileOptions;

        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("mihomo.exe");

        // 1. Archive with > MAX_CORE_ZIP_ENTRIES is rejected
        let mut too_many_buf = std::io::Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut too_many_buf);
            let opts = SimpleFileOptions::default();
            for i in 0..=MAX_CORE_ZIP_ENTRIES {
                zw.start_file(format!("file-{i}.txt"), opts).unwrap();
                zw.write_all(b"x").unwrap();
            }
            zw.finish().unwrap();
        }
        let err = unpack_core_archive(too_many_buf.into_inner(), true, "mihomo", &dest)
            .unwrap_err();
        assert!(err.to_string().contains("too many entries"), "{err}");

        // 2. Directory entry named `fake.exe/` must be skipped; real binary must be extracted
        let mut dir_entry_buf = std::io::Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut dir_entry_buf);
            let opts = SimpleFileOptions::default();
            zw.add_directory("fake.exe/", opts).unwrap();
            zw.start_file("mihomo.exe", opts).unwrap();
            zw.write_all(b"MZ-real-binary").unwrap();
            zw.finish().unwrap();
        }
        unpack_core_archive(dir_entry_buf.into_inner(), true, "mihomo", &dest).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"MZ-real-binary");

        // 3. Archive with ONLY directory entry `fake.exe/` fails
        let mut only_dir_buf = std::io::Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut only_dir_buf);
            let opts = SimpleFileOptions::default();
            zw.add_directory("fake.exe/", opts).unwrap();
            zw.finish().unwrap();
        }
        assert!(unpack_core_archive(only_dir_buf.into_inner(), true, "mihomo", &dest).is_err());
    }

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
}
