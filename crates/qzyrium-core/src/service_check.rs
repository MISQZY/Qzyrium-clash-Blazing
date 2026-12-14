use crate::api_client::MihomoApiClient;
use crate::models::{ProxyIpInfo, ServiceCheckResult, ServiceCheckTarget};
use anyhow::{bail, Result};
use reqwest::{Client, Proxy, Url};
use serde_json::Value;
use std::collections::HashSet;
use std::time::{Duration, Instant};

pub const MAX_SERVICE_CHECK_TARGETS: usize = 32;

pub fn remnawave_geocheck_targets() -> Vec<ServiceCheckTarget> {
    vec![
        ServiceCheckTarget {
            id: "netflix".into(),
            name: "Netflix".into(),
            url: "https://www.netflix.com/title/70143836".into(),
            expected: "200".into(),
            kind: Some("regional".into()),
            preset: Some("netflix".into()),
            content: None,
        },
        ServiceCheckTarget {
            id: "youtube-premium".into(),
            name: "YouTube Premium".into(),
            url: "https://www.youtube.com/premium".into(),
            expected: "200".into(),
            kind: Some("regional".into()),
            preset: Some("youtube-premium".into()),
            content: None,
        },
        ServiceCheckTarget {
            id: "chatgpt".into(),
            name: "ChatGPT".into(),
            url: "https://api.openai.com/compliance/cookie_requirements".into(),
            expected: "200".into(),
            kind: Some("regional".into()),
            preset: Some("chatgpt".into()),
            content: None,
        },
        ServiceCheckTarget {
            id: "gemini".into(),
            name: "Google Gemini".into(),
            url: "https://gemini.google.com/".into(),
            expected: "200-399".into(),
            kind: Some("regional".into()),
            preset: Some("gemini".into()),
            content: None,
        },
        ServiceCheckTarget {
            id: "claude".into(),
            name: "Claude".into(),
            url: "https://claude.ai/login".into(),
            expected: "200-399".into(),
            kind: Some("regional".into()),
            preset: Some("claude".into()),
            content: None,
        },
        ServiceCheckTarget {
            id: "google-search".into(),
            name: "Google Search".into(),
            url: "https://www.google.com/search?q=google".into(),
            expected: "200".into(),
            kind: Some("regional".into()),
            preset: Some("google-search".into()),
            content: None,
        },
        ServiceCheckTarget {
            id: "tiktok".into(),
            name: "TikTok".into(),
            url: "https://www.tiktok.com/".into(),
            expected: "200-399".into(),
            kind: Some("regional".into()),
            preset: Some("tiktok".into()),
            content: None,
        },
        ServiceCheckTarget {
            id: "spotify".into(),
            name: "Spotify".into(),
            url: "https://open.spotify.com/".into(),
            expected: "200-399".into(),
            kind: Some("regional".into()),
            preset: Some("spotify".into()),
            content: None,
        },
        ServiceCheckTarget {
            id: "disney".into(),
            name: "Disney+".into(),
            url: "https://www.disneyplus.com/".into(),
            expected: "200-399".into(),
            kind: Some("regional".into()),
            preset: Some("disney".into()),
            content: None,
        },
        ServiceCheckTarget {
            id: "telegram".into(),
            name: "Telegram".into(),
            url: "https://web.telegram.org/".into(),
            expected: "200-399".into(),
            kind: Some("http".into()),
            preset: None,
            content: None,
        },
    ]
}

pub fn default_service_check_targets() -> Vec<ServiceCheckTarget> {
    vec![
        ServiceCheckTarget {
            id: "cloudflare".into(),
            name: "Cloudflare".into(),
            url: "https://cp.cloudflare.com/generate_204".into(),
            expected: "204".into(),
            kind: Some("http".into()),
            preset: None,
            content: None,
        },
        ServiceCheckTarget {
            id: "aws".into(),
            name: "AWS".into(),
            url: "https://aws.amazon.com/".into(),
            expected: "200-399".into(),
            kind: Some("http".into()),
            preset: None,
            content: None,
        },
        ServiceCheckTarget {
            id: "discord".into(),
            name: "Discord".into(),
            url: "https://discord.com/api/v10/gateway".into(),
            expected: "200".into(),
            kind: Some("http".into()),
            preset: None,
            content: None,
        },
        ServiceCheckTarget {
            id: "youtube".into(),
            name: "YouTube".into(),
            url: "https://www.youtube.com/".into(),
            expected: "200-399".into(),
            kind: Some("http".into()),
            preset: None,
            content: None,
        },
        ServiceCheckTarget {
            id: "google".into(),
            name: "Google".into(),
            url: "https://www.gstatic.com/generate_204".into(),
            expected: "204".into(),
            kind: Some("http".into()),
            preset: None,
            content: None,
        },
        ServiceCheckTarget {
            id: "github".into(),
            name: "GitHub".into(),
            url: "https://github.com/".into(),
            expected: "200".into(),
            kind: Some("http".into()),
            preset: None,
            content: None,
        },
        ServiceCheckTarget {
            id: "telegram".into(),
            name: "Telegram".into(),
            url: "https://web.telegram.org/".into(),
            expected: "200-399".into(),
            kind: Some("http".into()),
            preset: None,
            content: None,
        },
    ]
}

pub fn matches_service_http_status(expected: &str, status: u16) -> bool {
    expected.split('/').any(|part| {
        let p = part.trim();
        if let Some((a, b)) = p.split_once('-') {
            if let (Ok(min), Ok(max)) = (a.trim().parse::<u16>(), b.trim().parse::<u16>()) {
                return status >= min && status <= max;
            }
        } else if let Ok(exact) = p.parse::<u16>() {
            return status == exact;
        }
        false
    })
}

pub fn validate_service_check_targets(targets: &[ServiceCheckTarget]) -> Result<()> {
    if targets.len() > MAX_SERVICE_CHECK_TARGETS {
        bail!("Too many service check targets (max {})", MAX_SERVICE_CHECK_TARGETS);
    }
    let mut ids = HashSet::new();
    let mut urls = HashSet::new();
    for t in targets {
        if t.id.is_empty()
            || t.id.len() > 128
            || !t.id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            || !ids.insert(t.id.clone())
        {
            bail!("Invalid or duplicate service id: {}", t.id);
        }
        if t.name.trim().is_empty() || t.name.len() > 80 {
            bail!("Service name must contain 1-80 characters");
        }
        let parsed = Url::parse(&t.url)?;
        if parsed.scheme() != "https" || parsed.host_str().is_none() || !parsed.username().is_empty() {
            bail!("Service URL must use HTTPS without credentials: {}", t.url);
        }
        if !urls.insert(parsed.as_str().to_string()) {
            bail!("Duplicate service URL: {}", t.url);
        }
        if t.expected.trim().is_empty() {
            bail!("Expected HTTP status code is required for {}", t.name);
        }
    }
    Ok(())
}

/// Check proxy exit IP info via ipwho.is through the configured proxy client.
pub async fn fetch_proxy_ip_info(client: &Client) -> Option<ProxyIpInfo> {
    let resp = client.get("https://ipwho.is/").send().await.ok()?;
    let val: Value = resp.json().await.ok()?;
    let ip = val["ip"].as_str()?.to_string();
    Some(ProxyIpInfo {
        ip,
        country: val["country"].as_str().map(String::from),
        country_code: val["country_code"].as_str().map(|s| s.to_ascii_uppercase()),
        city: val["city"].as_str().map(String::from),
        region: val["region"].as_str().map(String::from),
        asn: val["connection"]["asn"]
            .as_u64()
            .map(|a| format!("AS{}", a)),
        isp: val["connection"]["isp"].as_str().map(String::from),
        org: val["connection"]["org"].as_str().map(String::from),
        ip_type: None,
    })
}

/// Run service checks targeting a SPECIFIC Mihomo node by temporarily switching GLOBAL/selector routing
/// (and restoring the previous selection & mode immediately after), or falling back to Mihomo's per-node delay API.
pub async fn run_service_checks_for_node(
    api: &MihomoApiClient,
    mixed_port: u16,
    node_name: &str,
    targets: &[ServiceCheckTarget],
) -> (Option<ProxyIpInfo>, Vec<ServiceCheckResult>) {
    // Capture current mode & GLOBAL selection so we can route strictly through `node_name` and restore cleanly
    let prev_configs = api.get_configs().await.ok();
    let prev_mode = prev_configs
        .as_ref()
        .and_then(|c| c["mode"].as_str())
        .map(String::from);

    let prev_global_now = api
        .get_proxies()
        .await
        .ok()
        .and_then(|(groups, _)| {
            groups
                .into_iter()
                .find(|g| g.name == "GLOBAL")
                .map(|g| g.now)
        });

    let switched_global = if api.select_proxy("GLOBAL", node_name).await.is_ok() {
        if prev_mode.as_deref() != Some("global") {
            let _ = api
                .patch_configs(serde_json::json!({ "mode": "global" }))
                .await;
        }
        true
    } else {
        false
    };

    let proxy_url = format!("http://127.0.0.1:{}", mixed_port);
    let client = Client::builder()
        .proxy(Proxy::all(&proxy_url).unwrap_or_else(|_| Proxy::http(&proxy_url).unwrap()))
        .timeout(Duration::from_secs(8))
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .build()
        .unwrap_or_default();

    let ip_info = fetch_proxy_ip_info(&client).await;
    let region_hint = ip_info
        .as_ref()
        .and_then(|i| i.country_code.clone());

    let mut handles = Vec::with_capacity(targets.len());
    for target in targets {
        let cli = client.clone();
        let t = target.clone();
        let reg = region_hint.clone();
        handles.push(tokio::spawn(async move {
            check_single_target(&cli, &t, reg).await
        }));
    }

    let mut results = Vec::with_capacity(targets.len());
    for h in handles {
        if let Ok(r) = h.await {
            results.push(r);
        }
    }

    // Always restore previous GLOBAL selection & mode
    if switched_global {
        if let Some(prev_now) = prev_global_now {
            if !prev_now.is_empty() {
                let _ = api.select_proxy("GLOBAL", &prev_now).await;
            }
        }
        if let Some(pm) = prev_mode {
            if pm != "global" {
                let _ = api.patch_configs(serde_json::json!({ "mode": pm })).await;
            }
        }
    }

    (ip_info, results)
}

async fn check_single_target(
    client: &Client,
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
    let body = resp.text().await.unwrap_or_default();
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
                if let Some(ref blocked) = matcher.blocked {
                    if !blocked.is_empty() && hay.contains(blocked) {
                        ("blocked".into(), Some(format!("HTTP {}", code)), region_hint)
                    } else if hay.contains(&matcher.available) {
                        ("available".into(), Some(format!("HTTP {}", code)), region_hint)
                    } else {
                        ("rejected".into(), Some(format!("HTTP {}", code)), region_hint)
                    }
                } else if hay.contains(&matcher.available) {
                    ("available".into(), Some(format!("HTTP {}", code)), region_hint)
                } else {
                    ("rejected".into(), Some(format!("HTTP {}", code)), region_hint)
                }
            } else if matches_service_http_status(&target.expected, code) {
                ("available".into(), Some(format!("HTTP {}", code)), region_hint)
            } else {
                ("rejected".into(), Some(format!("HTTP {}", code)), region_hint)
            }
        }
        "regional" => classify_regional_response(
            target.preset.as_deref().unwrap_or(&target.id),
            code,
            &body_lower,
            &target.expected,
            region_hint,
        ),
        _ => {
            if matches_service_http_status(&target.expected, code) {
                ("available".into(), Some(format!("HTTP {}", code)), region_hint)
            } else if code == 403 || code == 451 {
                ("blocked".into(), Some(format!("HTTP {}", code)), region_hint)
            } else {
                ("rejected".into(), Some(format!("HTTP {}", code)), region_hint)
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
    body_lower: &str,
    expected: &str,
    region_hint: Option<String>,
) -> (String, Option<String>, Option<String>) {
    if code == 429 || body_lower.contains("captcha") || body_lower.contains("cf-challenge") {
        return ("challenged".into(), Some("CAPTCHA".into()), region_hint);
    }
    match preset {
        "netflix" => {
            if code == 200 {
                ("available".into(), Some("Full".into()), region_hint)
            } else if code == 404 {
                ("restricted".into(), Some("Originals only".into()), region_hint)
            } else {
                ("blocked".into(), Some(format!("HTTP {}", code)), region_hint)
            }
        }
        "youtube-premium" => {
            if code == 200 && !body_lower.contains("not available in your country") {
                ("available".into(), Some("Full".into()), region_hint)
            } else {
                ("blocked".into(), Some("Not available".into()), region_hint)
            }
        }
        "chatgpt" => {
            if code == 200 && !body_lower.contains("unsupported_country") {
                ("available".into(), Some("Clean".into()), region_hint)
            } else {
                ("blocked".into(), Some(format!("HTTP {}", code)), region_hint)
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
                ("available".into(), Some(format!("HTTP {}", code)), region_hint)
            } else {
                ("rejected".into(), Some(format!("HTTP {}", code)), region_hint)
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
