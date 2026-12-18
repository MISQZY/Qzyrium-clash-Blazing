use crate::api_client::MihomoApiClient;
use crate::models::{ProxyIpInfo, ServiceCheckResult, ServiceCheckTarget};
use anyhow::{bail, Context, Result};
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
    expected.split(['/', ',']).any(|part| {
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

fn is_valid_expected_status(expected: &str) -> bool {
    let trimmed = expected.trim();
    if trimmed.is_empty() {
        return false;
    }
    trimmed.split(['/', ',']).all(|part| {
        let p = part.trim();
        if let Some((a, b)) = p.split_once('-') {
            match (a.trim().parse::<u16>(), b.trim().parse::<u16>()) {
                (Ok(lo), Ok(hi)) => (100..=599).contains(&lo) && (100..=599).contains(&hi) && lo <= hi,
                _ => false,
            }
        } else {
            p.parse::<u16>().is_ok_and(|c| (100..=599).contains(&c))
        }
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
            bail!("Service URL must use HTTPS without credentials or fragments: {}", t.url);
        }
        if !urls.insert(parsed.as_str().to_string()) {
            bail!("Duplicate service URL: {}", t.url);
        }
        if let Some(ref kind) = t.kind {
            if !matches!(kind.as_str(), "http" | "regional" | "content") {
                bail!("Invalid service check kind '{}' for {}", kind, t.name);
            }
        }
        if !is_valid_expected_status(&t.expected) {
            bail!("Invalid expected HTTP status code '{}' for {}", t.expected, t.name);
        }
    }
    Ok(())
}

/// Check proxy exit IP info via ipwho.is through the configured proxy client.
pub async fn fetch_proxy_ip_info(client: &Client) -> Option<ProxyIpInfo> {
    let resp = client.get("https://ipwho.is/").send().await.ok()?;
    let val: Value = resp.json().await.ok()?;
    let ip = val["ip"].as_str()?.to_string();
    let org_lower = val["connection"]["org"]
        .as_str()
        .unwrap_or("")
        .to_ascii_lowercase();
    let isp_lower = val["connection"]["isp"]
        .as_str()
        .unwrap_or("")
        .to_ascii_lowercase();
    let combined = format!("{} {}", org_lower, isp_lower);
    let ip_type = if [
        "amazon",
        "aws",
        "google cloud",
        "microsoft",
        "azure",
        "digitalocean",
        "hetzner",
        "ovh",
        "vultr",
        "linode",
        "akamai",
        "cloudflare",
        "oracle",
        "choopa",
        "m247",
        "datacamp",
        "hosting",
        "server",
        "cloud",
        "vps",
    ]
    .iter()
    .any(|kw| combined.contains(kw))
    {
        Some("datacenter".to_string())
    } else if !combined.trim().is_empty() {
        Some("residential".to_string())
    } else {
        None
    };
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
        ip_type,
    })
}

struct RoutingRestoreGuard {
    api: MihomoApiClient,
    prev_global_now: Option<String>,
    prev_mode: Option<String>,
    active: bool,
}

impl RoutingRestoreGuard {
    async fn restore_now(&mut self) {
        if !self.active {
            return;
        }
        self.active = false;
        if let Some(ref prev_now) = self.prev_global_now {
            if !prev_now.is_empty() {
                let _ = self.api.select_proxy("GLOBAL", prev_now).await;
            }
        }
        if let Some(ref pm) = self.prev_mode {
            if pm != "global" {
                let _ = self
                    .api
                    .patch_configs(serde_json::json!({ "mode": pm }))
                    .await;
            }
        }
    }
}

impl Drop for RoutingRestoreGuard {
    fn drop(&mut self) {
        if !self.active {
            return;
        }
        self.active = false;
        let api = self.api.clone();
        let prev_now = self.prev_global_now.take();
        let prev_mode = self.prev_mode.take();
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                if let Some(now) = prev_now {
                    if !now.is_empty() {
                        let _ = api.select_proxy("GLOBAL", &now).await;
                    }
                }
                if let Some(pm) = prev_mode {
                    if pm != "global" {
                        let _ = api.patch_configs(serde_json::json!({ "mode": pm })).await;
                    }
                }
            });
        }
    }
}

const MAX_CHECK_BODY_BYTES: usize = 512 * 1024;
const CHECK_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

/// Run service checks targeting a SPECIFIC Mihomo node.
/// Serialized via mutex and protected by a cancel-safe RAII guard so concurrent checks
/// or dropped futures never leave GLOBAL/mode stuck.
pub async fn run_service_checks_for_node(
    api: &MihomoApiClient,
    mixed_port: u16,
    node_name: &str,
    targets: &[ServiceCheckTarget],
) -> (Option<ProxyIpInfo>, Vec<ServiceCheckResult>) {
    static CHECK_SERIALIZER: std::sync::OnceLock<tokio::sync::Mutex<()>> =
        std::sync::OnceLock::new();
    let _serial = CHECK_SERIALIZER
        .get_or_init(|| tokio::sync::Mutex::new(()))
        .lock()
        .await;

    let proxy_url = format!("http://127.0.0.1:{}", mixed_port);
    let Ok(proxy) = Proxy::all(&proxy_url) else {
        return (None, unreachable_results(targets, "Invalid local proxy URL"));
    };
    let Ok(client) = Client::builder()
        .proxy(proxy.clone())
        .timeout(Duration::from_secs(8))
        .user_agent(CHECK_USER_AGENT)
        .build()
    else {
        return (None, unreachable_results(targets, "Failed to initialize proxied HTTP client"));
    };
    let no_redirect_client = Client::builder()
        .proxy(proxy)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(8))
        .user_agent(CHECK_USER_AGENT)
        .build()
        .unwrap_or_else(|_| client.clone());

    // Capture current mode & GLOBAL selection so we can route strictly through `node_name` and restore cleanly
    let prev_configs = api.get_configs().await.ok();
    let prev_mode = prev_configs
        .as_ref()
        .and_then(|c| c["mode"].as_str())
        .map(String::from);
    if prev_mode.is_none() {
        return (
            None,
            unreachable_results(targets, "Unable to read active core mode before service check"),
        );
    }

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

    let mut restore_guard = RoutingRestoreGuard {
        api: api.clone(),
        prev_global_now,
        prev_mode,
        active: switched_global,
    };

    let ip_info = fetch_proxy_ip_info(&client).await;
    let region_hint = ip_info.as_ref().and_then(|i| i.country_code.clone());

    let sem = std::sync::Arc::new(tokio::sync::Semaphore::new(4));
    let mut handles = Vec::with_capacity(targets.len());
    for target in targets {
        let cli = if target.kind.as_deref().unwrap_or("http") == "http" {
            no_redirect_client.clone()
        } else {
            client.clone()
        };
        let follow_cli = client.clone();
        let t = target.clone();
        let reg = region_hint.clone();
        let permit_sem = sem.clone();
        handles.push(tokio::spawn(async move {
            let _permit = permit_sem.acquire().await;
            check_single_target(&cli, &follow_cli, &t, reg).await
        }));
    }

    let mut results = Vec::with_capacity(targets.len());
    for h in handles {
        if let Ok(r) = h.await {
            results.push(r);
        }
    }

    restore_guard.restore_now().await;
    (ip_info, results)
}

/// Spawn an ephemeral, isolated Mihomo instance bound ONLY to an unused loopback port
/// pointing directly at `node_name` (`tun.enable=false`, `rules: ["MATCH,REJECT"]`),
/// matching original Qzyrium-clash `ServiceCheckProxy.ts`.
/// Never mutates the live core's `GLOBAL` selection or routing mode!
pub async fn run_service_checks_isolated(
    mihomo_binary: &std::path::Path,
    run_dir: &std::path::Path,
    profile_yaml: &str,
    node_name: &str,
    targets: &[ServiceCheckTarget],
) -> Result<(Option<ProxyIpInfo>, Vec<ServiceCheckResult>)> {
    if !mihomo_binary.exists() {
        bail!("Mihomo binary not found for isolated service check");
    }
    let cleaned_yaml = profile_yaml.strip_prefix('\u{feff}').unwrap_or(profile_yaml);
    let mut doc: Value = crate::config_builder::parse_yaml_to_json(cleaned_yaml)
        .context("Invalid active profile YAML for isolated service check")?;
    let Some(map) = doc.as_object_mut() else {
        bail!("Profile YAML must be a mapping");
    };

    // Reserve an unused ephemeral loopback port
    let free_port = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0")
            .context("Failed to bind ephemeral port for service check")?;
        listener.local_addr()?.port()
    };

    // Strip all live ports, controllers, DNS listeners, profile cache, and TUN from the isolated instance
    for key in [
        "port",
        "socks-port",
        "redir-port",
        "tproxy-port",
        "mixed-port",
        "external-controller",
        "external-controller-tls",
        "external-controller-unix",
        "external-controller-pipe",
        "external-controller-cors",
        "external-ui",
        "external-ui-url",
        "external-ui-name",
        "bind-address",
        "tun",
        "listeners",
        "tunnels",
        "dns",
        "profile",
    ] {
        map.remove(key);
    }
    map.insert("mode".to_string(), serde_json::json!("rule"));
    map.insert("log-level".to_string(), serde_json::json!("silent"));
    map.insert("allow-lan".to_string(), serde_json::json!(false));
    map.insert("tun".to_string(), serde_json::json!({ "enable": false }));
    map.insert("rules".to_string(), serde_json::json!(["MATCH,REJECT"]));
    map.insert(
        "listeners".to_string(),
        serde_json::json!([{
            "name": "qzyrium-service-check",
            "type": "http",
            "port": free_port,
            "listen": "127.0.0.1",
            "proxy": node_name
        }]),
    );

    let isolated_yaml = serde_yaml::to_string(&doc)?;
    let _ = std::fs::create_dir_all(run_dir);
    let mut tmp = tempfile::Builder::new()
        .prefix("svc-check-")
        .suffix(".yaml")
        .tempfile_in(run_dir)
        .context("Failed to create temp config for isolated service check")?;
    std::io::Write::write_all(&mut tmp, isolated_yaml.as_bytes())?;

    let mut cmd = tokio::process::Command::new(mihomo_binary);
    cmd.kill_on_drop(true)
        .arg("-d")
        .arg(run_dir)
        .arg("-f")
        .arg(tmp.path())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = cmd
        .spawn()
        .context("Failed to spawn isolated Mihomo for service check")?;

    // Wait up to 4s for the isolated HTTP listener to start accepting connections
    let addr = format!("127.0.0.1:{}", free_port);
    let deadline = Instant::now() + Duration::from_secs(4);
    let mut ready = false;
    while Instant::now() < deadline {
        if child.try_wait()?.is_some() {
            bail!("Isolated Mihomo exited before listening");
        }
        if tokio::net::TcpStream::connect(&addr).await.is_ok() {
            ready = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(80)).await;
    }
    if !ready {
        let _ = child.kill().await;
        bail!("Timed out waiting for isolated service-check proxy listener");
    }

    let proxy_url = format!("http://127.0.0.1:{}", free_port);
    let proxy = Proxy::all(&proxy_url).context("Invalid isolated proxy URL")?;
    let client = Client::builder()
        .proxy(proxy.clone())
        .timeout(Duration::from_secs(8))
        .user_agent(CHECK_USER_AGENT)
        .build()
        .context("Failed to create isolated check HTTP client")?;
    let no_redirect_client = Client::builder()
        .proxy(proxy)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(8))
        .user_agent(CHECK_USER_AGENT)
        .build()
        .unwrap_or_else(|_| client.clone());

    let ip_info = fetch_proxy_ip_info(&client).await;
    let region_hint = ip_info.as_ref().and_then(|i| i.country_code.clone());

    let sem = std::sync::Arc::new(tokio::sync::Semaphore::new(4));
    let mut handles = Vec::with_capacity(targets.len());
    for target in targets {
        let cli = if target.kind.as_deref().unwrap_or("http") == "http" {
            no_redirect_client.clone()
        } else {
            client.clone()
        };
        let follow_cli = client.clone();
        let t = target.clone();
        let reg = region_hint.clone();
        let permit_sem = sem.clone();
        handles.push(tokio::spawn(async move {
            let _permit = permit_sem.acquire().await;
            check_single_target(&cli, &follow_cli, &t, reg).await
        }));
    }

    let mut results = Vec::with_capacity(targets.len());
    for h in handles {
        if let Ok(r) = h.await {
            results.push(r);
        }
    }

    let _ = child.kill().await;
    let _ = child.wait().await;
    drop(tmp);
    Ok((ip_info, results))
}

fn unreachable_results(targets: &[ServiceCheckTarget], reason: &str) -> Vec<ServiceCheckResult> {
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

async fn check_single_target(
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
                        ("rejected".into(), Some(format!("HTTP {}", code)), region_hint)
                    }
                } else if matcher
                    .blocked
                    .as_deref()
                    .is_some_and(|b| !b.is_empty() && matches_val(&b.to_ascii_lowercase()))
                {
                    ("blocked".into(), Some(format!("HTTP {}", code)), region_hint)
                } else if matches_val(&avail_lower) {
                    ("available".into(), Some(format!("HTTP {}", code)), region_hint)
                } else {
                    ("unknown".into(), Some(format!("HTTP {}", code)), region_hint)
                }
            } else if matches_service_http_status(&target.expected, code) {
                ("available".into(), Some(format!("HTTP {}", code)), region_hint)
            } else {
                ("rejected".into(), Some(format!("HTTP {}", code)), region_hint)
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
                ("available".into(), Some(format!("HTTP {}", code)), region_hint)
            } else if code == 429 || is_challenge_body(&body_lower) {
                ("challenged".into(), Some("CAPTCHA".into()), region_hint)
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
                ("restricted".into(), Some("Originals only".into()), region_hint)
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
                ("blocked".into(), Some("Not available".into()), detected_region)
            }
        }
        "chatgpt" => {
            if code == 200 {
                if let Ok(json) = serde_json::from_str::<Value>(body) {
                    if json["cookie_consent_required"].is_boolean() {
                        return ("available".into(), Some("Clean".into()), region_hint);
                    }
                }
                if !body_lower.contains("unsupported_country") && !body_lower.contains("access denied") {
                    ("available".into(), Some("Clean".into()), region_hint)
                } else {
                    ("blocked".into(), Some("Unsupported country".into()), region_hint)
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
                ("blocked".into(), Some("Unsupported region".into()), region_hint)
            } else if matches_service_http_status(expected, code) {
                ("available".into(), Some("Clean".into()), region_hint)
            } else {
                ("rejected".into(), Some(format!("HTTP {}", code)), region_hint)
            }
        }
        "claude" => {
            if code == 403
                || code == 451
                || body_lower.contains("app unavailable")
                || body_lower.contains("not available in your region")
            {
                ("blocked".into(), Some("Unsupported region".into()), region_hint)
            } else if matches_service_http_status(expected, code) {
                ("available".into(), Some("Clean".into()), region_hint)
            } else {
                ("rejected".into(), Some(format!("HTTP {}", code)), region_hint)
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
                ("rejected".into(), Some(format!("HTTP {}", code)), region_hint)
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
