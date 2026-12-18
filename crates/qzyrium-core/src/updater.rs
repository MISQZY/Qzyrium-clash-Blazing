use crate::atomic::write_atomic;
use crate::models::{CoreVersionInfo, WhatsNewRelease};
use anyhow::{bail, Context, Result};
use reqwest::Client;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

/// Remote GitHub repository for application updates.
const APP_REPO: Option<&str> = Some("MISQZY/Qzyrium-clash-Blazing");
const MIHOMO_REPO: &str = "MetaCubeX/mihomo";
const MAX_CORE_ARCHIVE_BYTES: usize = 100 * 1024 * 1024;
const MAX_CORE_BINARY_BYTES: usize = 200 * 1024 * 1024;
const MAX_GEO_FILE_BYTES: usize = 80 * 1024 * 1024;
const MIN_GEO_FILE_BYTES: usize = 16 * 1024;

fn build_http_client(proxy_url: Option<&str>) -> Result<Client> {
    build_http_client_with_pool(proxy_url, true)
}

fn build_http_client_with_pool(proxy_url: Option<&str>, allow_idle_pool: bool) -> Result<Client> {
    let mut builder = Client::builder()
        .user_agent(format!("Qzyrium-clash/{}", env!("CARGO_PKG_VERSION")));
    if !allow_idle_pool {
        builder = builder.pool_max_idle_per_host(0);
    }
    if let Some(proxy) = proxy_url.map(str::trim).filter(|s| !s.is_empty()) {
        builder = builder.proxy(reqwest::Proxy::all(proxy)?);
    }
    Ok(builder.build()?)
}

fn shared_http_client() -> Result<&'static Client> {
    static CLIENT: OnceLock<std::result::Result<Client, String>> = OnceLock::new();
    match CLIENT.get_or_init(|| build_http_client(None).map_err(|e| e.to_string())) {
        Ok(c) => Ok(c),
        Err(msg) => bail!("Failed to create shared updater HTTP client: {}", msg),
    }
}

async fn read_response_capped(resp: reqwest::Response, max_bytes: usize) -> Result<Vec<u8>> {
    read_response_capped_with_progress(resp, max_bytes, None).await
}

async fn read_response_capped_with_progress(
    mut resp: reqwest::Response,
    max_bytes: usize,
    on_progress: Option<&(dyn Fn(u8) + Send + Sync)>,
) -> Result<Vec<u8>> {
    let total = resp.content_length();
    if let Some(cl) = total {
        if cl as usize > max_bytes {
            bail!("Response exceeds {} MiB size limit", max_bytes / (1024 * 1024));
        }
    }
    let mut out = Vec::with_capacity(
        total
            .map(|n| (n as usize).min(max_bytes))
            .unwrap_or(64 * 1024),
    );
    let mut last_pct: u8 = u8::MAX;
    while let Some(chunk) = resp.chunk().await? {
        if out.len().saturating_add(chunk.len()) > max_bytes {
            bail!("Response exceeds {} MiB size limit", max_bytes / (1024 * 1024));
        }
        out.extend_from_slice(&chunk);
        if let (Some(cb), Some(total)) = (on_progress, total) {
            if total > 0 {
                let pct = ((out.len() as u128 * 100) / total as u128).min(100) as u8;
                if pct != last_pct {
                    last_pct = pct;
                    cb(pct);
                }
            }
        }
    }
    Ok(out)
}

pub fn apply_mirror(url: &str, mirror: &str) -> String {
    let m = mirror.trim().trim_end_matches('/');
    if m.is_empty() {
        url.to_string()
    } else {
        format!("{}/{}", m, url)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppReleaseTarget {
    /// Desktop releases (`desktop-vX.Y.Z` plus legacy bare `vX.Y.Z` tags).
    Desktop,
    /// Android & Android TV releases (`android-vX.Y.Z`).
    Android,
    /// iOS releases (`ios-vX.Y.Z`).
    Ios,
}

impl AppReleaseTarget {
    pub fn parse_stable_version(self, tag: &str) -> Option<&str> {
        let trimmed = tag.trim();
        let ver = match self {
            Self::Desktop => strip_ascii_prefix(trimmed, "desktop-v")
                .or_else(|| strip_ascii_prefix(trimmed, "v")),
            Self::Android => strip_ascii_prefix(trimmed, "android-v"),
            Self::Ios => strip_ascii_prefix(trimmed, "ios-v"),
        }?;
        is_stable_semver(ver).then_some(ver)
    }

    pub fn pick_installer_asset(self, assets: &[Value]) -> Option<&Value> {
        let prefer_portable =
            cfg!(windows) && std::env::args_os().skip(1).any(|a| a == "--portable");
        self.pick_installer_asset_with_options(assets, prefer_portable, &[])
    }

    pub fn pick_installer_asset_with_options<'a>(
        self,
        assets: &'a [Value],
        prefer_portable: bool,
        preferred_abis: &[&str],
    ) -> Option<&'a Value> {
        let name_of = |a: &Value| a["name"].as_str().unwrap_or("").to_ascii_lowercase();
        match self {
            Self::Desktop => {
                if cfg!(windows) {
                    let is_setup = |n: &str| n.ends_with(".exe") && n.contains("setup");
                    let is_portable = |n: &str| n.ends_with(".exe") && !n.contains("setup");
                    if prefer_portable {
                        assets
                            .iter()
                            .find(|a| is_portable(&name_of(a)))
                            .or_else(|| assets.iter().find(|a| is_setup(&name_of(a))))
                    } else {
                        assets
                            .iter()
                            .find(|a| is_setup(&name_of(a)))
                            .or_else(|| assets.iter().find(|a| is_portable(&name_of(a))))
                    }
                } else if cfg!(target_os = "macos") {
                    let arch_hints: &[&str] = if cfg!(target_arch = "aarch64") {
                        &["arm64", "aarch64"]
                    } else {
                        &["x64", "x86_64", "amd64"]
                    };
                    assets
                        .iter()
                        .find(|a| {
                            let n = name_of(a);
                            n.ends_with(".dmg") && arch_hints.iter().any(|h| n.contains(h))
                        })
                        .or_else(|| {
                            assets.iter().find(|a| {
                                let n = name_of(a);
                                n.ends_with(".dmg") && n.contains("universal")
                            })
                        })
                        .or_else(|| assets.iter().find(|a| name_of(a).ends_with(".dmg")))
                } else {
                    let arch_hints: &[&str] = if cfg!(target_arch = "aarch64") {
                        &["arm64", "aarch64"]
                    } else {
                        &["x64", "x86_64", "amd64"]
                    };
                    assets
                        .iter()
                        .find(|a| {
                            let n = name_of(a);
                            n.ends_with(".appimage") && arch_hints.iter().any(|h| n.contains(h))
                        })
                        .or_else(|| assets.iter().find(|a| name_of(a).ends_with(".appimage")))
                }
            }
            Self::Android => {
                for abi in preferred_abis {
                    let needle = abi.to_ascii_lowercase();
                    if let Some(found) = assets.iter().find(|a| {
                        let n = name_of(a);
                        n.ends_with(".apk") && n.contains(&needle)
                    }) {
                        return Some(found);
                    }
                }
                assets
                    .iter()
                    .find(|a| {
                        let n = name_of(a);
                        n.ends_with(".apk") && n.contains("universal")
                    })
                    .or_else(|| assets.iter().find(|a| name_of(a).ends_with(".apk")))
            }
            Self::Ios => assets.iter().find(|a| name_of(a).ends_with(".ipa")),
        }
    }

    pub fn allows_installer_filename(self, name: &str) -> bool {
        let lower = name.to_ascii_lowercase();
        match self {
            Self::Desktop => {
                lower.ends_with(".exe") || lower.ends_with(".appimage") || lower.ends_with(".dmg")
            }
            Self::Android => lower.ends_with(".apk"),
            Self::Ios => lower.ends_with(".ipa"),
        }
    }
}

fn strip_ascii_prefix<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if s.as_bytes()
        .get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix.as_bytes()))
    {
        Some(&s[prefix.len()..])
    } else {
        None
    }
}

#[derive(serde::Deserialize)]
struct GithubRelease {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    html_url: Option<String>,
    body: Option<String>,
    #[serde(default)]
    assets: Vec<Value>,
}

fn is_stable_semver(version: &str) -> bool {
    let mut parts = version.split('.');
    (0..3).all(|_| {
        parts.next().is_some_and(|p| {
            !p.is_empty() && p.bytes().all(|c| c.is_ascii_digit()) && p.parse::<u32>().is_ok()
        })
    }) && parts.next().is_none()
}

fn stable_release_for_target(release: &GithubRelease, target: AppReleaseTarget) -> bool {
    !release.draft
        && !release.prerelease
        && target.parse_stable_version(&release.tag_name).is_some()
}

fn commit_notes(messages: Vec<String>, comparison: bool) -> Vec<String> {
    static HOUSEKEEPING: OnceLock<regex::Regex> = OnceLock::new();
    let housekeeping = HOUSEKEEPING.get_or_init(|| {
        regex::Regex::new(
            r"(?i)^(?:chore(?:\(release\))?:\s*bump(?:\s+version)?\s+to\s+\d|release qzyrium-clash blazing v?\d+\.\d+\.\d+$)",
        )
        .expect("valid housekeeping regex")
    });
    let mut notes: Vec<_> = messages
        .iter()
        .filter_map(|m| m.lines().next())
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with("Merge ") && !housekeeping.is_match(s))
        .map(str::to_owned)
        .collect();
    // GitHub compare is chronological, /commits is already newest first.
    if comparison {
        notes.reverse();
    }
    notes
}

async fn github_json<T: serde::de::DeserializeOwned>(
    client: &Client,
    url: String,
    timeout: Duration,
) -> Result<T> {
    let resp = client
        .get(url)
        .timeout(timeout)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await?
        .error_for_status()?;
    let bytes = read_response_capped(resp, 4 * 1024 * 1024).await?;
    Ok(serde_json::from_slice(&bytes)?)
}

async fn release_commits(
    client: &Client,
    base: &str,
    tag: &str,
    previous: Option<&str>,
) -> Result<Vec<String>> {
    // The first Blaze release only contains a Full Changelog link. Anchor
    // history at its tag so unreleased work from the default branch stays out.
    let endpoint = match previous {
        Some(prev) => format!("{base}/compare/{prev}...{tag}?"),
        None => format!("{base}/commits?sha={tag}&"),
    };
    let mut messages = Vec::new();
    for page in 1..=10 {
        let data: Value = github_json(
            client,
            format!("{endpoint}per_page=100&page={page}"),
            Duration::from_secs(8),
        )
        .await?;
        let commits = if previous.is_some() {
            &data["commits"]
        } else {
            &data
        };
        let commits = commits.as_array().context("Missing GitHub commits")?;
        messages.extend(
            commits
                .iter()
                .filter_map(|item| item["commit"]["message"].as_str().map(str::to_owned)),
        );
        if commits.len() < 100 {
            break;
        }
    }
    Ok(commit_notes(messages, previous.is_some()))
}

pub async fn fetch_whats_new_releases(
    target: AppReleaseTarget,
    current_version: &str,
) -> Result<Vec<WhatsNewRelease>> {
    fetch_whats_new_releases_since(target, current_version, None).await
}

pub async fn fetch_whats_new_releases_since(
    target: AppReleaseTarget,
    current_version: &str,
    last_seen_version: Option<&str>,
) -> Result<Vec<WhatsNewRelease>> {
    let Some(repo) = APP_REPO else {
        return Ok(Vec::new());
    };
    let client = shared_http_client()?;
    let base = format!("https://api.github.com/repos/{repo}");
    let current = current_version.trim().trim_start_matches(['v', 'V']);
    let floor = last_seen_version
        .map(|s| s.trim().trim_start_matches(['v', 'V']))
        .filter(|s| !s.is_empty());
    let mut releases = Vec::new();
    for page in 1..=5 {
        let batch: Vec<GithubRelease> = github_json(
            client,
            format!("{base}/releases?per_page=100&page={page}"),
            Duration::from_secs(8),
        )
        .await?;
        let last = batch.len() < 100;
        releases.extend(
            batch
                .into_iter()
                .filter(|r| stable_release_for_target(r, target)),
        );
        let reached_floor = match floor {
            Some(f) => releases.iter().any(|r| {
                target
                    .parse_stable_version(&r.tag_name)
                    .is_some_and(|v| compare_semver(v, f).is_le())
            }),
            None => releases.iter().any(|r| {
                target
                    .parse_stable_version(&r.tag_name)
                    .is_some_and(|v| compare_semver(v, current).is_lt())
            }),
        };
        if last || reached_floor {
            break;
        }
    }
    releases.sort_by(|a, b| {
        let va = target.parse_stable_version(&a.tag_name).unwrap_or("0.0.0");
        let vb = target.parse_stable_version(&b.tag_name).unwrap_or("0.0.0");
        compare_semver(vb, va)
    });
    let Some(start_idx) = releases
        .iter()
        .position(|r| target.parse_stable_version(&r.tag_name) == Some(current))
    else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for idx in start_idx..releases.len().min(start_idx + 8) {
        let release = &releases[idx];
        let ver = target
            .parse_stable_version(&release.tag_name)
            .unwrap_or(current);
        if idx > start_idx {
            let Some(f) = floor else { break };
            if compare_semver(ver, f).is_le() {
                break;
            }
        }
        let previous = releases.get(idx + 1).map(|r| r.tag_name.as_str());
        let previous_version = releases
            .get(idx + 1)
            .and_then(|r| target.parse_stable_version(&r.tag_name))
            .map(str::to_owned);
        let mut notes = release_commits(client, &base, &release.tag_name, previous)
            .await
            .unwrap_or_default();
        if notes.is_empty() {
            if let Some(body) = release
                .body
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                notes.push(body.to_owned());
            }
        }
        out.push(WhatsNewRelease {
            version: ver.to_owned(),
            previous_version,
            notes,
        });
    }
    Ok(out)
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct AppUpdateStatus {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub release_url: Option<String>,
    pub installer_url: Option<String>,
    pub installer_sha256: Option<String>,
    pub notes: String,
}

fn select_latest_release_for_target(
    releases: &[GithubRelease],
    target: AppReleaseTarget,
) -> Option<(&GithubRelease, &str)> {
    releases
        .iter()
        .filter(|r| stable_release_for_target(r, target))
        .filter_map(|r| target.parse_stable_version(&r.tag_name).map(|v| (r, v)))
        .max_by(|(_, va), (_, vb)| compare_semver(va, vb))
}

fn parse_atom_releases(xml: &str, repo: &str) -> Vec<GithubRelease> {
    static TAG_HREF_RE: OnceLock<regex::Regex> = OnceLock::new();
    let tag_href_re = TAG_HREF_RE.get_or_init(|| {
        regex::Regex::new(r#"href="https://github\.com/[^"/]+/[^"/]+/releases/tag/([^"/?#]+)""#)
            .expect("valid atom tag href regex")
    });
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for entry in xml.split("<entry>").skip(1) {
        let entry = entry.split("</entry>").next().unwrap_or(entry);
        let Some(caps) = tag_href_re.captures(entry) else {
            continue;
        };
        let raw_tag = caps[1].trim();
        let tag = urlencoding::decode(raw_tag)
            .map(|c| c.into_owned())
            .unwrap_or_else(|_| raw_tag.to_string());
        if tag.is_empty() || !seen.insert(tag.clone()) {
            continue;
        }
        out.push(GithubRelease {
            html_url: Some(format!("https://github.com/{repo}/releases/tag/{tag}")),
            tag_name: tag,
            draft: false,
            prerelease: false,
            body: None,
            assets: Vec::new(),
        });
    }
    out
}

fn parse_expanded_assets(html: &str, repo: &str, tag: &str) -> Vec<Value> {
    static ASSET_HREF_RE: OnceLock<regex::Regex> = OnceLock::new();
    let asset_re = ASSET_HREF_RE.get_or_init(|| {
        regex::Regex::new(r#"href="(/[^"]+/releases/download/[^"]+)""#)
            .expect("valid expanded assets href regex")
    });
    let expected_prefix = format!("/{repo}/releases/download/{tag}/").to_ascii_lowercase();
    let mut seen = std::collections::HashSet::new();
    let mut assets = Vec::new();
    for caps in asset_re.captures_iter(html) {
        let path = &caps[1];
        if !path.to_ascii_lowercase().starts_with(&expected_prefix) {
            continue;
        }
        let Some(raw_name) = path.rsplit('/').next() else {
            continue;
        };
        let name = urlencoding::decode(raw_name)
            .map(|c| c.into_owned())
            .unwrap_or_else(|_| raw_name.to_string());
        if name.is_empty() || !seen.insert(name.clone()) {
            continue;
        }
        assets.push(serde_json::json!({
            "name": name,
            "browser_download_url": format!("https://github.com{path}"),
        }));
    }
    assets
}

fn parse_sha256sums_entry(text: &str, asset_name: &str) -> Option<String> {
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        if let (Some(hash), Some(file)) = (parts.next(), parts.next()) {
            let clean = file.trim_start_matches('*').trim_start_matches("./");
            if clean.eq_ignore_ascii_case(asset_name)
                && hash.len() == 64
                && hash.bytes().all(|b| b.is_ascii_hexdigit())
            {
                return Some(hash.to_ascii_lowercase());
            }
        }
    }
    None
}

async fn fetch_releases_via_api(
    client: &Client,
    repo: &str,
    target: AppReleaseTarget,
) -> Result<Vec<GithubRelease>> {
    let mut matching = Vec::new();
    for page in 1..=5 {
        let batch: Vec<GithubRelease> = github_json(
            client,
            format!("https://api.github.com/repos/{repo}/releases?per_page=100&page={page}"),
            Duration::from_secs(12),
        )
        .await?;
        let last = batch.len() < 100;
        matching.extend(
            batch
                .into_iter()
                .filter(|r| stable_release_for_target(r, target)),
        );
        if last || !matching.is_empty() {
            break;
        }
    }
    Ok(matching)
}

async fn fetch_release_via_atom(
    client: &Client,
    repo: &str,
    target: AppReleaseTarget,
) -> Result<Option<GithubRelease>> {
    let atom_url = format!("https://github.com/{repo}/releases.atom");
    let atom_resp = client
        .get(&atom_url)
        .timeout(Duration::from_secs(12))
        .header("Accept", "application/atom+xml, application/xml, text/xml")
        .send()
        .await?
        .error_for_status()?;
    let atom_bytes = read_response_capped(atom_resp, 2 * 1024 * 1024).await?;
    let xml = String::from_utf8_lossy(&atom_bytes);
    let candidates = parse_atom_releases(&xml, repo);
    let Some((best, _)) = select_latest_release_for_target(&candidates, target) else {
        return Ok(None);
    };
    let mut release = GithubRelease {
        tag_name: best.tag_name.clone(),
        draft: false,
        prerelease: false,
        html_url: best.html_url.clone(),
        body: best.body.clone(),
        assets: Vec::new(),
    };
    let expanded_url = format!(
        "https://github.com/{repo}/releases/expanded_assets/{}",
        urlencoding::encode(&release.tag_name)
    );
    let resp = client
        .get(&expanded_url)
        .timeout(Duration::from_secs(12))
        .header("Accept", "text/html,application/xhtml+xml")
        .send()
        .await?
        .error_for_status()?;
    let html_bytes = read_response_capped(resp, 2 * 1024 * 1024).await?;
    let html = String::from_utf8_lossy(&html_bytes);
    release.assets = parse_expanded_assets(&html, repo, &release.tag_name);
    if release.assets.is_empty() {
        bail!(
            "Expanded release assets page for {} returned no downloadable files",
            release.tag_name
        );
    }
    Ok(Some(release))
}

async fn check_app_update_with_client(
    client: &Client,
    repo: &str,
    target: AppReleaseTarget,
    current: &str,
) -> Result<AppUpdateStatus> {
    let selected = match fetch_releases_via_api(client, repo, target).await {
        Ok(matching) => select_latest_release_for_target(&matching, target).map(|(r, v)| {
            (
                GithubRelease {
                    tag_name: r.tag_name.clone(),
                    draft: r.draft,
                    prerelease: r.prerelease,
                    html_url: r.html_url.clone(),
                    body: r.body.clone(),
                    assets: r.assets.clone(),
                },
                v.to_string(),
            )
        }),
        Err(api_err) => {
            tracing::warn!(
                "GitHub REST API release check failed ({api_err}); falling back to releases.atom"
            );
            match fetch_release_via_atom(client, repo, target).await {
                Ok(Some(rel)) => target
                    .parse_stable_version(&rel.tag_name)
                    .map(|v| v.to_string())
                    .map(|v| (rel, v)),
                Ok(None) => None,
                Err(atom_err) => {
                    return Err(api_err.context(format!("Atom fallback also failed: {atom_err}")));
                }
            }
        }
    };

    let Some((release, latest)) = selected else {
        return Ok(AppUpdateStatus {
            current_version: current.to_string(),
            latest_version: current.to_string(),
            update_available: false,
            release_url: None,
            installer_url: None,
            installer_sha256: None,
            notes: String::new(),
        });
    };

    let update_available = compare_semver(&latest, current) == std::cmp::Ordering::Greater;

    let mut installer_url = None;
    let mut installer_sha256 = None;
    if let Some(asset) = target.pick_installer_asset(&release.assets) {
        let asset_name = asset["name"].as_str().unwrap_or("");
        installer_url = asset["browser_download_url"].as_str().map(String::from);
        installer_sha256 = asset["digest"]
            .as_str()
            .and_then(|d| d.strip_prefix("sha256:"))
            .map(|h| h.to_ascii_lowercase());

        // When resolved via releases.atom / expanded_assets, native API `digest` is absent;
        // try verifying against the release's official SHA256SUMS-* file if present.
        if installer_sha256.is_none() && !asset_name.is_empty() {
            let sum_asset = release.assets.iter().find(|a| {
                let n = a["name"].as_str().unwrap_or("").to_ascii_lowercase();
                if !n.starts_with("sha256sums") {
                    return false;
                }
                match target {
                    AppReleaseTarget::Desktop => {
                        if cfg!(windows) {
                            n.contains("windows") || n == "sha256sums"
                        } else if cfg!(target_os = "macos") {
                            n.contains("macos") || n.contains("darwin") || n == "sha256sums"
                        } else {
                            n.contains("linux") || n == "sha256sums"
                        }
                    }
                    AppReleaseTarget::Android => n.contains("android") || n == "sha256sums",
                    AppReleaseTarget::Ios => n.contains("ios") || n == "sha256sums",
                }
            });
            if let Some(sum_url) = sum_asset.and_then(|a| a["browser_download_url"].as_str()) {
                if let Ok(resp) = client
                    .get(sum_url)
                    .timeout(Duration::from_secs(10))
                    .send()
                    .await
                {
                    if let Ok(resp) = resp.error_for_status() {
                        if let Ok(bytes) = read_response_capped(resp, 64 * 1024).await {
                            let text = String::from_utf8_lossy(&bytes);
                            installer_sha256 = parse_sha256sums_entry(&text, asset_name);
                        }
                    }
                }
            }
        }
    }

    Ok(AppUpdateStatus {
        current_version: current.to_string(),
        latest_version: latest,
        update_available,
        release_url: release.html_url.clone(),
        installer_url,
        installer_sha256,
        notes: release.body.clone().unwrap_or_default(),
    })
}

/// Check latest GitHub release for a specific platform target against `current_version`.
pub async fn check_app_update(
    target: AppReleaseTarget,
    current_version: &str,
) -> Result<AppUpdateStatus> {
    check_app_update_with_proxy(target, current_version, None).await
}

/// Check latest GitHub release using a non-pooled ephemeral HTTP client (safe for
/// short-lived per-call runtimes such as mobile FFI bridges).
pub async fn check_app_update_isolated(
    target: AppReleaseTarget,
    current_version: &str,
) -> Result<AppUpdateStatus> {
    let current = current_version
        .trim()
        .trim_start_matches(['v', 'V'])
        .to_string();
    let Some(repo) = APP_REPO else {
        return Ok(AppUpdateStatus {
            current_version: current.clone(),
            latest_version: current,
            update_available: false,
            release_url: None,
            installer_url: None,
            installer_sha256: None,
            notes: String::new(),
        });
    };
    let client = build_http_client_with_pool(None, false)?;
    check_app_update_with_client(&client, repo, target, &current).await
}

/// Check latest GitHub release for a specific platform target, retrying through
/// `fallback_proxy` (e.g. local Mihomo HTTP proxy) if direct GitHub access fails.
pub async fn check_app_update_with_proxy(
    target: AppReleaseTarget,
    current_version: &str,
    fallback_proxy: Option<&str>,
) -> Result<AppUpdateStatus> {
    let current = current_version
        .trim()
        .trim_start_matches(['v', 'V'])
        .to_string();
    let Some(repo) = APP_REPO else {
        return Ok(AppUpdateStatus {
            current_version: current.clone(),
            latest_version: current,
            update_available: false,
            release_url: None,
            installer_url: None,
            installer_sha256: None,
            notes: String::new(),
        });
    };
    let client = shared_http_client()?;
    let direct_err = match check_app_update_with_client(client, repo, target, &current).await {
        Ok(status) => return Ok(status),
        Err(err) => err,
    };
    if let Some(proxy) = fallback_proxy.map(str::trim).filter(|s| !s.is_empty()) {
        if let Ok(proxied) = build_http_client(Some(proxy)) {
            if let Ok(status) = check_app_update_with_client(&proxied, repo, target, &current).await
            {
                return Ok(status);
            }
        }
    }
    Err(direct_err)
}

/// Download the platform installer from an official HTTPS GitHub release URL,
/// verify its SHA-256 digest when available, and return the saved local path.
pub async fn download_app_installer(
    target: AppReleaseTarget,
    download_url: &str,
    expected_sha256: Option<&str>,
    dest_dir: &Path,
) -> Result<std::path::PathBuf> {
    download_app_installer_with_proxy(target, download_url, expected_sha256, dest_dir, None).await
}

fn is_trusted_app_release_host(host: &str) -> bool {
    let h = host.trim_end_matches('.').to_ascii_lowercase();
    matches!(
        h.as_str(),
        "github.com"
            | "objects.githubusercontent.com"
            | "release-assets.githubusercontent.com"
            | "github-releases.githubusercontent.com"
    )
}

/// Download the platform installer, retrying through `fallback_proxy` if direct access fails.
pub async fn download_app_installer_with_proxy(
    target: AppReleaseTarget,
    download_url: &str,
    expected_sha256: Option<&str>,
    dest_dir: &Path,
    fallback_proxy: Option<&str>,
) -> Result<std::path::PathBuf> {
    download_app_installer_with_progress(
        target,
        download_url,
        expected_sha256,
        dest_dir,
        fallback_proxy,
        None,
    )
    .await
}

/// Download the platform installer with optional 0..=100 progress callback,
/// retrying through `fallback_proxy` if direct access fails.
pub async fn download_app_installer_with_progress(
    target: AppReleaseTarget,
    download_url: &str,
    expected_sha256: Option<&str>,
    dest_dir: &Path,
    fallback_proxy: Option<&str>,
    on_progress: Option<std::sync::Arc<dyn Fn(u8) + Send + Sync>>,
) -> Result<std::path::PathBuf> {
    let parsed = reqwest::Url::parse(download_url).context("Invalid installer URL")?;
    if parsed.scheme() != "https" {
        bail!("App installer download must use HTTPS");
    }
    let Some(host) = parsed.host_str() else {
        bail!("App installer URL is missing host");
    };
    if !is_trusted_app_release_host(host) {
        bail!("Untrusted app installer host: {}", host);
    }
    let expected = expected_sha256
        .map(str::trim)
        .filter(|h| h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit()))
        .context("Refusing to download app installer without a verified SHA-256 checksum")?;
    let filename = parsed
        .path_segments()
        .and_then(|mut s| s.next_back())
        .filter(|n| !n.is_empty() && !n.contains("..") && target.allows_installer_filename(n))
        .context("Unrecognized app installer filename")?
        .to_string();

    let fetch_bytes = |client: Client,
                       url: String,
                       progress: Option<std::sync::Arc<dyn Fn(u8) + Send + Sync>>| async move {
        let resp = client
            .get(&url)
            .timeout(Duration::from_secs(180))
            .send()
            .await?
            .error_for_status()?;
        if let Some(final_host) = resp.url().host_str() {
            if !is_trusted_app_release_host(final_host) {
                bail!("App installer redirected to untrusted host: {}", final_host);
            }
        }
        read_response_capped_with_progress(resp, 250 * 1024 * 1024, progress.as_deref()).await
    };

    let shared = shared_http_client()?.clone();
    let bytes = match fetch_bytes(shared, download_url.to_string(), on_progress.clone()).await {
        Ok(b) => b,
        Err(direct_err) => {
            if let Some(proxy) = fallback_proxy.map(str::trim).filter(|s| !s.is_empty()) {
                if let Ok(proxied) = build_http_client(Some(proxy)) {
                    fetch_bytes(proxied, download_url.to_string(), on_progress).await?
                } else {
                    return Err(direct_err);
                }
            } else {
                return Err(direct_err);
            }
        }
    };

    let actual = hex::encode(Sha256::digest(&bytes));
    if actual != expected.to_ascii_lowercase() {
        bail!(
            "Installer SHA-256 mismatch (expected {}, got {})",
            expected,
            actual
        );
    }

    let dest = dest_dir.join(filename);
    let dest_clone = dest.clone();
    tokio::task::spawn_blocking(move || -> Result<()> {
        write_atomic(&dest_clone, &bytes, false)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&dest_clone, std::fs::Permissions::from_mode(0o755));
        }
        Ok(())
    })
    .await
    .context("Installer save task panicked")??;
    Ok(dest)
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
            &|n| n.starts_with("mihomo-windows-amd64-compatible-") && n.ends_with(".zip") && !is_go_legacy(n),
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
    let client = shared_http_client()?;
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
        .timeout(Duration::from_secs(15))
        .header("Accept", "application/vnd.github+json")
        .send()
        .await?
        .error_for_status()?
        .json::<Value>()
        .await?;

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
        let Ok(resp) = client
            .get(&ep)
            .timeout(Duration::from_secs(15))
            .header("Accept", "application/vnd.github+json")
            .send()
            .await
        else {
            continue;
        };
        let Ok(release) = resp.error_for_status() else {
            continue;
        };
        let Ok(json) = release.json::<Value>().await else {
            continue;
        };
        let Some(assets) = json["assets"].as_array() else {
            continue;
        };
        // 1. Check GitHub native asset digest (`sha256:...`)
        if let Some(asset) = assets
            .iter()
            .find(|a| a["name"].as_str() == Some(asset_name))
        {
            if let Some(digest) = asset["digest"].as_str() {
                if let Some(hash) = digest.strip_prefix("sha256:") {
                    if hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit()) {
                        return Ok(hash.to_ascii_lowercase());
                    }
                }
            }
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
                            for line in text.lines() {
                                let mut parts = line.split_whitespace();
                                if let (Some(hash), Some(file)) = (parts.next(), parts.next()) {
                                    let file_clean = file.trim_start_matches('*');
                                    if file_clean == asset_name
                                        && hash.len() == 64
                                        && hash.chars().all(|c| c.is_ascii_hexdigit())
                                    {
                                        return Ok(hash.to_ascii_lowercase());
                                    }
                                }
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

    let client = shared_http_client()?;
    let expected_sha256 = fetch_official_mihomo_sha256(client, &asset_name).await?;

    let resp = client
        .get(download_url)
        .timeout(Duration::from_secs(120))
        .send()
        .await?
        .error_for_status()?;
    let bytes = read_response_capped(resp, MAX_CORE_ARCHIVE_BYTES).await?;

    let actual_sha256 = hex::encode(Sha256::digest(&bytes));
    if actual_sha256 != expected_sha256 {
        bail!(
            "Mihomo archive SHA-256 mismatch (expected {}, got {})",
            expected_sha256,
            actual_sha256
        );
    }

    let dest = dest_binary.to_path_buf();
    let is_zip = asset_name.ends_with(".zip");
    tokio::task::spawn_blocking(move || -> Result<()> {
        if is_zip {
            let cursor = std::io::Cursor::new(bytes);
            let mut archive = zip::ZipArchive::new(cursor).context("Invalid Mihomo zip archive")?;
            for i in 0..archive.len() {
                let entry = archive.by_index(i)?;
                let name = entry.name().to_ascii_lowercase();
                if name.ends_with(".exe") || (!cfg!(windows) && !name.ends_with('/')) {
                    if entry.size() as usize > MAX_CORE_BINARY_BYTES {
                        bail!("Mihomo binary inside archive exceeds size limit");
                    }
                    let mut bin_bytes = Vec::with_capacity((entry.size() as usize).min(32 * 1024 * 1024));
                    entry
                        .take((MAX_CORE_BINARY_BYTES + 1) as u64)
                        .read_to_end(&mut bin_bytes)?;
                    if bin_bytes.len() > MAX_CORE_BINARY_BYTES {
                        bail!("Mihomo binary inside archive exceeds size limit");
                    }
                    write_atomic(&dest, &bin_bytes, true)?;
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        let _ = std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o755));
                    }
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
            write_atomic(&dest, &bin_bytes, true)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o755));
            }
            Ok(())
        }
    })
    .await
    .context("Core unpack task panicked")?
}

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

#[cfg(test)]
mod whats_new_tests {
    use super::*;

    fn make_release(tag: &str, draft: bool, prerelease: bool) -> GithubRelease {
        GithubRelease {
            tag_name: tag.into(),
            draft,
            prerelease,
            html_url: None,
            body: None,
            assets: Vec::new(),
        }
    }

    #[test]
    fn only_stable_published_tags_qualify_per_platform() {
        let mut r = make_release("v0.1.0", false, false);
        assert!(stable_release_for_target(&r, AppReleaseTarget::Desktop));
        assert!(!stable_release_for_target(&r, AppReleaseTarget::Android));
        r.draft = true;
        assert!(!stable_release_for_target(&r, AppReleaseTarget::Desktop));
        r.draft = false;
        r.prerelease = true;
        assert!(!stable_release_for_target(&r, AppReleaseTarget::Desktop));
        r.prerelease = false;

        for tag in ["v0.1.1-alpha", "desktop-v0.1.1-rc1", "nightly", "0.1", "v1.2.3.4", "android-v0.7.0", "ios-v0.1.0"] {
            r.tag_name = tag.into();
            assert!(
                !stable_release_for_target(&r, AppReleaseTarget::Desktop),
                "unexpected desktop match for {tag}"
            );
        }

        for tag in ["desktop-v0.2.0", "v0.1.0"] {
            r.tag_name = tag.into();
            assert!(stable_release_for_target(&r, AppReleaseTarget::Desktop));
        }

        r.tag_name = "android-v0.7.0".into();
        assert!(stable_release_for_target(&r, AppReleaseTarget::Android));
        assert!(!stable_release_for_target(&r, AppReleaseTarget::Desktop));
        assert!(!stable_release_for_target(&r, AppReleaseTarget::Ios));

        r.tag_name = "ios-v1.0.0".into();
        assert!(stable_release_for_target(&r, AppReleaseTarget::Ios));
        assert!(!stable_release_for_target(&r, AppReleaseTarget::Android));
    }

    #[test]
    fn release_selection_isolates_platforms() {
        let releases = vec![
            make_release("android-v0.8.0", false, false),
            make_release("desktop-v0.2.0", false, false),
            make_release("v0.1.0", false, false),
            make_release("android-v0.7.0", false, false),
            make_release("desktop-v0.3.0-beta.1", false, true),
        ];

        let (desktop_rel, desktop_ver) =
            select_latest_release_for_target(&releases, AppReleaseTarget::Desktop).unwrap();
        assert_eq!(desktop_rel.tag_name, "desktop-v0.2.0");
        assert_eq!(desktop_ver, "0.2.0");

        let (android_rel, android_ver) =
            select_latest_release_for_target(&releases, AppReleaseTarget::Android).unwrap();
        assert_eq!(android_rel.tag_name, "android-v0.8.0");
        assert_eq!(android_ver, "0.8.0");

        assert!(select_latest_release_for_target(&releases, AppReleaseTarget::Ios).is_none());
    }

    #[test]
    fn subjects_match_classic_with_newest_first() {
        let messages = [
            "first\nbody",
            "Merge branch main",
            "chore(release): bump version to 1.2.3",
            "chore: bump to 1.2.4",
            "Release Qzyrium-clash Blazing 0.1.0",
            " ",
            " last\r\nnotes",
        ]
        .map(String::from);
        assert_eq!(commit_notes(messages.to_vec(), true), ["last", "first"]);
        assert_eq!(commit_notes(messages.to_vec(), false), ["first", "last"]);
    }

    #[test]
    fn atom_and_expanded_assets_fallback_parses_all_platforms() {
        let atom = r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom">
  <entry>
    <link rel="alternate" type="text/html" href="https://github.com/MISQZY/Qzyrium-clash-Blazing/releases/tag/desktop-v0.3.0-beta.1"/>
  </entry>
  <entry>
    <link rel="alternate" type="text/html" href="https://github.com/MISQZY/Qzyrium-clash-Blazing/releases/tag/desktop-v0.2.1"/>
  </entry>
  <entry>
    <link rel="alternate" type="text/html" href="https://github.com/MISQZY/Qzyrium-clash-Blazing/releases/tag/android-v0.2.0"/>
  </entry>
  <entry>
    <link rel="alternate" type="text/html" href="https://github.com/MISQZY/Qzyrium-clash-Blazing/releases/tag/ios-v1.0.0"/>
  </entry>
  <entry>
    <link rel="alternate" type="text/html" href="https://github.com/MISQZY/Qzyrium-clash-Blazing/releases/tag/v0.1.0"/>
  </entry>
</feed>"#;
        let releases = parse_atom_releases(atom, "MISQZY/Qzyrium-clash-Blazing");
        let (d_rel, d_ver) =
            select_latest_release_for_target(&releases, AppReleaseTarget::Desktop).unwrap();
        assert_eq!(d_rel.tag_name, "desktop-v0.2.1");
        assert_eq!(d_ver, "0.2.1");
        let (a_rel, a_ver) =
            select_latest_release_for_target(&releases, AppReleaseTarget::Android).unwrap();
        assert_eq!(a_rel.tag_name, "android-v0.2.0");
        assert_eq!(a_ver, "0.2.0");
        let (i_rel, i_ver) =
            select_latest_release_for_target(&releases, AppReleaseTarget::Ios).unwrap();
        assert_eq!(i_rel.tag_name, "ios-v1.0.0");
        assert_eq!(i_ver, "1.0.0");

        let html = r#"
          <a href="/MISQZY/Qzyrium-clash-Blazing/releases/download/desktop-v0.2.1/Qzyrium-clash-Blazing_0.2.1_x64.exe">portable</a>
          <a href="/MISQZY/Qzyrium-clash-Blazing/releases/download/desktop-v0.2.1/Qzyrium-clash-Blazing_0.2.1_x64_setup.exe">setup</a>
          <a href="/MISQZY/Qzyrium-clash-Blazing/releases/download/desktop-v0.2.1/SHA256SUMS-windows">sums</a>
        "#;
        let assets = parse_expanded_assets(html, "MISQZY/Qzyrium-clash-Blazing", "desktop-v0.2.1");
        assert_eq!(assets.len(), 3);
        #[cfg(windows)]
        {
            let setup = AppReleaseTarget::Desktop
                .pick_installer_asset_with_options(&assets, false, &[])
                .unwrap();
            assert_eq!(
                setup["name"].as_str(),
                Some("Qzyrium-clash-Blazing_0.2.1_x64_setup.exe")
            );
            let portable = AppReleaseTarget::Desktop
                .pick_installer_asset_with_options(&assets, true, &[])
                .unwrap();
            assert_eq!(
                portable["name"].as_str(),
                Some("Qzyrium-clash-Blazing_0.2.1_x64.exe")
            );
        }

        let android_assets = vec![
            serde_json::json!({"name": "Qzyrium-clash-Blazing_0.2.0_android_arm64-v8a.apk"}),
            serde_json::json!({"name": "Qzyrium-clash-Blazing_0.2.0_android_universal.apk"}),
            serde_json::json!({"name": "Qzyrium-clash-Blazing_0.2.0_android_x86_64.apk"}),
        ];
        assert_eq!(
            AppReleaseTarget::Android
                .pick_installer_asset_with_options(&android_assets, false, &[])
                .unwrap()["name"],
            "Qzyrium-clash-Blazing_0.2.0_android_universal.apk"
        );
        assert_eq!(
            AppReleaseTarget::Android
                .pick_installer_asset_with_options(&android_assets, false, &["x86_64"])
                .unwrap()["name"],
            "Qzyrium-clash-Blazing_0.2.0_android_x86_64.apk"
        );
        let legacy_android_assets = vec![
            serde_json::json!({"name": "Qzyrium-clash-0.1.0-android-tv-universal.apk"}),
        ];
        assert_eq!(
            AppReleaseTarget::Android
                .pick_installer_asset_with_options(&legacy_android_assets, false, &[])
                .unwrap()["name"],
            "Qzyrium-clash-0.1.0-android-tv-universal.apk"
        );

        let sums = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  Qzyrium-clash-Blazing_0.2.1_x64_setup.exe\n";
        assert_eq!(
            parse_sha256sums_entry(sums, "Qzyrium-clash-Blazing_0.2.1_x64_setup.exe").as_deref(),
            Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
        );
    }
}
