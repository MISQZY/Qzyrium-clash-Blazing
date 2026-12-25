use super::CoreSourceSpec;
use anyhow::{bail, Result};
use serde_json::Value;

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

/// Canonical supported VPN core channel variants (all Mihomo/Clash.Meta API-compatible).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CoreChannel {
    Stable,
    Alpha,
    Prizrak,
    Custom,
    Local,
}

impl CoreChannel {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Stable => "stable",
            Self::Alpha => "alpha",
            Self::Prizrak => "prizrak",
            Self::Custom => "custom",
            Self::Local => "local",
        }
    }

    pub const fn disk_dir_name(self) -> &'static str {
        match self {
            Self::Stable => "release",
            Self::Alpha => "alpha",
            Self::Prizrak => "prizrak",
            Self::Custom => "custom",
            Self::Local => "local",
        }
    }

    pub const fn supports_remote_updates(self) -> bool {
        !matches!(self, Self::Local)
    }

    pub fn parse_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "alpha" => Self::Alpha,
            "prizrak" => Self::Prizrak,
            "custom" => Self::Custom,
            "local" => Self::Local,
            _ => Self::Stable,
        }
    }
}

/// Normalize a raw core channel string into one of the canonical channel IDs
/// (`"stable"`, `"alpha"`, `"prizrak"`, `"custom"`, or `"local"`).
pub fn normalize_core_channel(raw: &str) -> &'static str {
    CoreChannel::parse_lossy(raw).as_str()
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
    let exts: &[&str] = if target_os == "windows" {
        &[".zip"]
    } else {
        &[".gz", ".zip"]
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

    for &ext in exts {
        let matches_ext =
            |nl: &str| nl.ends_with(ext) && (ext != ".gz" || !nl.ends_with(".tar.gz"));
        // For x86_64 desktop builds, prefer universal `-v1-` -> `-compatible-` -> generic non-v2/v3/compressed
        // (avoiding AVX2 v3 SIGILL, UPX `-compressed-`, and legacy `-go1xx` builds).
        if target_arch == "x86_64" && matches!(target_os, "windows" | "linux" | "macos") {
            let p_v1 = format!("{arch_prefix}v1-");
            let p_compat = format!("{arch_prefix}compatible-");
            for needle in [&p_v1, &p_compat] {
                if let Some(a) = find_asset(&|nl| {
                    nl.starts_with(needle)
                        && matches_ext(nl)
                        && !is_go_legacy(nl)
                        && !is_compressed(nl)
                }) {
                    return Some(a);
                }
            }
        }

        if let Some(found) = find_asset(&|nl| {
            nl.starts_with(&arch_prefix)
                && matches_ext(nl)
                && !nl.contains("-v2-")
                && !nl.contains("-v3-")
                && !is_go_legacy(nl)
                && !is_compressed(nl)
        })
        .or_else(|| {
            find_asset(&|nl| {
                nl.starts_with(&arch_prefix)
                    && matches_ext(nl)
                    && !nl.contains("-v2-")
                    && !nl.contains("-v3-")
                    && !is_go_legacy(nl)
            })
        })
        .or_else(|| find_asset(&|nl| nl.starts_with(&arch_prefix) && matches_ext(nl)))
        {
            return Some(found);
        }
    }
    None
}

pub(super) fn pick_core_asset<'a>(assets: &'a [Value], asset_prefix: &str) -> Option<&'a Value> {
    pick_core_asset_for_target(
        assets,
        asset_prefix,
        std::env::consts::OS,
        std::env::consts::ARCH,
    )
}

pub(super) fn release_api_endpoint(source: &CoreSourceSpec) -> String {
    match source.tag.as_deref() {
        Some(tag) if !tag.is_empty() => format!(
            "https://api.github.com/repos/{}/releases/tags/{}",
            source.repo,
            urlencoding::encode(tag)
        ),
        _ => format!(
            "https://api.github.com/repos/{}/releases/latest",
            source.repo
        ),
    }
}

pub(super) fn is_official_repo_download_url(raw: &str, repo: &str) -> bool {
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

pub(super) fn extract_installed_version_token(installed: &str) -> Option<String> {
    let trimmed = installed.trim();
    if matches!(trimmed, "" | "unknown" | "not installed") {
        return None;
    }
    let mut fallback: Option<String> = None;
    for tok in trimmed.split_whitespace() {
        let lower = tok.to_ascii_lowercase();
        let is_prefixed_ver = (lower.starts_with('v')
            && lower.as_bytes().get(1).is_some_and(|b| b.is_ascii_digit()))
            || lower.starts_with("alpha-")
            || lower.starts_with("beta-");
        if is_prefixed_ver {
            let norm = tok.trim_start_matches(['v', 'V']);
            if !norm.is_empty() {
                return Some(norm.to_string());
            }
        } else if fallback.is_none()
            && lower.as_bytes().first().is_some_and(|b| b.is_ascii_digit())
            && lower.contains('.')
        {
            fallback = Some(tok.to_string());
        }
    }
    fallback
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

        let custom = resolve_core_source(
            "custom",
            Some("legiz-ru/Prizrak-Core"),
            None,
            Some("v1.19.35-r1"),
        )
        .unwrap();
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
        let linux =
            pick_core_asset_for_target(&prizrak_assets, "prizrak-core", "linux", "x86_64").unwrap();
        assert_eq!(
            linux["name"].as_str(),
            Some("prizrak-core-linux-amd64-v1-v1.19.35-r1.gz")
        );
        // Unsupported arch must return None instead of silently falling back to linux-amd64
        assert!(
            pick_core_asset_for_target(&prizrak_assets, "prizrak-core", "linux", "riscv64")
                .is_none()
        );

        // Non-compressed assets must be preferred over UPX -compressed- assets
        let kroha_assets = vec![
            json!({"name": "prizrak-kroha-linux-amd64-compressed-v1.19.35-r1.gz"}),
            json!({"name": "prizrak-kroha-linux-amd64-v1.19.35-r1.gz"}),
        ];
        let kroha =
            pick_core_asset_for_target(&kroha_assets, "prizrak-kroha", "linux", "x86_64").unwrap();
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
}
