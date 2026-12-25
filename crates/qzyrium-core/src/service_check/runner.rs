use super::classifier::{check_single_target, unreachable_results};
use super::presets::validate_service_check_targets;
use crate::api_client::MihomoApiClient;
use crate::config_builder::{
    parse_yaml_to_json, sanitize_provider_paths, strip_untrusted_profile_keys,
};
use crate::geo::DEFAULT_GEOIP_LOOKUP_URL;
use crate::models::{ProxyIpInfo, ServiceCheckResult, ServiceCheckTarget};
use crate::net::{build_client, read_response_capped, HttpClientOpts};
use crate::process::hidden_tokio_command;
use anyhow::{bail, Context, Result};
use reqwest::Client;
use serde_json::Value;
use std::time::{Duration, Instant};

const CHECK_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const MAX_IP_INFO_JSON_BYTES: usize = 256 * 1024;
pub(super) const MAX_CHECK_REDIRECTS: usize = 5;

/// Follow up to `max_redirects` HTTP redirects manually, resolving relative `Location`
/// headers against the current URL and validating every hop with `validate_external_url`
/// (blocking SSRF and HTTPS -> HTTP downgrades) before issuing the next request.
pub(super) async fn send_following_redirects_safe(
    client: &Client,
    initial_url: &str,
    max_redirects: usize,
) -> Result<reqwest::Response> {
    send_following_redirects_impl(client, initial_url, max_redirects, true).await
}

async fn send_following_redirects_impl(
    client: &Client,
    initial_url: &str,
    max_redirects: usize,
    validate_initial: bool,
) -> Result<reqwest::Response> {
    let mut current = reqwest::Url::parse(initial_url).context("Invalid service check URL")?;
    if validate_initial {
        crate::net::validate_external_url(&current, false)?;
    }
    for hop in 0..=max_redirects {
        let resp = client.get(current.clone()).send().await?;
        if resp.status().is_redirection() {
            if hop == max_redirects {
                bail!("Too many redirects");
            }
            let Some(loc) = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
            else {
                return Ok(resp);
            };
            let next = crate::net::resolve_redirect_url(&current, loc)?;
            crate::net::validate_external_url(&next, false)?;
            current = next;
            continue;
        }
        return Ok(resp);
    }
    bail!("Too many redirects")
}

/// Check proxy exit IP info via ipwho.is through the configured proxy client.
pub async fn fetch_proxy_ip_info(client: &Client) -> Option<ProxyIpInfo> {
    fetch_proxy_ip_info_from_url(client, DEFAULT_GEOIP_LOOKUP_URL).await
}

async fn fetch_proxy_ip_info_from_url(client: &Client, url: &str) -> Option<ProxyIpInfo> {
    fetch_proxy_ip_info_from_url_impl(client, url, true).await
}

async fn fetch_proxy_ip_info_from_url_impl(
    client: &Client,
    url: &str,
    validate_initial: bool,
) -> Option<ProxyIpInfo> {
    let resp = send_following_redirects_impl(client, url, MAX_CHECK_REDIRECTS, validate_initial)
        .await
        .ok()?;
    let bytes = read_response_capped(resp, MAX_IP_INFO_JSON_BYTES)
        .await
        .ok()?;
    let val: Value = serde_json::from_slice(&bytes).ok()?;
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
            if let Err(err) = api.select_proxy("GLOBAL", &prev_now).await {
                tracing::warn!(%err, node = %prev_now, "Failed to restore GLOBAL proxy after service check");
            }
        }
    }
    if let Some(pm) = prev_mode {
        if pm != "global" {
            if let Err(err) = api.patch_configs(serde_json::json!({ "mode": pm })).await {
                tracing::warn!(%err, mode = %pm, "Failed to restore routing mode after service check");
            }
        }
    }
}

struct RoutingRestoreGuard {
    api: MihomoApiClient,
    prev_global_now: Option<String>,
    prev_mode: Option<String>,
    serial_guard: Option<tokio::sync::OwnedMutexGuard<()>>,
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
        self.serial_guard.take();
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
        let serial_guard = self.serial_guard.take();
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                // Hold the serializer mutex until routing restoration completes so a waiting
                // caller cannot observe the temporary "global" mode on cancellation.
                let _guard = serial_guard;
                restore_routing(api, prev_now, prev_mode).await;
            });
        }
    }
}

pub async fn run_checks_via_proxy(
    port: u16,
    targets: &[ServiceCheckTarget],
) -> Result<(Option<ProxyIpInfo>, Vec<ServiceCheckResult>)> {
    validate_service_check_targets(targets)?;
    let proxy_url = format!("http://127.0.0.1:{}", port);
    let client = build_client(HttpClientOpts {
        user_agent: Some(CHECK_USER_AGENT),
        timeout: Some(Duration::from_secs(8)),
        proxy_url: Some(&proxy_url),
        follow_redirects: false,
        ..Default::default()
    })
    .context("Failed to initialize proxied HTTP client")?;

    let ip_info = fetch_proxy_ip_info(&client).await;
    let region_hint = ip_info.as_ref().and_then(|i| i.country_code.clone());

    let sem = std::sync::Arc::new(tokio::sync::Semaphore::new(4));
    let mut handles = Vec::with_capacity(targets.len());
    for target in targets {
        let cli = client.clone();
        let follow_redirects = target.kind.as_deref().unwrap_or("http") != "http";
        let t = target.clone();
        let reg = region_hint.clone();
        let permit_sem = sem.clone();
        handles.push(tokio::spawn(async move {
            let _permit = permit_sem.acquire().await;
            check_single_target(&cli, follow_redirects, &t, reg).await
        }));
    }

    let mut results = Vec::with_capacity(targets.len());
    for h in handles {
        match h.await {
            Ok(r) => results.push(r),
            Err(err) => tracing::warn!("Service check task failed to join: {err}"),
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
    if let Err(err) = validate_service_check_targets(targets) {
        return (None, unreachable_results(targets, &err.to_string()));
    }
    static CHECK_SERIALIZER: std::sync::OnceLock<std::sync::Arc<tokio::sync::Mutex<()>>> =
        std::sync::OnceLock::new();
    let serial_guard = std::sync::Arc::clone(
        CHECK_SERIALIZER.get_or_init(|| std::sync::Arc::new(tokio::sync::Mutex::new(()))),
    )
    .lock_owned()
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

    if let Err(err) = api.select_proxy("GLOBAL", node_name).await {
        return (
            None,
            unreachable_results(
                targets,
                &format!(
                    "Failed to select node '{}' for service check: {}",
                    node_name, err
                ),
            ),
        );
    }

    let mut restore_guard = RoutingRestoreGuard {
        api: api.clone(),
        prev_global_now,
        prev_mode: None,
        serial_guard: Some(serial_guard),
        active: true,
    };

    if prev_mode.as_deref() != Some("global") {
        if let Err(err) = api
            .patch_configs(serde_json::json!({ "mode": "global" }))
            .await
        {
            restore_guard.restore_now().await;
            return (
                None,
                unreachable_results(
                    targets,
                    &format!(
                        "Failed to switch core to global mode for service check: {}",
                        err
                    ),
                ),
            );
        }
        restore_guard.prev_mode = prev_mode;
    }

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
    validate_service_check_targets(targets)?;
    if !mihomo_binary.exists() {
        bail!("Mihomo binary not found for isolated service check");
    }
    let mut doc: Value = parse_yaml_to_json(profile_yaml)
        .context("Invalid active profile YAML for isolated service check")?;
    sanitize_provider_paths(&mut doc)?;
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
        .env("GOGC", "20")
        .env("GOMEMLIMIT", "32MiB")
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
        let _ = tokio::time::timeout(Duration::from_secs(3), child.wait()).await;
        bail!("Timed out waiting for isolated service-check proxy listener");
    }

    let outcome = run_checks_via_proxy(free_port, targets).await;

    let _ = child.kill().await;
    let _ = tokio::time::timeout(Duration::from_secs(3), child.wait()).await;
    drop(tmp);
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn service_check_runners_reject_invalid_targets_on_entry() {
        let bad_targets = vec![ServiceCheckTarget::http(
            "ssrf",
            "SSRF",
            "https://127.0.0.1/internal",
            "200",
        )];
        let api = MihomoApiClient::new(19095, Some("sec".into()));
        let (ip, results) = run_service_checks_for_node(&api, 17895, "node", &bad_targets).await;
        assert!(ip.is_none());
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].status, "unreachable");

        let dir = tempfile::tempdir().unwrap();
        let fake_bin = dir.path().join("mihomo.exe");
        std::fs::write(&fake_bin, b"stub").unwrap();
        assert!(run_service_checks_isolated(
            &fake_bin,
            dir.path(),
            "proxies: []\nrules:\n  - MATCH,DIRECT\n",
            "node",
            &bad_targets,
        )
        .await
        .is_err());
    }

    #[tokio::test]
    async fn fetch_proxy_ip_info_caps_json_response_size() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 512];
            let _ = sock.read(&mut buf).await;
            let oversized = MAX_IP_INFO_JSON_BYTES + 1024;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {oversized}\r\nConnection: close\r\n\r\n"
            );
            let _ = sock.write_all(resp.as_bytes()).await;
            let _ = sock.shutdown().await;
        });

        let client = build_client(HttpClientOpts {
            no_proxy: true,
            timeout: Some(Duration::from_secs(2)),
            ..Default::default()
        })
        .unwrap();
        let info =
            fetch_proxy_ip_info_from_url_impl(&client, &format!("http://{addr}/"), false).await;
        assert!(info.is_none(), "oversized ipwho.is JSON must be rejected");
        server.await.unwrap();
    }

    #[tokio::test]
    async fn redirect_loop_blocks_ssrf_and_bounds_hops() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            // 1st request: redirect to loopback IP
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 512];
            let _ = sock.read(&mut buf).await;
            let _ = sock
                .write_all(b"HTTP/1.1 302 Found\r\nLocation: https://127.0.0.1/secret\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .await;
            let _ = sock.shutdown().await;

            // 2nd request: redirect to relative path beyond hop cap
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 512];
            let _ = sock.read(&mut buf).await;
            let _ = sock
                .write_all(b"HTTP/1.1 302 Found\r\nLocation: /next\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .await;
            let _ = sock.shutdown().await;
        });

        let client = build_client(HttpClientOpts {
            no_proxy: true,
            follow_redirects: false,
            timeout: Some(Duration::from_secs(2)),
            ..Default::default()
        })
        .unwrap();

        let err0 = send_following_redirects_safe(
            &client,
            &format!("http://{addr}/start"),
            MAX_CHECK_REDIRECTS,
        )
        .await
        .unwrap_err();
        assert!(
            crate::net::is_security_policy_error(&err0),
            "expected hop-0 SSRF error, got: {err0:#}"
        );

        let err = send_following_redirects_impl(
            &client,
            &format!("http://{addr}/start"),
            MAX_CHECK_REDIRECTS,
            false,
        )
        .await
        .unwrap_err();
        assert!(
            crate::net::is_security_policy_error(&err),
            "expected SSRF error, got: {err:#}"
        );

        // Relative hop validated against non-https base URL is also rejected
        let err2 = send_following_redirects_impl(
            &client,
            &format!("http://{addr}/loop"),
            MAX_CHECK_REDIRECTS,
            false,
        )
        .await
        .unwrap_err();
        assert!(
            crate::net::is_security_policy_error(&err2),
            "expected policy error, got: {err2:#}"
        );

        server.await.unwrap();
    }

    #[tokio::test]
    async fn run_service_checks_for_node_restores_global_when_mode_patch_fails() {
        use std::sync::{Arc, Mutex};

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let requests: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let reqs_bg = requests.clone();

        let server = tokio::spawn(async move {
            for _ in 0..5 {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let mut buf = [0u8; 2048];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).into_owned();
                let first_line = req.lines().next().unwrap_or("").to_string();
                reqs_bg
                    .lock()
                    .unwrap()
                    .push(format!("{first_line}|{}", req.lines().last().unwrap_or("")));

                let (status, body) = if first_line.starts_with("GET /configs") {
                    ("200 OK", r#"{"mode":"rule"}"#)
                } else if first_line.starts_with("GET /proxies") {
                    (
                        "200 OK",
                        r#"{"proxies":{"GLOBAL":{"type":"Selector","now":"OldNode","all":["OldNode","TargetNode"]}}}"#,
                    )
                } else if first_line.starts_with("PUT /proxies/GLOBAL") {
                    ("204 No Content", "")
                } else if first_line.starts_with("PATCH /configs") {
                    ("500 Internal Server Error", "")
                } else {
                    ("404 Not Found", "")
                };
                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
                let _ = sock.shutdown().await;
            }
        });

        let api = MihomoApiClient::new(addr.port(), None);
        let targets = vec![ServiceCheckTarget::http(
            "ok",
            "OK",
            "https://example.com/",
            "200",
        )];
        let (ip, results) = run_service_checks_for_node(&api, 17895, "TargetNode", &targets).await;
        server.await.unwrap();

        assert!(ip.is_none());
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].status, "unreachable");
        assert!(results[0]
            .details
            .as_deref()
            .unwrap_or("")
            .contains("global mode"));
        let log = requests.lock().unwrap();
        assert_eq!(log.len(), 5, "expected 5 requests, got: {log:?}");
        assert!(log[4].starts_with("PUT /proxies/GLOBAL"));
        assert!(log[4].contains("OldNode"));
    }
}
