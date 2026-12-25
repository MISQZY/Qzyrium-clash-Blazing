use crate::atomic::is_safe_identifier;
use crate::models::ServiceCheckTarget;
use anyhow::{bail, Result};
use reqwest::Url;
use std::collections::HashSet;

pub const MAX_SERVICE_CHECK_TARGETS: usize = 32;

pub fn remnawave_geocheck_targets() -> Vec<ServiceCheckTarget> {
    vec![
        ServiceCheckTarget::regional(
            "netflix",
            "Netflix",
            "https://www.netflix.com/title/70143836",
            "200",
        ),
        ServiceCheckTarget::regional(
            "youtube-premium",
            "YouTube Premium",
            "https://www.youtube.com/premium",
            "200",
        ),
        ServiceCheckTarget::regional(
            "chatgpt",
            "ChatGPT",
            "https://api.openai.com/compliance/cookie_requirements",
            "200",
        ),
        ServiceCheckTarget::regional(
            "gemini",
            "Google Gemini",
            "https://gemini.google.com/",
            "200-399",
        ),
        ServiceCheckTarget::regional("claude", "Claude", "https://claude.ai/login", "200-399"),
        ServiceCheckTarget::regional(
            "google-search",
            "Google Search",
            "https://www.google.com/search?q=google",
            "200",
        ),
        ServiceCheckTarget::regional("tiktok", "TikTok", "https://www.tiktok.com/", "200-399"),
        ServiceCheckTarget::regional("spotify", "Spotify", "https://open.spotify.com/", "200-399"),
        ServiceCheckTarget::regional(
            "disney",
            "Disney+",
            "https://www.disneyplus.com/",
            "200-399",
        ),
        ServiceCheckTarget::http(
            "telegram",
            "Telegram",
            "https://web.telegram.org/",
            "200-399",
        ),
    ]
}

pub fn default_service_check_targets() -> Vec<ServiceCheckTarget> {
    vec![
        ServiceCheckTarget::http(
            "cloudflare",
            "Cloudflare",
            "https://cp.cloudflare.com/generate_204",
            "204",
        ),
        ServiceCheckTarget::http("aws", "AWS", "https://aws.amazon.com/", "200-399"),
        ServiceCheckTarget::http(
            "discord",
            "Discord",
            "https://discord.com/api/v10/gateway",
            "200",
        ),
        ServiceCheckTarget::http("youtube", "YouTube", "https://www.youtube.com/", "200-399"),
        ServiceCheckTarget::http(
            "google",
            "Google",
            "https://www.gstatic.com/generate_204",
            "204",
        ),
        ServiceCheckTarget::http("github", "GitHub", "https://github.com/", "200"),
        ServiceCheckTarget::http(
            "telegram",
            "Telegram",
            "https://web.telegram.org/",
            "200-399",
        ),
    ]
}

fn parse_status_ranges(expected: &str) -> Option<Vec<(u16, u16)>> {
    let trimmed = expected.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut ranges = Vec::new();
    for part in trimmed.split(['/', ',']) {
        let p = part.trim();
        let (lo, hi) = if let Some((a, b)) = p.split_once('-') {
            (a.trim().parse::<u16>().ok()?, b.trim().parse::<u16>().ok()?)
        } else {
            let exact = p.parse::<u16>().ok()?;
            (exact, exact)
        };
        if !(100..=599).contains(&lo) || !(100..=599).contains(&hi) || lo > hi {
            return None;
        }
        ranges.push((lo, hi));
    }
    Some(ranges)
}

pub fn matches_service_http_status(expected: &str, status: u16) -> bool {
    parse_status_ranges(expected).is_some_and(|ranges| {
        ranges
            .into_iter()
            .any(|(lo, hi)| (lo..=hi).contains(&status))
    })
}

fn is_valid_expected_status(expected: &str) -> bool {
    parse_status_ranges(expected).is_some()
}

pub fn validate_service_check_targets(targets: &[ServiceCheckTarget]) -> Result<()> {
    if targets.len() > MAX_SERVICE_CHECK_TARGETS {
        bail!(
            "Too many service check targets (max {})",
            MAX_SERVICE_CHECK_TARGETS
        );
    }
    let mut ids = HashSet::new();
    let mut urls = HashSet::new();
    for t in targets {
        if !is_safe_identifier(&t.id) || !ids.insert(t.id.clone()) {
            bail!("Invalid or duplicate service id: {}", t.id);
        }
        if t.name.trim().is_empty() || t.name.chars().count() > 80 {
            bail!("Service name must contain 1-80 characters");
        }
        if t.url.len() > 2048 {
            bail!("Service URL is too long (max 2048 chars): {}", t.name);
        }
        let parsed = Url::parse(&t.url)?;
        if parsed.scheme() != "https"
            || parsed.host_str().is_none()
            || !parsed.username().is_empty()
            || parsed.password().is_some()
            || parsed.fragment().is_some()
        {
            bail!(
                "Service URL must use HTTPS without credentials or fragments: {}",
                t.url
            );
        }
        crate::net::validate_external_url(&parsed, false)?;
        if !urls.insert(parsed.as_str().to_string()) {
            bail!("Duplicate service URL: {}", t.url);
        }
        if let Some(ref kind) = t.kind {
            if !matches!(kind.as_str(), "http" | "regional" | "content") {
                bail!("Invalid service check kind '{}' for {}", kind, t.name);
            }
        }
        if !is_valid_expected_status(&t.expected) {
            bail!(
                "Invalid expected HTTP status code '{}' for {}",
                t.expected,
                t.name
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_targets_pass_validation() {
        assert!(validate_service_check_targets(&default_service_check_targets()).is_ok());
        assert!(validate_service_check_targets(&remnawave_geocheck_targets()).is_ok());
    }

    #[test]
    fn validate_service_check_targets_rejects_loopback_and_private_urls() {
        for blocked in [
            "https://127.0.0.1/test",
            "https://localhost/test",
            "https://169.254.169.254/latest",
            "https://10.0.0.1/internal",
        ] {
            let targets = vec![ServiceCheckTarget::http("probe", "Probe", blocked, "200")];
            assert!(
                validate_service_check_targets(&targets).is_err(),
                "expected {blocked} to be rejected"
            );
        }
    }
}
