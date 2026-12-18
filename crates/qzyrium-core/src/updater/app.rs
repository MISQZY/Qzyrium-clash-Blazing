use super::http::{
    build_http_client, build_http_client_with_pool, github_json, read_response_capped,
    read_response_capped_with_progress, shared_http_client,
};
use super::types::{
    compare_semver, select_latest_release_for_target, stable_release_for_target, AppReleaseTarget,
    AppUpdateStatus, GithubRelease, APP_REPO,
};
use crate::atomic::write_atomic;
use anyhow::{bail, Context, Result};
use reqwest::Client;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

pub(super) fn parse_atom_releases(xml: &str, repo: &str) -> Vec<GithubRelease> {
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

pub(super) fn parse_expanded_assets(html: &str, repo: &str, tag: &str) -> Vec<Value> {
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

pub(super) fn parse_sha256sums_entry(text: &str, asset_name: &str) -> Option<String> {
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
            if let Ok(status) =
                check_app_update_with_client(&proxied, repo, target, &current).await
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
