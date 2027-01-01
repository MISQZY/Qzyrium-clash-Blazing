use qzyrium_core::{ActiveConfigBuilder, MihomoApiClient};
use qzyrium_desktop::{ensure_child_job, MihomoSupervisor};
use std::fs;
use std::net::TcpListener;
use std::path::PathBuf;
use std::time::Duration;
use tempfile::tempdir;

#[test]
fn test_windows_job_object_initialization() {
    let result = ensure_child_job();
    assert!(result.is_ok(), "Windows Job Object must initialize cleanly");
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .map(|a| a.port())
        .expect("allocate free local port")
}

fn sidecar_binary() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("resources")
        .join("sidecar")
        .join(if cfg!(windows) {
            "mihomo.exe"
        } else {
            "mihomo"
        })
}

#[tokio::test]
async fn test_desktop_runtime_lifecycle() {
    let binary = sidecar_binary();
    if !binary.is_file() {
        // Make a missing mandatory binary visible in CI instead of silently passing.
        if std::env::var_os("CI").is_some() {
            panic!("Mihomo sidecar is missing at {}", binary.display());
        }
        eprintln!("SKIPPED: Mihomo sidecar not found at {}", binary.display());
        return;
    }

    let tmp = tempdir().expect("create tempdir");
    let work_dir = tmp.path();
    let config_path = work_dir.join("test_config.yaml");

    let mixed_port = free_port();
    let controller_port = free_port();
    assert_ne!(mixed_port, controller_port);

    let builder = ActiveConfigBuilder::new(mixed_port, controller_port, None, false);
    // DIRECT is a built-in Mihomo outbound; redeclaring it is rejected by the core.
    let sample_yaml = "proxies: []\nrules:\n  - MATCH,DIRECT\n";
    let rendered = builder.render(sample_yaml).expect("render config");
    fs::write(&config_path, rendered).expect("write config");

    let supervisor = MihomoSupervisor::with_binary(binary);
    supervisor
        .start(work_dir, &config_path)
        .await
        .expect("Mihomo sidecar should start");

    let client = MihomoApiClient::new(controller_port, None);
    let version = supervisor
        .wait_controller_ready(&client, Duration::from_secs(15))
        .await
        .expect("Mihomo controller should respond");
    assert!(!version.is_empty(), "controller must report a version");
    assert!(
        supervisor.is_running().await,
        "Supervisor should report core running"
    );

    supervisor.stop().await.expect("stop supervisor");
    assert!(!supervisor.is_running().await, "Core should be stopped");
}

#[tokio::test]
async fn test_tun_config_validates_with_dedicated_device_name() {
    let binary = sidecar_binary();
    if !binary.is_file() {
        return;
    }
    let tmp = tempdir().expect("create tempdir");
    let work_dir = tmp.path();
    let config_path = work_dir.join("tun_config.yaml");

    let builder = ActiveConfigBuilder::new(free_port(), free_port(), None, true);
    let sample_yaml = "proxies: []\nrules:\n  - MATCH,DIRECT\n";
    let rendered = builder.render(sample_yaml).expect("render TUN config");
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    assert!(
        rendered.contains("device: Qzyrium"),
        "TUN config must use dedicated Qzyrium device name to avoid colliding with Meta:\n{rendered}"
    );
    fs::write(&config_path, rendered).expect("write TUN config");

    let supervisor = MihomoSupervisor::with_binary(binary);
    supervisor
        .validate_config(work_dir, &config_path)
        .await
        .expect("Mihomo -t must accept generated TUN config with device: Qzyrium");
}

#[tokio::test]
async fn test_tun_config_with_direct_probe_listener_validates_and_enforces_auth() {
    let binary = sidecar_binary();
    if !binary.is_file() {
        return;
    }
    let tmp = tempdir().expect("create tempdir");
    let work_dir = tmp.path();

    // 1. Validate generated TUN config with authenticated DIRECT probe listener via `mihomo -t`.
    let tun_cfg_path = work_dir.join("tun_direct_probe.yaml");
    let probe_port = free_port();
    let (tun_rendered, tun_eff) = ActiveConfigBuilder::new(
        free_port(),
        free_port(),
        Some("probe-secret-123".into()),
        true,
    )
    .with_direct_probe_port(Some(probe_port))
    .render_with_rules_and_effective("proxies: []\nrules:\n  - MATCH,REJECT\n", &[])
    .expect("render TUN config with direct probe");
    assert_eq!(tun_eff.direct_probe_port, Some(probe_port));
    fs::write(&tun_cfg_path, tun_rendered).expect("write TUN direct probe config");

    let supervisor = MihomoSupervisor::with_binary(binary.clone());
    supervisor
        .validate_config(work_dir, &tun_cfg_path)
        .await
        .expect("Mihomo -t must accept TUN config with qzyrium-direct-probe listener");

    // 2. Start an unprivileged Mihomo in `mode: global` (with REJECT default) plus the exact
    //    qzyrium-direct-probe listener, and confirm unauthenticated requests get 407 while
    //    authenticated requests bypass `mode: global` via `proxy: DIRECT`.
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let origin_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin_port = origin_listener.local_addr().unwrap().port();
    let origin_server = tokio::spawn(async move {
        let (mut sock, _) = origin_listener.accept().await.unwrap();
        let mut buf = [0u8; 1024];
        let _ = sock.read(&mut buf).await;
        let body = r#"{"ok":true}"#;
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        let _ = sock.write_all(resp.as_bytes()).await;
        let _ = sock.shutdown().await;
    });

    let live_cfg_path = work_dir.join("live_direct_probe.yaml");
    let ctrl_port = free_port();
    let mixed_port = free_port();
    let live_probe_port = free_port();
    let secret = "live-probe-secret";
    let live_yaml = format!(
        r#"mixed-port: {mixed_port}
external-controller: 127.0.0.1:{ctrl_port}
secret: {secret}
mode: global
listeners:
  - name: {listener_name}
    type: http
    port: {live_probe_port}
    listen: 127.0.0.1
    proxy: DIRECT
    users:
      - username: {username}
        password: {secret}
proxies: []
rules:
  - MATCH,REJECT
"#,
        listener_name = qzyrium_core::config_builder::DIRECT_PROBE_LISTENER_NAME,
        username = qzyrium_core::config_builder::DIRECT_PROBE_USERNAME,
    );
    fs::write(&live_cfg_path, live_yaml).expect("write live config");

    let live_sup = MihomoSupervisor::with_binary(binary);
    live_sup
        .start(work_dir, &live_cfg_path)
        .await
        .expect("start Mihomo with direct probe");
    let api = MihomoApiClient::new(ctrl_port, Some(secret.into()));
    live_sup
        .wait_controller_ready(&api, Duration::from_secs(15))
        .await
        .expect("controller ready");
    // Point GLOBAL to REJECT so any request not using `proxy: DIRECT` is blocked.
    api.select_proxy("GLOBAL", "REJECT")
        .await
        .expect("select REJECT in GLOBAL");

    // Wait for Mihomo's direct-probe HTTP listener to accept connections (it binds asynchronously
    // after the external-controller port comes up, especially under load on Windows CI).
    let probe_deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        if tokio::net::TcpStream::connect(("127.0.0.1", live_probe_port))
            .await
            .is_ok()
        {
            break;
        }
        assert!(
            tokio::time::Instant::now() < probe_deadline,
            "direct-probe listener on port {live_probe_port} did not accept connections in time"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    let target_url = format!("http://127.0.0.1:{origin_port}/probe");

    // Unauthenticated client -> 407 Proxy Authentication Required
    let unauth_client = qzyrium_core::net::build_client(qzyrium_core::net::HttpClientOpts {
        proxy_url: Some(&format!("http://127.0.0.1:{live_probe_port}")),
        timeout: Some(Duration::from_secs(5)),
        allow_idle_pool: false,
        ..Default::default()
    })
    .unwrap();
    let unauth_resp = unauth_client.get(&target_url).send().await.unwrap();
    assert_eq!(unauth_resp.status().as_u16(), 407);

    // Authenticated direct-probe client -> 200 OK bypassing GLOBAL=REJECT
    let auth_proxy =
        qzyrium_core::config_builder::format_direct_probe_proxy_url(live_probe_port, secret)
            .unwrap();
    let auth_client = qzyrium_core::net::build_client(qzyrium_core::net::HttpClientOpts {
        proxy_url: Some(&auth_proxy),
        timeout: Some(Duration::from_secs(5)),
        allow_idle_pool: false,
        ..Default::default()
    })
    .unwrap();
    let auth_resp = auth_client.get(&target_url).send().await.unwrap();
    assert_eq!(auth_resp.status().as_u16(), 200);
    assert_eq!(auth_resp.text().await.unwrap(), r#"{"ok":true}"#);

    origin_server.await.unwrap();
    live_sup.stop().await.expect("stop live Mihomo");
}
