use crate::core::MihomoApiClient;
use serde_json::Value;
use std::path::Path;
use std::process::Command;

pub struct CoreService;

impl CoreService {
    pub async fn get_version(api_client: &MihomoApiClient, is_running: bool, binary_path: &Path) -> Value {
        if is_running {
            if let Ok(ver) = api_client.get_version().await {
                return ver;
            }
        }

        let mut command = tokio::process::Command::new(binary_path);
        command.arg("-v").kill_on_drop(true);
        #[cfg(windows)]
        command.creation_flags(0x08000000);
        if let Ok(Ok(output)) = tokio::time::timeout(std::time::Duration::from_secs(5), command.output()).await {
            if output.status.success() {
                return serde_json::json!({"version": Self::parse_version_string(&String::from_utf8_lossy(&output.stdout)), "meta": true, "premium": true});
            }
        }

        serde_json::json!({
            "version": "unknown",
            "meta": true,
            "premium": true
        })
    }

    pub fn parse_version_string(raw: &str) -> String {
        // e.g. "Mihomo Meta v1.19.33 windows amd64 with go1.26.10 ..."
        for part in raw.split_whitespace() {
            if part.starts_with('v') && part.chars().nth(1).map_or(false, |c| c.is_ascii_digit()) {
                return part.trim_start_matches('v').to_string();
            }
        }
        raw.lines().next().unwrap_or("unknown").trim().to_string()
    }

    pub fn get_core_info(binary_path: &Path) -> Value {
        let version = if binary_path.exists() {
            if let Ok(output) = Command::new(binary_path).arg("-v").output() {
                let stdout = String::from_utf8_lossy(&output.stdout);
                Self::parse_version_string(&stdout)
            } else {
                "unknown".to_string()
            }
        } else {
            "unknown".to_string()
        };

        serde_json::json!({
            "channel": "stable",
            "currentVersion": version,
            "latestVersion": version
        })
    }

    pub async fn check_core_update() -> Value {
        serde_json::json!({
            "status": "idle",
            "updateAvailable": false
        })
    }
}
