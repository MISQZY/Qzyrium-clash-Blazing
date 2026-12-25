use super::presets::matches_service_http_status;
use crate::models::{ServiceCheckResult, ServiceCheckTarget};
use crate::net::read_response_prefix;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Instant;

const MAX_CHECK_BODY_BYTES: usize = 512 * 1024;
pub const NETFLIX_ORIGINALS_PROBE_URL: &str = "https://www.netflix.com/title/80197526";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClassifiedServiceCheck {
    pub status: String,
    pub details: Option<String>,
    pub region: Option<String>,
    pub needs_netflix_originals_probe: bool,
}

pub(super) fn unreachable_results(
    targets: &[ServiceCheckTarget],
    reason: &str,
) -> Vec<ServiceCheckResult> {
    targets
        .iter()
        .map(|t| ServiceCheckResult {
            id: t.id.clone(),
            name: t.name.clone(),
            status: "unreachable".into(),
            delay: None,
            region: None,
            http_status: None,
            details: Some(reason.to_string()),
            ip_info: None,
        })
        .collect()
}

fn is_challenge_body(body_lower: &str) -> bool {
    [
        "captcha",
        "cf-challenge",
        "cf-chl-",
        "challenge-platform",
        "verify you are human",
        "just a moment",
        "g-recaptcha",
        "unusual traffic",
    ]
    .iter()
    .any(|kw| body_lower.contains(kw))
}

pub(super) async fn check_single_target(
    client: &Client,
    follow_redirects: bool,
    target: &ServiceCheckTarget,
    region_hint: Option<String>,
) -> ServiceCheckResult {
    let start = Instant::now();
    let resp_result = if follow_redirects {
        super::runner::send_following_redirects_safe(
            client,
            &target.url,
            super::runner::MAX_CHECK_REDIRECTS,
        )
        .await
    } else {
        client
            .get(&target.url)
            .send()
            .await
            .map_err(anyhow::Error::from)
    };
    let resp = match resp_result {
        Ok(r) => r,
        Err(e) => {
            return ServiceCheckResult {
                id: target.id.clone(),
                name: target.name.clone(),
                status: "unreachable".into(),
                delay: None,
                region: None,
                http_status: None,
                details: Some(e.to_string()),
                ip_info: None,
            };
        }
    };

    let delay = start.elapsed().as_millis() as u32;
    let code = resp.status().as_u16();
    let final_url = resp.url().as_str().to_string();
    let body = String::from_utf8_lossy(&read_response_prefix(resp, MAX_CHECK_BODY_BYTES).await)
        .into_owned();

    let mut classified =
        classify_service_check_response(target, code, &body, &final_url, region_hint);
    if classified.needs_netflix_originals_probe {
        // Probe Netflix Originals title 80197526 to distinguish Originals-only vs Blocked
        match super::runner::send_following_redirects_safe(
            client,
            NETFLIX_ORIGINALS_PROBE_URL,
            super::runner::MAX_CHECK_REDIRECTS,
        )
        .await
        {
            Ok(orig_resp) if orig_resp.status().as_u16() == 200 => {
                classified.status = "restricted".into();
                classified.details = Some("Originals only".into());
            }
            _ => {
                classified.status = "blocked".into();
                classified.details = Some("HTTP 404".into());
            }
        }
    }

    ServiceCheckResult {
        id: target.id.clone(),
        name: target.name.clone(),
        status: classified.status,
        delay: Some(delay),
        region: classified.region,
        http_status: Some(code),
        details: classified.details,
        ip_info: None,
    }
}

/// Pure, non-I/O service-check response classifier shared by Desktop and Mobile (JNI).
pub fn classify_service_check_response(
    target: &ServiceCheckTarget,
    code: u16,
    body: &str,
    final_url: &str,
    region_hint: Option<String>,
) -> ClassifiedServiceCheck {
    let body_lower_cell = std::cell::OnceCell::<String>::new();
    let get_body_lower = || {
        body_lower_cell
            .get_or_init(|| body.to_ascii_lowercase())
            .as_str()
    };
    let kind = target.kind.as_deref().unwrap_or("http");
    let mut needs_netflix_originals_probe = false;

    let (status, details, region) = match kind {
        "content" => {
            if let Some(ref matcher) = target.content {
                let hay = if matcher.source == "json" {
                    extract_json_path(body, matcher.path.as_deref().unwrap_or(""))
                        .unwrap_or_default()
                } else {
                    body.to_owned()
                };
                let hay_lower = hay.to_ascii_lowercase();
                let avail_lower = matcher.available.to_ascii_lowercase();
                let is_json = matcher.source == "json";
                let matches_val = |needle: &str| {
                    if is_json {
                        hay_lower == needle
                    } else {
                        hay_lower.contains(needle)
                    }
                };
                if !matches_service_http_status(&target.expected, code) {
                    if code == 403 || code == 451 {
                        (
                            "blocked".into(),
                            Some(format!("HTTP {}", code)),
                            region_hint,
                        )
                    } else {
                        (
                            "rejected".into(),
                            Some(format!("HTTP {}", code)),
                            region_hint,
                        )
                    }
                } else if matcher
                    .blocked
                    .as_deref()
                    .is_some_and(|b| !b.is_empty() && matches_val(&b.to_ascii_lowercase()))
                {
                    (
                        "blocked".into(),
                        Some(format!("HTTP {}", code)),
                        region_hint,
                    )
                } else if matches_val(&avail_lower) {
                    (
                        "available".into(),
                        Some(format!("HTTP {}", code)),
                        region_hint,
                    )
                } else {
                    (
                        "unknown".into(),
                        Some(format!("HTTP {}", code)),
                        region_hint,
                    )
                }
            } else if matches_service_http_status(&target.expected, code) {
                (
                    "available".into(),
                    Some(format!("HTTP {}", code)),
                    region_hint,
                )
            } else {
                (
                    "rejected".into(),
                    Some(format!("HTTP {}", code)),
                    region_hint,
                )
            }
        }
        "regional" => {
            let preset = target.preset.as_deref().unwrap_or(&target.id);
            if preset == "netflix" && code == 404 {
                needs_netflix_originals_probe = true;
                ("blocked".into(), Some("HTTP 404".into()), region_hint)
            } else {
                classify_regional_response(
                    preset,
                    code,
                    body,
                    get_body_lower(),
                    final_url,
                    &target.expected,
                    region_hint,
                )
            }
        }
        _ => {
            if matches_service_http_status(&target.expected, code) {
                (
                    "available".into(),
                    Some(format!("HTTP {}", code)),
                    region_hint,
                )
            } else if code == 429 || is_challenge_body(get_body_lower()) {
                ("challenged".into(), Some("CAPTCHA".into()), region_hint)
            } else if code == 403 || code == 451 {
                (
                    "blocked".into(),
                    Some(format!("HTTP {}", code)),
                    region_hint,
                )
            } else {
                (
                    "rejected".into(),
                    Some(format!("HTTP {}", code)),
                    region_hint,
                )
            }
        }
    };

    ClassifiedServiceCheck {
        status,
        details,
        region,
        needs_netflix_originals_probe,
    }
}

fn classify_regional_response(
    preset: &str,
    code: u16,
    body: &str,
    body_lower: &str,
    final_url: &str,
    expected: &str,
    region_hint: Option<String>,
) -> (String, Option<String>, Option<String>) {
    if code == 429 || is_challenge_body(body_lower) {
        return ("challenged".into(), Some("CAPTCHA".into()), region_hint);
    }
    match preset {
        "netflix" => {
            if code == 200 && body_lower.contains("netflix") {
                ("available".into(), Some("Full".into()), region_hint)
            } else if code == 404 {
                (
                    "restricted".into(),
                    Some("Originals only".into()),
                    region_hint,
                )
            } else {
                (
                    "blocked".into(),
                    Some(format!("HTTP {}", code)),
                    region_hint,
                )
            }
        }
        "youtube-premium" => {
            let detected_region = body
                .split("\"countryCode\":\"")
                .nth(1)
                .and_then(|s| s.split('"').next())
                .filter(|c| c.len() == 2 && c.chars().all(|ch| ch.is_ascii_alphabetic()))
                .map(|c| c.to_ascii_uppercase())
                .or(region_hint);
            if code == 200
                && !body_lower.contains("not available in your country")
                && (body_lower.contains("ad-free") || body_lower.contains("youtube premium"))
            {
                ("available".into(), Some("Full".into()), detected_region)
            } else {
                (
                    "blocked".into(),
                    Some("Not available".into()),
                    detected_region,
                )
            }
        }
        "chatgpt" => {
            if code == 200 {
                if let Ok(json) = serde_json::from_str::<Value>(body) {
                    if json["cookie_consent_required"].is_boolean() {
                        return ("available".into(), Some("Clean".into()), region_hint);
                    }
                }
                if !body_lower.contains("unsupported_country")
                    && !body_lower.contains("access denied")
                {
                    ("available".into(), Some("Clean".into()), region_hint)
                } else {
                    (
                        "blocked".into(),
                        Some("Unsupported country".into()),
                        region_hint,
                    )
                }
            } else {
                (
                    "blocked".into(),
                    Some(format!("HTTP {}", code)),
                    region_hint,
                )
            }
        }
        "gemini" | "notebooklm" => {
            if code == 403
                || code == 451
                || body_lower.contains("isn't supported in your country")
                || body_lower.contains("not available in your country")
                || final_url.contains("unsupported")
            {
                (
                    "blocked".into(),
                    Some("Unsupported region".into()),
                    region_hint,
                )
            } else if matches_service_http_status(expected, code) {
                ("available".into(), Some("Clean".into()), region_hint)
            } else {
                (
                    "rejected".into(),
                    Some(format!("HTTP {}", code)),
                    region_hint,
                )
            }
        }
        "claude" => {
            if code == 403
                || code == 451
                || body_lower.contains("app unavailable")
                || body_lower.contains("not available in your region")
            {
                (
                    "blocked".into(),
                    Some("Unsupported region".into()),
                    region_hint,
                )
            } else if matches_service_http_status(expected, code) {
                ("available".into(), Some("Clean".into()), region_hint)
            } else {
                (
                    "rejected".into(),
                    Some(format!("HTTP {}", code)),
                    region_hint,
                )
            }
        }
        "disney" | "tiktok" => {
            if code == 403
                || code == 451
                || body_lower.contains("not available in your region")
                || body_lower.contains("unavailable in your country")
            {
                ("blocked".into(), Some("Geo-blocked".into()), region_hint)
            } else if matches_service_http_status(expected, code) {
                ("available".into(), Some("Full".into()), region_hint)
            } else {
                (
                    "rejected".into(),
                    Some(format!("HTTP {}", code)),
                    region_hint,
                )
            }
        }
        "google-search" => {
            if code == 200 && !body_lower.contains("unusual traffic") {
                ("available".into(), Some("Clean".into()), region_hint)
            } else {
                ("challenged".into(), Some("CAPTCHA".into()), region_hint)
            }
        }
        _ => {
            if code == 403 || code == 451 || body_lower.contains("not available in your country") {
                (
                    "blocked".into(),
                    Some(format!("HTTP {}", code)),
                    region_hint,
                )
            } else if matches_service_http_status(expected, code) {
                (
                    "available".into(),
                    Some(format!("HTTP {}", code)),
                    region_hint,
                )
            } else {
                (
                    "rejected".into(),
                    Some(format!("HTTP {}", code)),
                    region_hint,
                )
            }
        }
    }
}

fn extract_json_path(body: &str, path: &str) -> Option<String> {
    let val: Value = serde_json::from_str(body).ok()?;
    let mut cur = &val;
    for seg in path.split('.') {
        if seg.is_empty() {
            continue;
        }
        cur = cur.get(seg)?;
    }
    Some(match cur {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::ServiceCheckContentMatcher;

    fn regional_target(preset: &str, expected: &str) -> ServiceCheckTarget {
        ServiceCheckTarget {
            id: preset.into(),
            name: preset.into(),
            url: "https://example.com".into(),
            expected: expected.into(),
            kind: Some("regional".into()),
            preset: Some(preset.into()),
            content: None,
        }
    }

    #[test]
    fn netflix_404_requests_originals_probe_and_youtube_extracts_region() {
        let nf = regional_target("netflix", "200");
        let res = classify_service_check_response(&nf, 404, "", "https://www.netflix.com", None);
        assert!(res.needs_netflix_originals_probe);
        assert_eq!(res.status, "blocked");

        let yt = regional_target("youtube-premium", "200");
        let yt_res = classify_service_check_response(
            &yt,
            200,
            r#"{"countryCode":"de"} YouTube Premium ad-free"#,
            "https://www.youtube.com/premium",
            Some("US".into()),
        );
        assert_eq!(yt_res.status, "available");
        assert_eq!(yt_res.region.as_deref(), Some("DE"));
        assert!(!yt_res.needs_netflix_originals_probe);
    }

    #[test]
    fn content_and_http_classification_distinguish_blocked_rejected_unknown() {
        let content_target = ServiceCheckTarget {
            id: "api".into(),
            name: "API".into(),
            url: "https://example.com/status".into(),
            expected: "200".into(),
            kind: Some("content".into()),
            preset: None,
            content: Some(ServiceCheckContentMatcher {
                source: "json".into(),
                path: Some("data.state".into()),
                available: "ok".into(),
                blocked: Some("geo_blocked".into()),
            }),
        };
        assert_eq!(
            classify_service_check_response(
                &content_target,
                200,
                r#"{"data":{"state":"ok"}}"#,
                "",
                None
            )
            .status,
            "available"
        );
        assert_eq!(
            classify_service_check_response(
                &content_target,
                200,
                r#"{"data":{"state":"geo_blocked"}}"#,
                "",
                None
            )
            .status,
            "blocked"
        );
        assert_eq!(
            classify_service_check_response(
                &content_target,
                200,
                r#"{"data":{"state":"other"}}"#,
                "",
                None
            )
            .status,
            "unknown"
        );
        assert_eq!(
            classify_service_check_response(&content_target, 502, "", "", None).status,
            "rejected"
        );
    }
}
