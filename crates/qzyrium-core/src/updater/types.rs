use serde_json::Value;

/// Remote GitHub repository for application updates.
pub(super) const APP_REPO: Option<&str> = Some("MISQZY/Qzyrium-clash-Blazing");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppReleaseTarget {
    /// Desktop releases (`desktop-vX.Y.Z` plus legacy bare `vX.Y.Z` tags).
    Desktop,
    /// Android & Android TV releases (`android-vX.Y.Z`).
    Android,
}

impl AppReleaseTarget {
    pub fn parse_stable_version(self, tag: &str) -> Option<&str> {
        let trimmed = tag.trim();
        let ver = match self {
            Self::Desktop => strip_ascii_prefix(trimmed, "desktop-v")
                .or_else(|| strip_ascii_prefix(trimmed, "v")),
            Self::Android => strip_ascii_prefix(trimmed, "android-v"),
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
        }
    }

    pub fn allows_installer_filename(self, name: &str) -> bool {
        let lower = name.to_ascii_lowercase();
        match self {
            Self::Desktop => {
                lower.ends_with(".exe") || lower.ends_with(".appimage") || lower.ends_with(".dmg")
            }
            Self::Android => lower.ends_with(".apk"),
        }
    }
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

impl AppUpdateStatus {
    pub fn up_to_date(current: impl Into<String>) -> Self {
        let current = current.into();
        Self {
            latest_version: current.clone(),
            current_version: current,
            update_available: false,
            release_url: None,
            installer_url: None,
            installer_sha256: None,
            notes: String::new(),
        }
    }
}

#[derive(Clone, serde::Deserialize)]
pub(super) struct GithubRelease {
    pub tag_name: String,
    pub draft: bool,
    pub prerelease: bool,
    pub html_url: Option<String>,
    pub body: Option<String>,
    #[serde(default)]
    pub assets: Vec<Value>,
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

fn is_stable_semver(version: &str) -> bool {
    let mut parts = version.split('.');
    (0..3).all(|_| {
        parts.next().is_some_and(|p| {
            !p.is_empty() && p.bytes().all(|c| c.is_ascii_digit()) && p.parse::<u32>().is_ok()
        })
    }) && parts.next().is_none()
}

pub(super) fn stable_release_for_target(release: &GithubRelease, target: AppReleaseTarget) -> bool {
    !release.draft
        && !release.prerelease
        && target.parse_stable_version(&release.tag_name).is_some()
}

pub(super) fn select_latest_release_for_target(
    releases: &[GithubRelease],
    target: AppReleaseTarget,
) -> Option<(&GithubRelease, &str)> {
    releases
        .iter()
        .filter(|r| stable_release_for_target(r, target))
        .filter_map(|r| target.parse_stable_version(&r.tag_name).map(|v| (r, v)))
        .max_by(|(_, va), (_, vb)| compare_semver(va, vb))
}

pub(super) fn compare_semver(a: &str, b: &str) -> std::cmp::Ordering {
    fn parse(s: &str) -> ((u32, u32, u32), Option<&str>) {
        let trimmed = s.trim().trim_start_matches(['v', 'V']);
        let (core, pre) = match trimmed.split_once('-') {
            Some((c, p)) => (c, Some(p.split('+').next().unwrap_or(p))),
            None => (trimmed.split('+').next().unwrap_or(trimmed), None),
        };
        let mut parts = core.split('.');
        let maj = parts.next().and_then(|x| x.parse().ok()).unwrap_or(0);
        let min = parts.next().and_then(|x| x.parse().ok()).unwrap_or(0);
        let pat = parts.next().and_then(|x| x.parse().ok()).unwrap_or(0);
        ((maj, min, pat), pre)
    }
    let (core_a, pre_a) = parse(a);
    let (core_b, pre_b) = parse(b);
    match core_a.cmp(&core_b) {
        std::cmp::Ordering::Equal => match (pre_a, pre_b) {
            (None, None) => std::cmp::Ordering::Equal,
            // Per SemVer 2.0: a release version has higher precedence than a prerelease.
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (Some(_), None) => std::cmp::Ordering::Less,
            (Some(pa), Some(pb)) => {
                let mut ia = pa.split('.');
                let mut ib = pb.split('.');
                loop {
                    match (ia.next(), ib.next()) {
                        (None, None) => break std::cmp::Ordering::Equal,
                        (None, Some(_)) => break std::cmp::Ordering::Less,
                        (Some(_), None) => break std::cmp::Ordering::Greater,
                        (Some(xa), Some(xb)) => {
                            let ord = match (xa.parse::<u64>(), xb.parse::<u64>()) {
                                (Ok(na), Ok(nb)) => na.cmp(&nb),
                                (Ok(_), Err(_)) => std::cmp::Ordering::Less,
                                (Err(_), Ok(_)) => std::cmp::Ordering::Greater,
                                (Err(_), Err(_)) => xa.cmp(xb),
                            };
                            if ord != std::cmp::Ordering::Equal {
                                break ord;
                            }
                        }
                    }
                }
            }
        },
        other => other,
    }
}

pub(super) fn extract_github_asset_sha256(asset: &Value) -> Option<String> {
    asset["digest"]
        .as_str()
        .and_then(|d| d.strip_prefix("sha256:"))
        .filter(|h| crate::atomic::is_valid_sha256_hex(h))
        .map(|h| h.to_ascii_lowercase())
}

pub(super) fn parse_sha256sums_entry(text: &str, asset_name: &str) -> Option<String> {
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        if let (Some(hash), Some(file)) = (parts.next(), parts.next()) {
            let clean = file.trim_start_matches('*').trim_start_matches("./");
            if clean.eq_ignore_ascii_case(asset_name) && crate::atomic::is_valid_sha256_hex(hash) {
                return Some(hash.to_ascii_lowercase());
            }
        }
    }
    None
}

#[cfg(test)]
mod semver_tests {
    use super::compare_semver;
    use std::cmp::Ordering;

    #[test]
    fn compare_semver_respects_prerelease_precedence() {
        assert_eq!(compare_semver("0.4.0", "0.4.0-beta.1"), Ordering::Greater);
        assert_eq!(compare_semver("0.4.0-beta.1", "0.4.0"), Ordering::Less);
        assert_eq!(
            compare_semver("0.4.0-beta.2", "0.4.0-beta.10"),
            Ordering::Less
        );
        assert_eq!(
            compare_semver("0.4.0-alpha.1", "0.4.0-beta.1"),
            Ordering::Less
        );
        assert_eq!(compare_semver("0.5.0", "0.4.9"), Ordering::Greater);
    }
}
