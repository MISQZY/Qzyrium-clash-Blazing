use qzyrium_core::{ActiveConfigBuilder, MihomoApiClient};
use qzyrium_desktop::{ensure_child_job, MihomoSupervisor};
use std::fs;
use std::path::Path;
use std::time::Duration;
use tempfile::tempdir;

#[test]
fn test_windows_job_object_initialization() {
    let result = ensure_child_job();
    assert!(result.is_ok(), "Windows Job Object must initialize cleanly");
}

#[tokio::test]
async fn test_desktop_runtime_lifecycle() {
    let tmp = tempdir().expect("create tempdir");
    let work_dir = tmp.path();
    let config_path = work_dir.join("test_config.yaml");

    let mixed_port = 17895;
    let controller_port = 19095;

    let builder = ActiveConfigBuilder::new(mixed_port, controller_port, None, false);
    let sample_yaml = "proxies:\n  - name: DIRECT\n    type: direct\nrules:\n  - MATCH,DIRECT\n";
    let rendered = builder.render(sample_yaml).expect("render config");
    fs::write(&config_path, rendered).expect("write config");

    let supervisor = MihomoSupervisor::new();
    let binary = Path::new("resources/sidecar/mihomo.exe");

    if binary.exists() {
        let start_res = supervisor.start(work_dir, &config_path).await;
        assert!(start_res.is_ok(), "Mihomo sidecar should start");

        // Wait for Mihomo to bind controller port
        tokio::time::sleep(Duration::from_millis(1500)).await;

        let client = MihomoApiClient::new(controller_port, None);
        if let Ok(version) = client.get_version().await {
            println!("Mihomo core responded with version: {}", version);
            assert!(!version.is_empty());
        }

        assert!(supervisor.is_running().await, "Supervisor should report core running");

        supervisor.stop().await.expect("stop supervisor");
        assert!(!supervisor.is_running().await, "Core should be stopped");
    }
}
