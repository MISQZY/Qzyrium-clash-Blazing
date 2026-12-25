use super::types::{
    parse_sha256sums_entry, stable_release_for_target, AppReleaseTarget, GithubRelease,
};
use crate::net::{read_response_capped, validate_external_url, SecurityPolicyError};
use anyhow::Result;
use reqwest::{Client, Url};
use std::time::Duration;

pub(super) async fn github_json<T: serde::de::DeserializeOwned>(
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

pub(super) async fn fetch_stable_releases(
    client: &Client,
    repo: &str,
    target: AppReleaseTarget,
    timeout: Duration,
    mut should_stop: impl FnMut(&[GithubRelease]) -> bool,
) -> Result<Vec<GithubRelease>> {
    let mut matching = Vec::new();
    for page in 1..=5 {
        let batch: Vec<GithubRelease> = github_json(
            client,
            format!("https://api.github.com/repos/{repo}/releases?per_page=100&page={page}"),
            timeout,
        )
        .await?;
        let last = batch.len() < 100;
        matching.extend(
            batch
                .into_iter()
                .filter(|r| stable_release_for_target(r, target)),
        );
        if last || should_stop(&matching) {
            break;
        }
    }
    Ok(matching)
}

pub(super) fn lookup_sha256_in_sums_bytes(bytes: &[u8], asset_name: &str) -> Option<String> {
    let text = String::from_utf8_lossy(bytes);
    parse_sha256sums_entry(&text, asset_name)
}

fn validate_mirror_https_url(raw: &str, label: &str) -> Result<()> {
    let parsed =
        Url::parse(raw).map_err(|_| SecurityPolicyError::new(format!("Invalid {label} URL")))?;
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(SecurityPolicyError::new(format!(
            "{label} URL must not contain embedded credentials"
        ))
        .into());
    }
    validate_external_url(&parsed, false)?;
    Ok(())
}

/// Apply an optional HTTPS mirror prefix or `{url}` template to `url`, rejecting
/// insecure or SSRF mirror targets via [`validate_external_url`].
pub fn try_apply_mirror(url: &str, mirror: &str) -> Result<String> {
    if mirror.chars().any(|c| c.is_control()) {
        return Err(SecurityPolicyError::new("Mirror URL contains control characters").into());
    }
    let m = mirror.trim();
    if m.is_empty() {
        return Ok(url.to_string());
    }
    let candidate = if m.contains("{url}") {
        if !m
            .get(..8)
            .is_some_and(|p| p.eq_ignore_ascii_case("https://"))
        {
            return Err(SecurityPolicyError::new("Mirror URL must use https").into());
        }
        let encoded = urlencoding::encode(url);
        m.replace("{url}", encoded.as_ref())
    } else {
        let base = m.trim_end_matches('/');
        validate_mirror_https_url(base, "mirror")?;
        format!("{base}/{url}")
    };
    validate_mirror_https_url(&candidate, "mirrored")?;
    Ok(candidate)
}

pub fn apply_mirror(url: &str, mirror: &str) -> String {
    try_apply_mirror(url, mirror).unwrap_or_else(|_| url.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::is_security_policy_error;

    #[test]
    fn apply_mirror_handles_prefix_and_percent_encoded_template_and_rejects_ssrf() {
        let target =
            "https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest/country.mmdb";

        // Empty / whitespace mirror leaves URL untouched
        assert_eq!(try_apply_mirror(target, "").unwrap(), target);
        assert_eq!(apply_mirror(target, "   "), target);

        // Prefix mirror (with and without trailing slash)
        let expected_prefix = format!("https://ghproxy.net/{target}");
        assert_eq!(
            try_apply_mirror(target, "https://ghproxy.net/").unwrap(),
            expected_prefix
        );
        assert_eq!(apply_mirror(target, "https://ghproxy.net"), expected_prefix);

        // `{url}` template mirror percent-encodes target URL
        let templated = try_apply_mirror(target, "https://mirror.example/?url={url}").unwrap();
        assert_eq!(
            templated,
            format!(
                "https://mirror.example/?url={}",
                urlencoding::encode(target)
            )
        );
        assert_eq!(
            apply_mirror(target, "https://mirror.example/?url={url}"),
            templated
        );

        // SSRF / insecure mirrors are rejected with SecurityPolicyError
        for bad in [
            "http://ghproxy.net/",
            "http://mirror.example/?url={url}",
            "ftp://mirror.example/",
            "https://127.0.0.1/",
            "https://127.0.0.1:8443/?url={url}",
            "https://localhost/",
            "https://localhost./",
            "https://sub.localhost/?url={url}",
            "https://10.0.0.1/",
            "https://192.168.1.1/",
            "https://169.254.169.254/",
            "https://[::1]/",
            "https://[::1]/?url={url}",
            "https://user:pass@mirror.example/",
            "https://user:pass@mirror.example/?url={url}",
            "https://",
            "https://mirror.example/\r\n",
        ] {
            let err = try_apply_mirror(target, bad).unwrap_err();
            assert!(
                is_security_policy_error(&err),
                "expected SecurityPolicyError for mirror '{bad}', got: {err:#}"
            );
            // Non-fallible wrapper refuses unsafe mirror and falls back to original URL
            assert_eq!(
                apply_mirror(target, bad),
                target,
                "unsafe mirror '{bad}' must never be applied"
            );
        }
    }
}
