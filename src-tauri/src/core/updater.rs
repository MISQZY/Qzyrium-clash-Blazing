use anyhow::{anyhow, Result};
use regex::Regex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use tokio::process::Command;
use tauri::{AppHandle, Emitter};
use tracing::warn;

pub const MIHOMO_REPO_OWNER: &str = "MetaCubeX";
pub const MIHOMO_REPO_NAME: &str = "mihomo";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CoreChannel {
    Stable,
    Alpha,
}

impl CoreChannel {
    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "stable" => Ok(Self::Stable),
            "alpha" => Ok(Self::Alpha),
            _ => Err(anyhow!("Invalid core channel: expected stable or alpha")),
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            CoreChannel::Stable => "stable",
            CoreChannel::Alpha => "alpha",
        }
    }

    pub fn from_str_opt(s: Option<&str>) -> Self {
        match s {
            Some("alpha") => CoreChannel::Alpha,
            _ => CoreChannel::Stable,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CoreVersionInfo {
    pub channel: String,
    pub installed_version: String,
    pub installed_build: Option<String>,
    pub installed_path: String,
    pub is_bundled: bool,
    pub alpha_installed: bool,
    pub alpha_version: Option<String>,
    pub alpha_build: Option<String>,
    pub stable_installed: bool,
    pub stable_version: Option<String>,
    pub stable_build: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum CoreUpdateStatus {
    Idle,
    Checking,
    UpToDate {
        version: String,
        build: Option<String>,
    },
    Available {
        version: String,
        build: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        release_name: Option<String>,
        download_url: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        sha256: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        release_date: Option<String>,
    },
    Downloading {
        percent: u32,
        #[serde(skip_serializing_if = "Option::is_none")]
        version: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        build: Option<String>,
    },
    Testing {
        #[serde(skip_serializing_if = "Option::is_none")]
        version: Option<String>,
    },
    Installed {
        version: String,
        build: Option<String>,
    },
    Error {
        message: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        rolled_back: Option<bool>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CoreChannelMetadata {
    pub version: String,
    pub build: Option<String>,
    pub sha256: Option<String>,
    pub installed_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CoresMetadata {
    pub active_channel: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stable: Option<CoreChannelMetadata>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alpha: Option<CoreChannelMetadata>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallationJournal {
    pub previous_channel: String,
    pub had_binary: bool,
    pub metadata: CoresMetadata,
    pub committed: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GithubReleaseAsset {
    pub name: String,
    pub digest: Option<String>,
    pub browser_download_url: String,
    pub size: Option<u64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GithubReleasePayload {
    pub tag_name: String,
    pub name: Option<String>,
    pub body: Option<String>,
    pub published_at: Option<String>,
    pub created_at: Option<String>,
    #[serde(default)]
    pub assets: Vec<GithubReleaseAsset>,
}

pub fn match_mihomo_asset<'a>(
    assets: &'a [GithubReleaseAsset],
    platform: &str,
    arch: &str,
) -> Option<&'a GithubReleaseAsset> {
    let is_win = platform == "win32";
    let is_darwin = platform == "darwin";
    let is_linux = platform == "linux";
    let ext = if is_win { ".zip" } else { ".gz" };

    let candidates: Vec<&'a GithubReleaseAsset> = assets
        .iter()
        .filter(|a| a.name.ends_with(ext) && !a.name.to_lowercase().contains("-go1"))
        .collect();

    if is_win {
        if arch == "x64" {
            return candidates
                .iter()
                .find(|a| a.name.contains("windows-amd64-v1"))
                .or_else(|| candidates.iter().find(|a| a.name.contains("windows-amd64-compatible")))
                .or_else(|| candidates.iter().find(|a| a.name.contains("windows-amd64")))
                .copied();
        }
        if arch == "ia32" {
            return candidates.iter().find(|a| a.name.contains("windows-386")).copied();
        }
        if arch == "arm64" {
            return candidates.iter().find(|a| a.name.contains("windows-arm64")).copied();
        }
    }

    if is_darwin {
        if arch == "arm64" {
            return candidates.iter().find(|a| a.name.contains("darwin-arm64")).copied();
        }
        if arch == "x64" {
            return candidates
                .iter()
                .find(|a| a.name.contains("darwin-amd64-v1"))
                .or_else(|| candidates.iter().find(|a| a.name.contains("darwin-amd64-compatible")))
                .or_else(|| candidates.iter().find(|a| a.name.contains("darwin-amd64")))
                .copied();
        }
    }

    if is_linux {
        if arch == "arm64" {
            return candidates.iter().find(|a| a.name.contains("linux-arm64")).copied();
        }
        if arch == "x64" {
            return candidates
                .iter()
                .find(|a| a.name.contains("linux-amd64-v1"))
                .or_else(|| candidates.iter().find(|a| a.name.contains("linux-amd64-compatible")))
                .or_else(|| candidates.iter().find(|a| a.name.contains("linux-amd64")))
                .copied();
        }
    }

    None
}

pub fn parse_checksums_txt(content: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let re = Regex::new(r"(?i)^([a-f0-9]{64})\s+(?:\./)?([^\s\r\n]+)$").unwrap();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(caps) = re.captures(trimmed) {
            let hash = caps[1].to_ascii_lowercase();
            let raw_file = caps[2].trim();
            let filename = raw_file.rsplit(['/', '\\']).next().unwrap_or(raw_file);
            map.insert(filename.to_string(), hash);
        }
    }
    map
}

pub fn parse_checksum_from_body(body: &str, filename: &str) -> Option<String> {
    if body.is_empty() {
        return None;
    }
    let escaped = regex::escape(filename);
    let pattern = format!(r"(?i)(?:\*|#)?\s*{escaped}[\s\S]*?sha256[:\s]+([a-f0-9]{{64}})");
    let re = Regex::new(&pattern).ok()?;
    re.captures(body).map(|caps| caps[1].to_ascii_lowercase())
}

pub fn extract_build_identifier(version_string: &str, asset_name: Option<&str>) -> Option<String> {
    let commit_re = Regex::new(r"(?i)alpha-([a-f0-9]{7,40})").unwrap();
    if let Some(asset) = asset_name {
        if let Some(caps) = commit_re.captures(asset) {
            return Some(caps[1].to_string());
        }
    }
    if let Some(caps) = commit_re.captures(version_string) {
        return Some(caps[1].to_string());
    }

    let date_re = Regex::new(r"(?:Mon|Tue|Wed|Thu|Fri|Sat|Sun)\s+([A-Za-z]+\s+\d+\s+[\d:]+\s+UTC\s+\d{4})").unwrap();
    if let Some(caps) = date_re.captures(version_string) {
        return Some(caps[1].to_string());
    }

    None
}

pub async fn inspect_binary(binary_path: &Path) -> (String, Option<String>) {
    if !binary_path.exists() {
        return ("unknown".to_string(), None);
    }

    let mut command = Command::new(binary_path);
    command.arg("-v").kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x08000000);
    let output = tokio::time::timeout(std::time::Duration::from_secs(5), command.output()).await;
    let output = match output { Ok(output) => output, Err(_) => return ("unknown".into(), None) };

    match output {
        Ok(out) => {
            let raw = String::from_utf8_lossy(&out.stdout).trim().to_string();
            let re = Regex::new(r"(?i)Mihomo\s+(?:Meta\s+)?([^\s]+)(?:.*?((?:Mon|Tue|Wed|Thu|Fri|Sat|Sun)\s+[^\r\n]+))?").unwrap();
            if let Some(caps) = re.captures(&raw) {
                let version = caps.get(1).map(|m| m.as_str().to_string()).unwrap_or_else(|| {
                    raw.lines().next().unwrap_or("unknown").trim().to_string()
                });
                let build = extract_build_identifier(&raw, None);
                (version, build)
            } else {
                let first_line = raw.lines().next().unwrap_or("unknown").trim().to_string();
                let build = extract_build_identifier(&raw, None);
                (first_line, build)
            }
        }
        Err(err) => {
            warn!("Failed to inspect binary at {:?}: {}", binary_path, err);
            ("unknown".to_string(), None)
        }
    }
}

pub fn resolve_core_binary_path(
    app: &AppHandle,
    data_dir: &Path,
    channel: Option<&str>,
) -> PathBuf {
    let channel_name = CoreChannel::from_str_opt(channel).as_str();
    let ext = if cfg!(windows) { ".exe" } else { "" };
    let candidate = data_dir
        .join("cores")
        .join(channel_name)
        .join(format!("mihomo{ext}"));

    if candidate.exists() {
        return candidate;
    }

    crate::core::resources::resolve_bundled_core_path(app, data_dir)
}

pub fn read_cores_metadata(data_dir: &Path) -> CoresMetadata {
    let file = data_dir.join("cores").join("metadata.json");
    if file.exists() {
        if let Ok(content) = fs::read_to_string(&file) {
            if let Ok(meta) = serde_json::from_str::<CoresMetadata>(&content) {
                return meta;
            }
        }
    }
    CoresMetadata {
        active_channel: "stable".to_string(),
        stable: None,
        alpha: None,
    }
}

pub fn write_cores_metadata(data_dir: &Path, metadata: &CoresMetadata) -> Result<()> {
    let dir = data_dir.join("cores");
    fs::create_dir_all(&dir)?;
    let file = dir.join("metadata.json");
    write_installation_json(&file, metadata)
}

fn write_installation_json(path: &Path, value: &impl Serialize) -> Result<()> {
    use std::io::Write;
    let temp = path.with_extension(format!("tmp.{}", uuid::Uuid::new_v4()));
    let result = (|| -> Result<()> {
        let mut file = fs::File::create(&temp)?;
        file.write_all(&serde_json::to_vec_pretty(value)?)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, path)?;
        Ok(())
    })();
    if result.is_err() { let _ = fs::remove_file(&temp); }
    result
}

pub async fn get_core_info(app: &AppHandle, data_dir: &Path, current_channel: &str) -> CoreVersionInfo {
    let ext = if cfg!(windows) { ".exe" } else { "" };
    let metadata = read_cores_metadata(data_dir);

    let cores_dir = data_dir.join("cores");
    let stable_custom_path = cores_dir.join("stable").join(format!("mihomo{ext}"));
    let alpha_path = cores_dir.join("alpha").join(format!("mihomo{ext}"));

    let has_alpha = alpha_path.exists();
    let has_custom_stable = stable_custom_path.exists();

    let bundled_path = crate::core::resources::resolve_bundled_core_path(app, data_dir);
    let (bundled_ver, bundled_build) = inspect_binary(&bundled_path).await;

    let (stable_ver, stable_build) = if has_custom_stable {
        let (v, b) = inspect_binary(&stable_custom_path).await;
        (v, b.or_else(|| metadata.stable.as_ref().and_then(|m| m.build.clone())))
    } else {
        (bundled_ver.clone(), bundled_build.clone().or_else(|| metadata.stable.as_ref().and_then(|m| m.build.clone())))
    };

    let (alpha_ver, alpha_build) = if has_alpha {
        let (v, b) = inspect_binary(&alpha_path).await;
        (Some(v), b.or_else(|| metadata.alpha.as_ref().and_then(|m| m.build.clone())))
    } else {
        (None, metadata.alpha.as_ref().and_then(|m| m.build.clone()))
    };

    let active_path = resolve_core_binary_path(app, data_dir, Some(current_channel));
    let is_bundled = active_path == bundled_path;

    let (installed_version, installed_build) = if current_channel == "alpha" {
        (
            alpha_ver.clone().unwrap_or_else(|| bundled_ver.clone()),
            alpha_build.clone().or_else(|| bundled_build.clone()),
        )
    } else {
        (stable_ver.clone(), stable_build.clone())
    };

    CoreVersionInfo {
        channel: current_channel.to_string(),
        installed_version,
        installed_build,
        installed_path: active_path.to_string_lossy().to_string(),
        is_bundled,
        alpha_installed: has_alpha,
        alpha_version: alpha_ver,
        alpha_build,
        stable_installed: true,
        stable_version: Some(stable_ver),
        stable_build,
    }
}

pub fn recover_installation(
    data_dir: &Path,
    channel: &str,
    _settings: &serde_json::Value,
) -> Result<Option<String>> {
    CoreChannel::parse(channel)?;
    let channel_dir = data_dir.join("cores").join(channel);
    let journal_file = channel_dir.join("installation.json");
    if !journal_file.exists() {
        return Ok(None);
    }

    let journal_str = fs::read_to_string(&journal_file)
        .map_err(|e| anyhow!("Failed to read {channel} installation journal: {e}"))?;
    let journal: InstallationJournal = serde_json::from_str(&journal_str)
        .map_err(|e| anyhow!("Invalid {channel} installation journal: {e}"))?;

    let ext = if cfg!(windows) { ".exe" } else { "" };
    let binary = channel_dir.join(format!("mihomo{ext}"));
    let backup = channel_dir.join("mihomo.backup");

    let mut restored_channel = None;

    if !journal.committed {
        if backup.exists() {
            if binary.exists() {
                fs::remove_file(&binary)?;
            }
            fs::rename(&backup, &binary)
                .map_err(|e| anyhow!("Failed to restore backup binary: {e}"))?;
        } else if !journal.had_binary {
            if binary.exists() {
                fs::remove_file(&binary)?;
            }
        } else if !binary.exists() {
            return Err(anyhow!("Cannot recover previous {channel} core: binary and backup missing"));
        }

        write_cores_metadata(data_dir, &journal.metadata)?;
        restored_channel = Some(journal.previous_channel.clone());
        warn!("Recovered interrupted {channel} core installation (reverted to {})", journal.previous_channel);
    } else if backup.exists() {
        fs::remove_file(&backup)?;
    }

    fs::remove_file(&journal_file)?;
    Ok(restored_channel)
}

pub async fn check_core_update(
    app: &AppHandle,
    data_dir: &Path,
    target_channel: &str,
) -> Result<CoreUpdateStatus> {
    CoreChannel::parse(target_channel)?;
    let client = reqwest::Client::builder()
        .user_agent("QzyriumVPN")
        .timeout(std::time::Duration::from_secs(15))
        .build()?;

    let endpoint = if target_channel == "alpha" {
        format!("https://api.github.com/repos/{MIHOMO_REPO_OWNER}/{MIHOMO_REPO_NAME}/releases/tags/Prerelease-Alpha")
    } else {
        format!("https://api.github.com/repos/{MIHOMO_REPO_OWNER}/{MIHOMO_REPO_NAME}/releases/latest")
    };

    let response = client
        .get(&endpoint)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| anyhow!("GitHub API request failed: {e}"))?;

    if !response.status().is_success() {
        return Err(anyhow!("GitHub API returned HTTP {}", response.status()));
    }

    let release: GithubReleasePayload = response
        .json()
        .await
        .map_err(|e| anyhow!("Failed to parse GitHub release payload: {e}"))?;

    let platform = if cfg!(windows) { "win32" } else if cfg!(target_os = "macos") { "darwin" } else { "linux" };
    let arch = if cfg!(target_arch = "x86_64") { "x64" } else if cfg!(target_arch = "x86") { "ia32" } else { "arm64" };

    let asset = match_mihomo_asset(&release.assets, platform, arch)
        .ok_or_else(|| anyhow!("No compatible Mihomo binary found in {} for {platform}-{arch}", release.tag_name))?;

    let mut sha256 = asset
        .digest
        .as_ref()
        .and_then(|d| Regex::new(r"(?i)^sha256:([a-f0-9]{64})$").unwrap().captures(d))
        .map(|caps| caps[1].to_ascii_lowercase());

    if sha256.is_none() {
        if let Some(chk_asset) = release.assets.iter().find(|a| a.name == "checksums.txt") {
            if let Ok(chk_res) = client.get(&chk_asset.browser_download_url).send().await {
                if chk_res.status().is_success() {
                    if let Ok(chk_text) = chk_res.text().await {
                        let parsed = parse_checksums_txt(&chk_text);
                        sha256 = parsed.get(&asset.name).cloned();
                    }
                }
            }
        }
    }

    if sha256.is_none() {
        if let Some(body) = &release.body {
            sha256 = parse_checksum_from_body(body, &asset.name);
        }
    }

    let mut remote_version = release.tag_name.clone();
    let mut remote_build: Option<String> = None;

    if target_channel == "alpha" {
        if let Some(ver_asset) = release.assets.iter().find(|a| a.name == "version.txt") {
            if let Ok(ver_res) = client.get(&ver_asset.browser_download_url).send().await {
                if ver_res.status().is_success() {
                    if let Ok(txt) = ver_res.text().await {
                        let trimmed = txt.trim().to_string();
                        if !trimmed.is_empty() {
                            remote_version = trimmed.clone();
                            remote_build = extract_build_identifier(&trimmed, Some(&asset.name));
                        }
                    }
                }
            }
        }
        if remote_build.is_none() {
            remote_build = extract_build_identifier(&asset.name, Some(&asset.name));
        }
    }

    let info = get_core_info(app, data_dir, target_channel).await;
    let is_installed = if target_channel == "alpha" { info.alpha_installed } else { true };
    let current_version = if target_channel == "alpha" { info.alpha_version } else { info.stable_version };
    let current_build = if target_channel == "alpha" { info.alpha_build } else { info.stable_build };

    let is_same_version = is_installed && current_version.as_deref() == Some(&remote_version);
    let is_same_build = remote_build.is_none() || (is_installed && current_build == remote_build);

    if is_installed && is_same_version && is_same_build {
        Ok(CoreUpdateStatus::UpToDate {
            version: remote_version,
            build: remote_build,
        })
    } else {
        Ok(CoreUpdateStatus::Available {
            version: remote_version,
            build: remote_build,
            release_name: release.name.or(Some(release.tag_name)),
            download_url: asset.browser_download_url.clone(),
            sha256,
            release_date: release.published_at.or(release.created_at),
        })
    }
}

pub async fn test_candidate_configuration(
    candidate_binary: &Path,
    data_dir: &Path,
    settings: &serde_json::Value,
    profile_repo: &crate::profile::ProfileRepository,
) -> Result<()> {
    let active_profile = profile_repo.get_active().await;
    let profile_yaml = match &active_profile {
        Some(p) => profile_repo
            .get_raw_config(&p.id)
            .await
            .map_err(|e| anyhow!("{e}"))?
            .unwrap_or_default(),
        None => String::new(),
    };

    let builder = crate::core::ActiveConfigBuilder::from_settings(settings.clone());
    let rules = match active_profile {
        Some(profile) => profile_repo.get_custom_rules(&profile.id).await?,
        None => Vec::new(),
    };
    crate::core::rule_validation::validate_rules(&builder, &profile_yaml, rules, candidate_binary, data_dir).await?;
    Ok(())
}

const MAX_ARCHIVE_SIZE: u64 = 128 * 1024 * 1024;
const MAX_CORE_SIZE: u64 = 256 * 1024 * 1024;

struct TemporaryArchive(PathBuf);
impl Drop for TemporaryArchive {
    fn drop(&mut self) { let _ = fs::remove_file(&self.0); }
}

pub fn extract_core_archive(archive: &Path, target: &Path, download_url: &str) -> Result<()> {
    use std::io::{Read, Write};
    let input = fs::File::open(archive)?;
    let path = reqwest::Url::parse(download_url).map(|url| url.path().to_string()).unwrap_or_else(|_| download_url.into());
    let mut output = fs::File::create(target)?;
    let copy = |reader: &mut dyn Read, output: &mut fs::File| -> Result<()> {
        let length = std::io::copy(&mut reader.take(MAX_CORE_SIZE + 1), output)?;
        if length == 0 || length > MAX_CORE_SIZE { return Err(anyhow!("Invalid extracted core size")); }
        Ok(())
    };
    let result = (|| -> Result<()> {
        if path.ends_with(".zip") {
            let mut zip = zip::ZipArchive::new(input)?;
            let mut found = false;
            for index in 0..zip.len() {
                let mut entry = zip.by_index(index)?;
                let name = entry.name().rsplit('/').next().unwrap_or("");
                if !entry.is_dir() && (name.eq_ignore_ascii_case("mihomo.exe") || name == "mihomo") {
                    copy(&mut entry, &mut output)?;
                    found = true;
                    break;
                }
            }
            if !found { return Err(anyhow!("Core archive does not contain Mihomo")); }
        } else if path.ends_with(".gz") {
            copy(&mut flate2::read::GzDecoder::new(input), &mut output)?;
        } else {
            copy(&mut std::io::BufReader::new(input), &mut output)?;
        }
        output.flush()?;
        output.sync_all()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            output.set_permissions(fs::Permissions::from_mode(0o755))?;
        }
        Ok(())
    })();
    drop(output);
    if result.is_err() { let _ = fs::remove_file(target); }
    result
}

pub async fn download_and_extract_core(
    app: &AppHandle,
    download_url: &str,
    expected_sha256: &str,
    target_dir: &Path,
    version: &str,
    build: Option<&str>,
) -> Result<PathBuf> {
    use futures_util::StreamExt;

    let client = reqwest::Client::builder()
        .user_agent("QzyriumVPN")
        .timeout(std::time::Duration::from_secs(120))
        .build()?;

    let response = client.get(download_url).send().await?;
    if !response.status().is_success() {
        return Err(anyhow!("HTTP error downloading core: {}", response.status()));
    }

    let total_size = response.content_length().unwrap_or(0);
    let mut downloaded = 0u64;
    let mut stream = response.bytes_stream();
    fs::create_dir_all(target_dir)?;
    let archive = TemporaryArchive(target_dir.join(format!("archive-{}.tmp", uuid::Uuid::new_v4())));
    let mut file = tokio::fs::File::create(&archive.0).await?;
    let mut hasher = Sha256::new();
    if total_size > MAX_ARCHIVE_SIZE { return Err(anyhow!("Core archive exceeds size limit")); }

    let _ = app.emit("event:core-update-status", CoreUpdateStatus::Downloading {
        percent: 0,
        version: Some(version.to_string()),
        build: build.map(String::from),
    });

    let mut last_percent = 0;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        if downloaded + chunk.len() as u64 > MAX_ARCHIVE_SIZE { return Err(anyhow!("Core archive exceeds size limit")); }
        use tokio::io::AsyncWriteExt;
        file.write_all(&chunk).await?;
        hasher.update(&chunk);
        downloaded += chunk.len() as u64;
        if total_size > 0 {
            let percent = ((downloaded as f64 / total_size as f64) * 100.0).round() as u32;
            if percent != last_percent {
                last_percent = percent;
                let _ = app.emit("event:core-update-status", CoreUpdateStatus::Downloading {
                    percent: percent.min(100),
                    version: Some(version.to_string()),
                    build: build.map(String::from),
                });
            }
        }
    }

    // Verify SHA-256
    file.sync_all().await?;
    drop(file);
    let actual_sha256 = format!("{:x}", hasher.finalize());
    if actual_sha256.to_ascii_lowercase() != expected_sha256.to_ascii_lowercase() {
        return Err(anyhow!(
            "SHA-256 mismatch: expected {expected_sha256}, got {actual_sha256}"
        ));
    }

    let temp_path = target_dir.join(format!("mihomo-{}.tmp", uuid::Uuid::new_v4()));
    let candidate = temp_path.clone();
    let url = download_url.to_string();
    tokio::task::spawn_blocking(move || extract_core_archive(&archive.0, &candidate, &url)).await??;

    Ok(temp_path)
}

pub async fn switch_or_install_core(
    app: &AppHandle,
    state: &crate::runtime::AppState,
    target_channel: &str,
    force_install: bool,
) -> std::result::Result<CoreVersionInfo, String> {
    CoreChannel::parse(target_channel).map_err(|e| e.to_string())?;
    let _operation = state.core_operation.lock().await;
    let ext = if cfg!(windows) { ".exe" } else { "" };
    let cores_dir = state.data_dir.join("cores");
    let channel_dir = cores_dir.join(target_channel);
    let target_binary = channel_dir.join(format!("mihomo{ext}"));

    let settings = state.settings_service.get_value().await;
    let previous_channel = settings["kernel"]["channel"]
        .as_str()
        .unwrap_or("stable")
        .to_string();

    let needs_download = force_install || (!target_binary.exists() && target_channel == "alpha");

    let temp_candidate = if needs_download {
        let update_check = check_core_update(app, &state.data_dir, target_channel)
            .await
            .map_err(|e| e.to_string())?;
        match update_check {
            CoreUpdateStatus::Available {
                download_url,
                sha256,
                version,
                build,
                ..
            } => {
                let expected_sha256 = sha256.ok_or_else(|| {
                    "No trusted SHA-256 checksum available for core archive".to_string()
                })?;
                let temp_path = download_and_extract_core(
                    app,
                    &download_url,
                    &expected_sha256,
                    &channel_dir,
                    &version,
                    build.as_deref(),
                )
                .await
                .map_err(|e| e.to_string())?;
                Some((temp_path, version, build, expected_sha256))
            }
            CoreUpdateStatus::UpToDate { .. } => {
                if target_binary.exists() {
                    None
                } else {
                    return Err("Target binary is up-to-date but binary file missing".into());
                }
            }
            CoreUpdateStatus::Error { message, .. } => {
                return Err(message);
            }
            _ => return Err("No core update available for download".into()),
        }
    } else {
        None
    };

    let effective_candidate = if let Some((ref temp_path, _, _, _)) = temp_candidate {
        temp_path.clone()
    } else if target_binary.exists() {
        target_binary.clone()
    } else {
        crate::core::resources::resolve_bundled_core_path(app, &state.data_dir)
    };

    // 1. Test candidate binary with -t
    let _ = app.emit(
        "event:core-update-status",
        serde_json::json!({
            "state": "testing"
        }),
    );

    let mut test_settings = settings.clone();
    test_settings["kernel"]["channel"] = serde_json::json!(target_channel);

    if let Err(test_err) = test_candidate_configuration(
        &effective_candidate,
        &state.data_dir,
        &test_settings,
        &state.profile_repo,
    )
    .await
    {
        if let Some((ref temp_path, _, _, _)) = temp_candidate {
            let _ = std::fs::remove_file(temp_path);
        }
        let _ = app.emit(
            "event:core-update-status",
            serde_json::json!({
                "state": "error",
                "message": test_err.to_string(),
                "rolledBack": false
            }),
        );
        return Err(test_err.to_string());
    }

    // Keep the lifecycle lock through promotion, startup and rollback.
    let was_running = state.process_mgr.get_state().await == crate::core::CoreState::Running;
    let backup_path = channel_dir.join("mihomo.backup");
    let journal_path = channel_dir.join("installation.json");
    let mut journal = InstallationJournal {
        previous_channel: previous_channel.clone(),
        had_binary: target_binary.exists(),
        metadata: read_cores_metadata(&state.data_dir),
        committed: false,
    };
    let mut journal_written = false;
    let mut stopped = false;
    let mut settings_changed = false;
    let result = async {
        if temp_candidate.is_some() {
            fs::create_dir_all(&channel_dir).map_err(|e| e.to_string())?;
            if backup_path.exists() { return Err("An unrecovered core backup already exists".to_string()); }
            write_installation_json(&journal_path, &journal).map_err(|e| e.to_string())?;
            journal_written = true;
        }
        if was_running {
            stopped = true;
            crate::core::lifecycle::stop_core_locked(state).await?;
        }
        if let Some((ref temp_path, _, _, _)) = temp_candidate {
            if target_binary.exists() {
                fs::rename(&target_binary, &backup_path).map_err(|e| e.to_string())?;
            }
            fs::rename(temp_path, &target_binary).map_err(|e| e.to_string())?;
        }
        // Binary resolution reads this setting when starting the candidate.
        state.settings_service.update_value(serde_json::json!({
            "kernel": { "channel": target_channel }
        })).await.map_err(|e| e.to_string())?;
        settings_changed = true;
        if was_running { crate::core::lifecycle::start_core_locked(app, state).await?; }

        let mut meta = journal.metadata.clone();
        meta.active_channel = target_channel.to_string();
        if let Some((_, ref version, ref build, ref sha)) = temp_candidate {
            let channel_meta = CoreChannelMetadata {
                version: version.clone(), build: build.clone(), sha256: Some(sha.clone()),
                installed_at: chrono::Utc::now().to_rfc3339(),
            };
            if target_channel == "alpha" { meta.alpha = Some(channel_meta); }
            else { meta.stable = Some(channel_meta); }
        }
        write_cores_metadata(&state.data_dir, &meta).map_err(|e| e.to_string())?;
        if journal_written {
            journal.committed = true;
            write_installation_json(&journal_path, &journal).map_err(|e| e.to_string())?;
        }
        Ok::<(), String>(())
    }.await;

    if let Err(error) = result {
        let rollback = async {
            if stopped { crate::core::lifecycle::stop_core_locked(state).await?; }
            if journal_written {
                recover_installation(&state.data_dir, target_channel, &settings).map_err(|e| e.to_string())?;
            } else if settings_changed {
                write_cores_metadata(&state.data_dir, &journal.metadata).map_err(|e| e.to_string())?;
            }
            if settings_changed {
                state.settings_service.update_value(serde_json::json!({
                    "kernel": { "channel": previous_channel }
                })).await.map_err(|e| e.to_string())?;
            }
            if stopped { crate::core::lifecycle::start_core_locked(app, state).await?; }
            Ok::<(), String>(())
        }.await;
        if let Some((ref temp_path, _, _, _)) = temp_candidate { let _ = fs::remove_file(temp_path); }
        let message = match &rollback {
            Ok(()) => format!("Core switch failed: {error}. Rolled back to previous core."),
            Err(recovery) => format!("Core switch failed: {error}. Rollback failed: {recovery}"),
        };
        let _ = app.emit("event:core-update-status", serde_json::json!({
            "state": "error", "message": message, "rolledBack": rollback.is_ok()
        }));
        let _ = app.emit("event:settings-changed", ());
        return Err(message);
    }
    if journal_written {
        // A committed journal is safe to clean up again on the next startup.
        if let Err(error) = recover_installation(&state.data_dir, target_channel, &settings) {
            warn!("Core installation cleanup deferred: {error}");
        }
    }
    let info = get_core_info(app, &state.data_dir, target_channel).await;
    let _ = app.emit(
        "event:core-update-status",
        serde_json::json!({
            "state": "installed",
            "version": info.installed_version,
            "build": info.installed_build
        }),
    );
    let _ = app.emit("event:settings-changed", serde_json::Value::Null);

    Ok(info)
}
