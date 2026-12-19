use super::classifier::{check_single_target, unreachable_results};
use crate::api_client::MihomoApiClient;
use crate::config_builder::{parse_yaml_to_json, strip_untrusted_profile_keys};
use crate::models::{ProxyIpInfo, ServiceCheckResult, ServiceCheckTarget};
use crate::net::{build_client, HttpClientOpts};
use crate::process::hidden_tokio_command;
use anyhow::{bail, Context, Result};
use reqwest::Client;
use serde_json::Value;
use std::time::{Duration, Instant};

const CHECK_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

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

async fn restore_routing(
    api: MihomoApiClient,
    prev_global_now: Option<String>,
    prev_mode: Option<String>,
) {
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
        restore_routing(
            self.api.clone(),
            self.prev_global_now.take(),
            self.prev_mode.take(),
        )
        .await;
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
            handle.spawn(restore_routing(api, prev_now, prev_mode));
        }
    }
}

async fn run_checks_via_proxy(
    port: u16,
    targets: &[ServiceCheckTarget],
) -> Result<(Option<ProxyIpInfo>, Vec<ServiceCheckResult>)> {
    let proxy_url = format!("http://127.0.0.1:{}", port);
    let client = build_client(HttpClientOpts {
        user_agent: Some(CHECK_USER_AGENT),
        timeout: Some(Duration::from_secs(8)),
        proxy_url: Some(&proxy_url),
        ..Default::default()
    })
    .context("Failed to initialize proxied HTTP client")?;
    let no_redirect_client = build_client(HttpClientOpts {
        user_agent: Some(CHECK_USER_AGENT),
        timeout: Some(Duration::from_secs(8)),
        proxy_url: Some(&proxy_url),
        follow_redirects: false,
        ..Default::default()
    })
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
    Ok((ip_info, results))
}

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

    // Capture current mode & GLOBAL selection so we can route strictly through `node_name` and restore cleanly
    let prev_configs = api.get_configs().await.ok();
    let prev_mode = prev_configs
        .as_ref()
        .and_then(|c| c["mode"].as_str())
        .map(String::from);
    if prev_mode.is_none() {
        return (
            None,
            unreachable_results(
                targets,
                "Unable to read active core mode before service check",
            ),
        );
    }

    let prev_global_now = api.get_proxies().await.ok().and_then(|(groups, _)| {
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

    let outcome = run_checks_via_proxy(mixed_port, targets).await;
    restore_guard.restore_now().await;
    match outcome {
        Ok(res) => res,
        Err(err) => (None, unreachable_results(targets, &err.to_string())),
    }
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
    let mut doc: Value = parse_yaml_to_json(profile_yaml)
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
    strip_untrusted_profile_keys(map);
    for key in ["mixed-port", "tun", "dns", "profile"] {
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

    let mut cmd = hidden_tokio_command(mihomo_binary);
    cmd.kill_on_drop(true)
        .arg("-d")
        .arg(run_dir)
        .arg("-f")
        .arg(tmp.path())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());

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

    let outcome = run_checks_via_proxy(free_port, targets).await;

    let _ = child.kill().await;
    let _ = child.wait().await;
    drop(tmp);
    outcome
}
