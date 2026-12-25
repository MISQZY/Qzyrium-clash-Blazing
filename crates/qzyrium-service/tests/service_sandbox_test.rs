#![cfg(windows)]

use qzyrium_core::models::TrafficSample;
use qzyrium_core::{MihomoApiClient, SettingService};
use qzyrium_service::client::send_request_on_pipe_unverified as send_request_on_pipe;
use qzyrium_service::protocol::{
    ServiceManifest, ServiceRequest, ServiceResponse, PROTOCOL_VERSION,
};
use qzyrium_service::runner::run_ipc_server;
use qzyrium_service::security::{current_user_sid_string, sha256_file};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;
use tokio::sync::watch;

static TEST_COUNTER: AtomicU32 = AtomicU32::new(1);

struct TempDirGuard(PathBuf);

impl TempDirGuard {
    fn new(prefix: &str) -> Self {
        let id = TEST_COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("{prefix}-{}-{id}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create sandbox temp dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .map(|a| a.port())
        .expect("allocate free local port")
}

fn sidecar_mihomo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("resources")
        .join("sidecar")
        .join("mihomo.exe")
}

fn write_sandbox_manifest(root: &Path, mihomo_sha: String) {
    let sid = current_user_sid_string().ok();
    let manifest = ServiceManifest {
        protocol_version: PROTOCOL_VERSION,
        service_version: env!("CARGO_PKG_VERSION").to_string(),
        mihomo_sha256: mihomo_sha,
        owner_sid: sid,
    };
    let json = serde_json::to_vec_pretty(&manifest).expect("serialize manifest");
    std::fs::write(root.join("service-manifest.json"), json).expect("write manifest");
}

fn unique_pipe(label: &str) -> String {
    let id = TEST_COUNTER.fetch_add(1, Ordering::SeqCst);
    format!(
        r"\\.\pipe\QzyriumTunServiceSandbox-{}-{}-{}",
        label,
        std::process::id(),
        id
    )
}

async fn wait_for_pipe_ready(pipe_name: &str) {
    for _ in 0..40 {
        if matches!(
            send_request_on_pipe(pipe_name, &ServiceRequest::Ping, Duration::from_secs(2)).await,
            Ok(ServiceResponse::Pong(_))
        ) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("sandbox IPC pipe {pipe_name} did not become ready in time");
}

#[tokio::test]
async fn sandbox_ipc_rapid_status_and_ping_no_disconnect_race() {
    let sandbox = TempDirGuard::new("qzyrium-svc-ipc");
    write_sandbox_manifest(sandbox.path(), "0".repeat(64));
    let pipe_name = unique_pipe("rapid");
    let (shutdown_tx, shutdown_rx) = watch::channel(false);

    let srv_root = sandbox.path().to_path_buf();
    let srv_pipe = pipe_name.clone();
    let srv_task =
        tokio::spawn(async move { run_ipc_server(srv_root, &srv_pipe, shutdown_rx).await });

    // Wait for listener creation
    wait_for_pipe_ready(&pipe_name).await;

    // Hammer 40 sequential + 20 concurrent Ping/Status calls to catch any pipe.disconnect() race
    for i in 0..40 {
        let req = if i % 2 == 0 {
            ServiceRequest::Ping
        } else {
            ServiceRequest::Status
        };
        let resp = send_request_on_pipe(&pipe_name, &req, Duration::from_secs(3))
            .await
            .unwrap_or_else(|e| panic!("sequential IPC request #{i} failed: {e:#}"));
        match resp {
            ServiceResponse::Pong(st) | ServiceResponse::Status(st) => {
                assert_eq!(st.protocol_version, PROTOCOL_VERSION);
                assert!(!st.core_running);
            }
            other => panic!("unexpected response #{i}: {other:?}"),
        }
    }

    let mut handles = Vec::new();
    for i in 0..20 {
        let p = pipe_name.clone();
        handles.push(tokio::spawn(async move {
            let resp = send_request_on_pipe(&p, &ServiceRequest::Status, Duration::from_secs(5))
                .await
                .unwrap_or_else(|e| panic!("concurrent IPC request #{i} failed: {e:#}"));
            matches!(resp, ServiceResponse::Status(st) if !st.core_running)
        }));
    }
    for h in handles {
        assert!(h.await.expect("join concurrent IPC task"));
    }

    let _ = shutdown_tx.send(true);
    let _ = tokio::time::timeout(Duration::from_secs(5), srv_task).await;
}

#[tokio::test]
async fn sandbox_ipc_server_exits_cleanly_when_shutdown_sender_is_dropped() {
    let sandbox = TempDirGuard::new("qzyrium-svc-drop-shutdown");
    write_sandbox_manifest(sandbox.path(), "0".repeat(64));
    let pipe_name = unique_pipe("drop-shutdown");
    let (shutdown_tx, shutdown_rx) = watch::channel(false);

    let srv_root = sandbox.path().to_path_buf();
    let srv_pipe = pipe_name.clone();
    let srv_task =
        tokio::spawn(async move { run_ipc_server(srv_root, &srv_pipe, shutdown_rx).await });

    wait_for_pipe_ready(&pipe_name).await;
    let pong = send_request_on_pipe(&pipe_name, &ServiceRequest::Ping, Duration::from_secs(2))
        .await
        .expect("Ping before dropping shutdown_tx");
    assert!(matches!(pong, ServiceResponse::Pong(_)));

    // Dropping shutdown_tx without sending `true` must exit cleanly instead of busy-spinning
    drop(shutdown_tx);
    let res = tokio::time::timeout(Duration::from_secs(3), srv_task)
        .await
        .expect("IPC server must exit promptly when shutdown_tx is dropped")
        .expect("IPC server task join");
    assert!(
        res.is_ok(),
        "IPC server returned error on dropped shutdown_tx: {res:?}"
    );
}

#[tokio::test]
async fn sandbox_full_service_lifecycle_start_reload_restart_traffic_logs_stop() {
    let src_mihomo = sidecar_mihomo();
    if !src_mihomo.is_file() {
        if std::env::var_os("CI").is_some() {
            panic!("Mihomo sidecar missing at {}", src_mihomo.display());
        }
        eprintln!(
            "SKIPPED: Mihomo sidecar not found at {}",
            src_mihomo.display()
        );
        return;
    }

    let sandbox = TempDirGuard::new("qzyrium-svc-e2e");
    let dst_mihomo = sandbox.path().join("mihomo.exe");
    std::fs::copy(&src_mihomo, &dst_mihomo).expect("copy mihomo.exe into sandbox");
    let sha = sha256_file(&dst_mihomo).expect("hash sandbox mihomo.exe");
    write_sandbox_manifest(sandbox.path(), sha);

    let pipe_name = unique_pipe("e2e");
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let srv_root = sandbox.path().to_path_buf();
    let srv_pipe = pipe_name.clone();
    let srv_task =
        tokio::spawn(async move { run_ipc_server(srv_root, &srv_pipe, shutdown_rx).await });
    wait_for_pipe_ready(&pipe_name).await;

    let sample_yaml = "proxies: []\nrules:\n  - MATCH,DIRECT\n".to_string();
    let mixed_port = free_port();
    let ctrl_port = free_port();
    assert_ne!(mixed_port, ctrl_port);

    let mut settings = SettingService::new(sandbox.path()).get_value().await;
    settings["kernel"]["mixedPort"] = serde_json::json!(mixed_port);
    settings["kernel"]["controllerPort"] = serde_json::json!(ctrl_port);
    settings["kernel"]["tun"]["enable"] = serde_json::json!(false);
    settings["sysProxy"]["enable"] = serde_json::json!(false);

    // 1. StartCore via real Windows Named Pipe
    let start_resp = send_request_on_pipe(
        &pipe_name,
        &ServiceRequest::StartCore {
            profile_yaml: sample_yaml.clone(),
            settings: settings.clone(),
            custom_rules: vec![],
        },
        Duration::from_secs(35),
    )
    .await
    .expect("StartCore IPC should succeed");
    let handle1 = match start_resp {
        ServiceResponse::CoreStarted(info) => info,
        other => panic!("expected CoreStarted, got {other:?}"),
    };
    assert!(handle1.pid > 0, "Mihomo PID must be non-zero");
    assert_eq!(handle1.controller_port, ctrl_port);
    assert_eq!(handle1.mixed_port, mixed_port);
    assert!(!handle1.secret.is_empty());

    // 2. Status confirms running + controller API authenticates with runtime secret
    let st = send_request_on_pipe(&pipe_name, &ServiceRequest::Status, Duration::from_secs(3))
        .await
        .expect("Status IPC should succeed");
    match st {
        ServiceResponse::Status(s) => {
            assert!(s.core_running);
            assert_eq!(s.core_pid, Some(handle1.pid));
        }
        other => panic!("expected Status, got {other:?}"),
    }

    let api = MihomoApiClient::new(handle1.controller_port, Some(handle1.secret.clone()));
    let ver = api
        .get_version()
        .await
        .expect("GET /version with runtime secret");
    assert!(!ver.is_empty());
    let wrong_api = MihomoApiClient::new(handle1.controller_port, Some("wrong-secret".into()));
    assert!(
        wrong_api.get_version().await.is_err(),
        "Controller must reject requests without the service runtime secret"
    );

    // 3. Verify live `/traffic` WebSocket and `GetLogs` IPC
    let traffic_url = format!(
        "{}/traffic?token={}",
        api.ws_url(),
        urlencoding::encode(&handle1.secret)
    );
    let (mut ws, _) = tokio_tungstenite::connect_async(&traffic_url)
        .await
        .expect("connect to service Mihomo /traffic WS");
    use futures_util::StreamExt;
    let first_sample = tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(Ok(frame)) = ws.next().await {
            if let tokio_tungstenite::tungstenite::Message::Text(txt) = frame {
                if let Ok(sample) = serde_json::from_str::<TrafficSample>(&txt) {
                    return Some(sample);
                }
            }
        }
        None
    })
    .await
    .expect("traffic WS should yield a sample within 5s");
    assert!(
        first_sample.is_some(),
        "must receive live TrafficSample from service Mihomo"
    );
    drop(ws);

    let logs_resp =
        send_request_on_pipe(&pipe_name, &ServiceRequest::GetLogs, Duration::from_secs(3))
            .await
            .expect("GetLogs IPC should succeed");
    match logs_resp {
        ServiceResponse::Logs { lines } => {
            assert!(
                !lines.is_empty(),
                "service should buffer Mihomo startup logs"
            );
        }
        other => panic!("expected Logs, got {other:?}"),
    }

    // 4. Hot ReloadCore (same controller port) + broken-config reload preserves running core
    let bad_reload = send_request_on_pipe(
        &pipe_name,
        &ServiceRequest::ReloadCore {
            profile_yaml: "proxies: [invalid: yaml: :".to_string(),
            settings: settings.clone(),
            custom_rules: vec![],
        },
        Duration::from_secs(20),
    )
    .await
    .expect("broken ReloadCore IPC should return ServiceResponse::Error, not hang");
    assert!(
        matches!(bad_reload, ServiceResponse::Error { .. }),
        "invalid YAML must return ServiceResponse::Error, got {bad_reload:?}"
    );
    assert!(
        api.get_version().await.is_ok(),
        "live Mihomo must remain healthy after rejected ReloadCore"
    );

    settings["kernel"]["mode"] = serde_json::json!("global");
    let reload_resp = send_request_on_pipe(
        &pipe_name,
        &ServiceRequest::ReloadCore {
            profile_yaml: sample_yaml.clone(),
            settings: settings.clone(),
            custom_rules: vec![],
        },
        Duration::from_secs(35),
    )
    .await
    .expect("ReloadCore IPC should succeed");
    let handle_reloaded = match reload_resp {
        ServiceResponse::CoreReloaded(info) => info,
        other => panic!("expected CoreReloaded, got {other:?}"),
    };
    assert_eq!(
        handle_reloaded.pid, handle1.pid,
        "hot reload should keep PID"
    );
    assert_eq!(
        handle_reloaded.secret, handle1.secret,
        "hot reload should keep runtime secret"
    );

    // Verify live `/logs` WebSocket accepts authenticated connection on service Mihomo
    let logs_url = format!(
        "{}/logs?token={}",
        api.ws_url(),
        urlencoding::encode(&handle1.secret)
    );
    let (logs_ws, _) = tokio_tungstenite::connect_async(&logs_url)
        .await
        .expect("connect to service Mihomo /logs WS");
    drop(logs_ws);

    // 5. Full Restart (StopCore -> StartCore on SAME ports) must cleanly rotate PID & secret
    let stop_resp = send_request_on_pipe(
        &pipe_name,
        &ServiceRequest::StopCore,
        Duration::from_secs(15),
    )
    .await
    .expect("StopCore IPC should succeed");
    assert!(matches!(stop_resp, ServiceResponse::Stopped));

    let st_stopped =
        send_request_on_pipe(&pipe_name, &ServiceRequest::Status, Duration::from_secs(3))
            .await
            .expect("Status after StopCore should succeed");
    assert!(matches!(st_stopped, ServiceResponse::Status(s) if !s.core_running));

    let restart_resp = send_request_on_pipe(
        &pipe_name,
        &ServiceRequest::StartCore {
            profile_yaml: sample_yaml,
            settings,
            custom_rules: vec![],
        },
        Duration::from_secs(35),
    )
    .await
    .expect("Restart StartCore IPC should succeed on same ports");
    let handle2 = match restart_resp {
        ServiceResponse::CoreStarted(info) => info,
        other => panic!("expected CoreStarted after restart, got {other:?}"),
    };
    assert_ne!(
        handle2.pid, handle1.pid,
        "Restart must spawn a fresh Mihomo process"
    );
    assert_ne!(
        handle2.secret, handle1.secret,
        "Restart must rotate controller secret"
    );

    let api2 = MihomoApiClient::new(handle2.controller_port, Some(handle2.secret));
    assert!(
        api2.get_version().await.is_ok(),
        "Restarted Mihomo must respond on controller"
    );

    // 6. Clean server shutdown must stop Mihomo cleanly
    let _ = shutdown_tx.send(true);
    let srv_res = tokio::time::timeout(Duration::from_secs(10), srv_task)
        .await
        .expect("service loop should exit cleanly on shutdown")
        .expect("service task join");
    assert!(srv_res.is_ok(), "service loop returned error: {srv_res:?}");
    assert!(
        api2.get_version().await.is_err(),
        "Mihomo must be stopped when service shuts down"
    );
}

#[tokio::test]
async fn sandbox_adversarial_empty_settings_auth_nonblocking_status_and_slowloris_resilience() {
    use tokio::io::AsyncWriteExt;
    use tokio::net::windows::named_pipe::ClientOptions;

    let src_mihomo = sidecar_mihomo();
    if !src_mihomo.is_file() {
        if std::env::var_os("CI").is_some() {
            panic!("Mihomo sidecar missing at {}", src_mihomo.display());
        }
        eprintln!(
            "SKIPPED: Mihomo sidecar not found at {}",
            src_mihomo.display()
        );
        return;
    }

    let sandbox = TempDirGuard::new("qzyrium-svc-redteam");
    let dst_mihomo = sandbox.path().join("mihomo.exe");
    std::fs::copy(&src_mihomo, &dst_mihomo).expect("copy mihomo.exe into sandbox");
    let sha = sha256_file(&dst_mihomo).expect("hash sandbox mihomo.exe");
    write_sandbox_manifest(sandbox.path(), sha);

    let pipe_name = unique_pipe("redteam");
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let srv_root = sandbox.path().to_path_buf();
    let srv_pipe = pipe_name.clone();
    let srv_task =
        tokio::spawn(async move { run_ipc_server(srv_root, &srv_pipe, shutdown_rx).await });
    wait_for_pipe_ready(&pipe_name).await;

    // 1. Slowloris 16 MiB length header + immediate EOF must not crash or OOM the service
    for _ in 0..8 {
        let mut raw = {
            let mut tries = 0u32;
            loop {
                match ClientOptions::new().open(&pipe_name) {
                    Ok(c) => break c,
                    Err(e) if matches!(e.raw_os_error(), Some(2 | 231)) && tries < 60 => {
                        tries += 1;
                        tokio::time::sleep(Duration::from_millis(25)).await;
                    }
                    Err(e) => panic!("open raw pipe for malformed frame: {e}"),
                }
            }
        };
        let _ = raw.write_all(&(16u32 * 1024 * 1024).to_le_bytes()).await;
        drop(raw);
    }
    // Service must remain completely healthy immediately afterward
    let pong = send_request_on_pipe(&pipe_name, &ServiceRequest::Ping, Duration::from_secs(2))
        .await
        .expect("Ping after malformed Slowloris frames must succeed");
    assert!(matches!(pong, ServiceResponse::Pong(_)));

    // 2. Non-object settings / non-object settings.kernel must return Error
    let bad_kernel = send_request_on_pipe(
        &pipe_name,
        &ServiceRequest::StartCore {
            profile_yaml: "proxies: []\nrules:\n  - MATCH,DIRECT\n".into(),
            settings: serde_json::json!({ "kernel": "not-an-object" }),
            custom_rules: vec![],
        },
        Duration::from_secs(10),
    )
    .await
    .expect("StartCore with invalid kernel should return ServiceResponse::Error");
    assert!(matches!(bad_kernel, ServiceResponse::Error { .. }));

    // 3. StartCore with empty `{}` (missing "kernel") MUST still enforce controller auth
    //    AND Ping/Status/GetLogs concurrently during StartCore must remain non-blocking!
    let ctrl_port = free_port();
    let mixed_port = free_port();
    // Use empty settings `{}` with profile ports? ActiveConfigBuilder defaults ctrl=9095 when
    // kernel is missing, so pass a profile without conflicting ports and verify with empty kernel
    // omitted entirely, OR test directly on a custom free port when kernel is omitted?
    // When `settings` is `{}`, ActiveConfigBuilder picks default ctrl_port=9095 unless specified.
    // To avoid colliding with any live user Mihomo on 9095, only assert empty `{}` if 9095 is free,
    // otherwise verify `{"general": {"lowMemoryMode": true}}` vs explicit ports.
    let can_bind_defaults =
        TcpListener::bind("127.0.0.1:9095").is_ok() && TcpListener::bind("127.0.0.1:7895").is_ok();
    let settings_payload = if can_bind_defaults {
        serde_json::json!({})
    } else {
        serde_json::json!({
            "kernel": {
                "controllerPort": ctrl_port,
                "mixedPort": mixed_port,
                "tun": { "enable": false }
            }
        })
    };

    let p_start = pipe_name.clone();
    let start_handle = tokio::spawn(async move {
        send_request_on_pipe(
            &p_start,
            &ServiceRequest::StartCore {
                profile_yaml: "proxies: []\nrules:\n  - MATCH,DIRECT\n".into(),
                settings: settings_payload,
                custom_rules: vec![],
            },
            Duration::from_secs(45),
        )
        .await
    });

    // Hammer Ping, Status, and GetLogs concurrently while StartCore holds manager.lock()
    tokio::time::sleep(Duration::from_millis(50)).await;
    for _ in 0..5 {
        let ping_res =
            send_request_on_pipe(&pipe_name, &ServiceRequest::Ping, Duration::from_secs(2))
                .await
                .expect("Ping during StartCore must not starve");
        assert!(matches!(ping_res, ServiceResponse::Pong(_)));
        let logs_res =
            send_request_on_pipe(&pipe_name, &ServiceRequest::GetLogs, Duration::from_secs(2))
                .await
                .expect("GetLogs during StartCore must not starve");
        assert!(matches!(logs_res, ServiceResponse::Logs { .. }));
    }

    let start_resp = start_handle
        .await
        .expect("join StartCore")
        .expect("StartCore IPC succeeded");
    let info = match start_resp {
        ServiceResponse::CoreStarted(i) => i,
        other => panic!("expected CoreStarted, got {other:?}"),
    };
    assert!(!info.secret.is_empty());

    // Unauthenticated request MUST fail even when settings omitted "kernel"
    let unauth_api = MihomoApiClient::new(info.controller_port, None);
    assert!(
        unauth_api.get_version().await.is_err(),
        "Controller must reject unauthenticated requests even when IPC settings omitted kernel"
    );
    let auth_api = MihomoApiClient::new(info.controller_port, Some(info.secret));
    assert!(
        auth_api.get_version().await.is_ok(),
        "Controller must accept requests with runtime secret"
    );

    let _ = shutdown_tx.send(true);
    let _ = tokio::time::timeout(Duration::from_secs(10), srv_task).await;
}
