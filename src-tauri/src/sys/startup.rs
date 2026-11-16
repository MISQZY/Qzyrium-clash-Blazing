use anyhow::Result;
use std::process::Command;
use tauri::AppHandle;
use tauri_plugin_autostart::ManagerExt;
use tracing::{info, warn};

pub async fn apply_startup_settings(app: &AppHandle, auto_start: bool) -> Result<()> {
    let autolaunch = app.autolaunch();
    let current_enabled = autolaunch.is_enabled().unwrap_or(false);

    if auto_start != current_enabled {
        if auto_start {
            autolaunch.enable()?;
            info!("Autostart enabled via autolaunch plugin");
        } else {
            autolaunch.disable()?;
            info!("Autostart disabled via autolaunch plugin");
        }
    }

    #[cfg(windows)]
    let _ = remove_legacy_startup_tasks().await;

    Ok(())
}

#[cfg(windows)]
pub async fn remove_legacy_startup_tasks() -> Result<()> {
    let output = Command::new("schtasks.exe")
        .args(["/query", "/fo", "csv", "/nh"])
        .output();

    let out = match output {
        Ok(o) => o,
        Err(e) => {
            warn!("Could not query scheduled tasks: {e}");
            return Ok(());
        }
    };

    let stdout = String::from_utf8_lossy(&out.stdout);
    let re = regex::Regex::new(r#"(?i)^"(\\?Qzyrium-clash-Startup-S-\d+(?:-\d+)+)""#).unwrap();

    for line in stdout.lines() {
        if let Some(caps) = re.captures(line) {
            let task_name = &caps[1];
            let del_res = Command::new("schtasks.exe")
                .args(["/delete", "/tn", task_name, "/f"])
                .output();
            if let Ok(res) = del_res {
                if res.status.success() {
                    info!("Removed legacy startup scheduled task: {task_name}");
                } else {
                    warn!("Failed to delete legacy scheduled task {task_name}");
                }
            }
        }
    }

    Ok(())
}
