use super::http::{fetch_stable_releases, lookup_sha256_in_sums_bytes};
use super::types::{
    compare_semver, extract_github_asset_sha256, select_latest_release_for_target,
    AppReleaseTarget, AppUpdateStatus, GithubRelease, APP_REPO,
};
use crate::atomic::is_valid_sha256_hex;
use crate::net::{
    build_client, fetch_external_safe, read_response_capped,
    shared_client, validate_external_url, with_proxy_fallback, HttpClientOpts, SafeFetchOpts,
    SecurityPolicyError, APP_USER_AGENT,
};
use anyhow::{bail, Context, Result};
use reqwest::header::HeaderMap;
use reqwest::Client;
use serde_json::Value;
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

async fn fetch_releases_via_api(
    client: &Client,
    repo: &str,
    target: AppReleaseTarget,
) -> Result<Vec<GithubRelease>> {
    fetch_stable_releases(client, repo, target, Duration::from_secs(12), |matching| {
        !matching.is_empty()
    })
    .await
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
    let mut release = best.clone();
    release.assets.clear();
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
    preferred_abis: &[&str],
    proxy_url: Option<&str>,
) -> Result<AppUpdateStatus> {
    let selected = match fetch_releases_via_api(client, repo, target).await {
        Ok(matching) => select_latest_release_for_target(&matching, target)
            .map(|(r, v)| (r.clone(), v.to_string())),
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
        return Ok(AppUpdateStatus::up_to_date(current));
    };

    let update_available = compare_semver(&latest, current) == std::cmp::Ordering::Greater;

    let mut installer_url = None;
    let mut installer_sha256 = None;
    let prefer_portable =
        cfg!(windows) && std::env::args_os().skip(1).any(|a| a == "--portable");
    if let Some(asset) =
        target.pick_installer_asset_with_options(&release.assets, prefer_portable, preferred_abis)
    {
        let asset_name = asset["name"].as_str().unwrap_or("");
        installer_url = asset["browser_download_url"].as_str().map(String::from);
        installer_sha256 = extract_github_asset_sha256(asset);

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
                if let Ok(parsed_sum_url) = reqwest::Url::parse(sum_url) {
                    if validate_app_installer_url(&parsed_sum_url).is_ok() {
                        if let Ok(resp) = fetch_external_safe(
                            &parsed_sum_url,
                            SafeFetchOpts {
                                allow_http: false,
                                max_redirects: 5,
                                timeout: Duration::from_secs(10),
                                proxy_url,
                                user_agent: Some(APP_USER_AGENT),
                            },
                            validate_app_installer_url,
                            |_| HeaderMap::new(),
                        )
                        .await
                        {
                            if let Ok(resp) = resp.error_for_status() {
                                if let Ok(bytes) = read_response_capped(resp, 64 * 1024).await {
                                    installer_sha256 =
                                        lookup_sha256_in_sums_bytes(&bytes, asset_name);
                                }
                            }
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

async fn check_app_update_inner(
    target: AppReleaseTarget,
    current_version: &str,
    preferred_abis: &[String],
    fallback_proxy: Option<&str>,
    allow_idle_pool: bool,
) -> Result<AppUpdateStatus> {
    let current = current_version
        .trim()
        .trim_start_matches(['v', 'V'])
        .to_string();
    let Some(repo) = APP_REPO else {
        return Ok(AppUpdateStatus::up_to_date(current));
    };
    let abis: Vec<&str> = preferred_abis.iter().map(String::as_str).collect();
    with_proxy_fallback(fallback_proxy, |proxy| {
        let current = current.clone();
        let abis = abis.clone();
        async move {
            let client = if allow_idle_pool && proxy.is_none() {
                shared_client()?.clone()
            } else {
                build_client(HttpClientOpts {
                    proxy_url: proxy.as_deref(),
                    allow_idle_pool,
                    ..Default::default()
                })?
            };
            check_app_update_with_client(
                &client,
                repo,
                target,
                &current,
                &abis,
                proxy.as_deref(),
            )
            .await
        }
    })
    .await
}

/// Check latest GitHub release using a non-pooled ephemeral HTTP client with preferred ABIs
/// and optional proxy fallback (designed for mobile FFI callers).
pub async fn check_app_update_isolated_with_options(
    target: AppReleaseTarget,
    current_version: &str,
    preferred_abis: &[String],
    fallback_proxy: Option<&str>,
) -> Result<AppUpdateStatus> {
    check_app_update_inner(target, current_version, preferred_abis, fallback_proxy, false).await
}

/// Check latest GitHub release for a specific platform target, retrying through
/// `fallback_proxy` (e.g. local Mihomo HTTP proxy) if direct GitHub access fails.
pub async fn check_app_update_with_proxy(
    target: AppReleaseTarget,
    current_version: &str,
    fallback_proxy: Option<&str>,
) -> Result<AppUpdateStatus> {
    check_app_update_with_options(target, current_version, &[], fallback_proxy).await
}

/// Check latest GitHub release with preferred ABI selection and optional proxy fallback.
pub async fn check_app_update_with_options(
    target: AppReleaseTarget,
    current_version: &str,
    preferred_abis: &[String],
    fallback_proxy: Option<&str>,
) -> Result<AppUpdateStatus> {
    check_app_update_inner(target, current_version, preferred_abis, fallback_proxy, true).await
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

fn validate_app_installer_url(url: &reqwest::Url) -> Result<()> {
    validate_external_url(url, false)?;
    let Some(host) = url.host_str() else {
        return Err(SecurityPolicyError::new("App installer URL is missing host").into());
    };
    if !is_trusted_app_release_host(host) {
        return Err(
            SecurityPolicyError::new(format!("Untrusted app installer host: {}", host)).into(),
        );
    }
    Ok(())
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
    validate_app_installer_url(&parsed)?;
    let expected = expected_sha256
        .map(str::trim)
        .filter(|h| is_valid_sha256_hex(h))
        .context("Refusing to download app installer without a verified SHA-256 checksum")?;
    let filename = parsed
        .path_segments()
        .and_then(|mut s| s.next_back())
        .filter(|n| {
            !n.is_empty()
                && !n.contains("..")
                && !n.contains(['\\', '/', ':'])
                && !n.chars().any(char::is_control)
                && !crate::atomic::is_windows_reserved_name(n)
                && target.allows_installer_filename(n)
        })
        .context("Unrecognized app installer filename")?
        .to_string();

    let dest = dest_dir.join(filename);
    let dest_dir_owned = dest_dir.to_path_buf();
    let expected_owned = expected.to_string();
    let tmp_path = with_proxy_fallback(fallback_proxy, |proxy| {
        let url = parsed.clone();
        let progress = on_progress.clone();
        let dir = dest_dir_owned.clone();
        let exp = expected_owned.clone();
        async move {
            let mut resp = fetch_external_safe(
                &url,
                SafeFetchOpts {
                    allow_http: false,
                    max_redirects: 8,
                    timeout: Duration::from_secs(180),
                    proxy_url: proxy.as_deref(),
                    user_agent: Some(APP_USER_AGENT),
                },
                validate_app_installer_url,
                |_| HeaderMap::new(),
            )
            .await?
            .error_for_status()?;
            const MAX_INSTALLER_BYTES: u64 = 250 * 1024 * 1024;
            let total = resp.content_length();
            if let Some(cl) = total {
                if cl > MAX_INSTALLER_BYTES {
                    bail!("Installer exceeds 250 MiB size limit");
                }
            }
            tokio::fs::create_dir_all(&dir).await?;
            let dir_for_tmp = dir.clone();
            let tmp = tokio::task::spawn_blocking(move || tempfile::NamedTempFile::new_in(&dir_for_tmp))
                .await
                .context("Installer staging task panicked")??;
            let mut file = tokio::fs::File::from_std(tmp.as_file().try_clone()?);
            let mut hasher = ring::digest::Context::new(&ring::digest::SHA256);
            let mut written: u64 = 0;
            let mut last_pct: u8 = u8::MAX;
            while let Some(chunk) = resp.chunk().await? {
                written = written.saturating_add(chunk.len() as u64);
                if written > MAX_INSTALLER_BYTES {
                    bail!("Installer exceeds 250 MiB size limit");
                }
                hasher.update(&chunk);
                tokio::io::AsyncWriteExt::write_all(&mut file, &chunk).await?;
                if let (Some(ref cb), Some(t)) = (&progress, total) {
                    if t > 0 {
                        let pct = ((written as u128 * 100) / t as u128).min(100) as u8;
                        if pct != last_pct {
                            last_pct = pct;
                            cb(pct);
                        }
                    }
                }
            }
            let actual = hex::encode(hasher.finish().as_ref());
            if !actual.eq_ignore_ascii_case(&exp) {
                bail!("Installer SHA-256 mismatch (expected {exp}, got {actual})");
            }
            file.sync_all().await?;
            drop(file);
            Ok::<_, anyhow::Error>(tmp)
        }
    })
    .await?;

    let dest_clone = dest.clone();
    tokio::task::spawn_blocking(move || -> Result<()> {
        #[cfg(unix)]
        {
            let is_appimage = dest_clone
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("appimage"));
            if is_appimage {
                use std::os::unix::fs::PermissionsExt;
                tmp_path
                    .as_file()
                    .set_permissions(std::fs::Permissions::from_mode(0o755))
                    .with_context(|| format!("Failed to chmod {}", dest_clone.display()))?;
            }
        }
        crate::atomic::persist_with_retry(tmp_path, &dest_clone)
    })
    .await
    .context("Installer save task panicked")??;
    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::is_security_policy_error;

    #[test]
    fn validate_app_installer_url_returns_security_policy_error_for_untrusted_hosts() {
        for ok in [
            "https://github.com/org/repo/releases/download/v1.0.0/setup.exe",
            "https://objects.githubusercontent.com/some/asset",
            "https://release-assets.githubusercontent.com/some/asset",
            "https://github-releases.githubusercontent.com/some/asset",
        ] {
            let u = reqwest::Url::parse(ok).unwrap();
            assert!(validate_app_installer_url(&u).is_ok(), "expected {ok} to pass");
        }
        for bad in [
            "http://github.com/org/repo/releases/download/v1.0.0/setup.exe",
            "https://evil.example.com/setup.exe",
            "https://github.com.evil.example/setup.exe",
            "https://127.0.0.1/setup.exe",
        ] {
            let u = reqwest::Url::parse(bad).unwrap();
            let err = validate_app_installer_url(&u).unwrap_err();
            assert!(
                is_security_policy_error(&err),
                "expected SecurityPolicyError for {bad}, got {err:#}"
            );
        }
    }
}
