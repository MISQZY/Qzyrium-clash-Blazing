use super::presets::matches_service_http_status;
use crate::models::{ServiceCheckResult, ServiceCheckTarget};
use reqwest::Client;
use serde_json::Value;
use std::time::Instant;

const MAX_CHECK_BODY_BYTES: usize = 512 * 1024;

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

async fn read_body_capped(mut resp: reqwest::Response) -> String {
    let mut buf = Vec::new();
    while let Ok(Some(chunk)) = resp.chunk().await {
        let take = (MAX_CHECK_BODY_BYTES.saturating_sub(buf.len())).min(chunk.len());
        buf.extend_from_slice(&chunk[..take]);
        if buf.len() >= MAX_CHECK_BODY_BYTES {
            break;
        }
    }
    String::from_utf8_lossy(&buf).into_owned()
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
    follow_client: &Client,
    target: &ServiceCheckTarget,
    region_hint: Option<String>,
) -> ServiceCheckResult {
    let start = Instant::now();
    let resp = match client.get(&target.url).send().await {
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
    let body = read_body_capped(resp).await;
    let body_lower = body.to_ascii_lowercase();

    let kind = target.kind.as_deref().unwrap_or("http");
    let (status, details, region) = match kind {
        "content" => {
            if let Some(ref matcher) = target.content {
                let hay = if matcher.source == "json" {
                    extract_json_path(&body, matcher.path.as_deref().unwrap_or(""))
                        .unwrap_or_default()
                } else {
                    body.clone()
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
                        ("blocked".into(), Some(format!("HTTP {}", code)), region_hint)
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
                    ("blocked".into(), Some(format!("HTTP {}", code)), region_hint)
                } else if matches_val(&avail_lower) {
                    (
                        "available".into(),
                        Some(format!("HTTP {}", code)),
                        region_hint,
                    )
                } else {
                    ("unknown".into(), Some(format!("HTTP {}", code)), region_hint)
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
                // Probe Netflix Originals title 80197526 to distinguish Originals-only vs Blocked
                match follow_client
                    .get("https://www.netflix.com/title/80197526")
                    .send()
                    .await
                {
                    Ok(orig_resp) if orig_resp.status().as_u16() == 200 => (
                        "restricted".into(),
                        Some("Originals only".into()),
                        region_hint,
                    ),
                    _ => ("blocked".into(), Some("HTTP 404".into()), region_hint),
                }
            } else {
                classify_regional_response(
                    preset,
                    code,
                    &body,
                    &body_lower,
                    &final_url,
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
            } else if code == 429 || is_challenge_body(&body_lower) {
                ("challenged".into(), Some("CAPTCHA".into()), region_hint)
            } else if code == 403 || code == 451 {
                ("blocked".into(), Some(format!("HTTP {}", code)), region_hint)
            } else {
                (
                    "rejected".into(),
                    Some(format!("HTTP {}", code)),
                    region_hint,
                )
            }
        }
    };

    ServiceCheckResult {
        id: target.id.clone(),
        name: target.name.clone(),
        status,
        delay: Some(delay),
        region,
        http_status: Some(code),
        details,
        ip_info: None,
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
                ("blocked".into(), Some(format!("HTTP {}", code)), region_hint)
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
                ("blocked".into(), Some(format!("HTTP {}", code)), region_hint)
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
                ("blocked".into(), Some(format!("HTTP {}", code)), region_hint)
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
