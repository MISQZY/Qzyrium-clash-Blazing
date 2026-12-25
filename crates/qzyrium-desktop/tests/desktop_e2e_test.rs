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
