use anyhow::Result;
use tracing::{info, warn};

/// Configure Windows autostart via HKCU Run registry key or elevated Scheduled Task.
pub fn set_auto_start(enabled: bool, as_admin: bool, silent: bool) -> Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use std::process::Command;
        use winreg::enums::*;
        use winreg::RegKey;

        const CREATE_NO_WINDOW: u32 = 0x08000000;
        let exe = std::env::current_exe()?;
        let exe_str = exe.to_string_lossy().to_string();
        let args = if silent { " --silent" } else { "" };
        let cmd_val = format!("\"{}\"{}", exe_str, args);

        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let run_key = hkcu.open_subkey_with_flags(
            r"Software\Microsoft\Windows\CurrentVersion\Run",
            KEY_SET_VALUE,
        )?;

        // Always clean existing scheduled task first
        let _ = Command::new("schtasks")
            .args(["/Delete", "/TN", "QzyriumVPN", "/F"])
            .creation_flags(CREATE_NO_WINDOW)
            .output();

        if !enabled {
            let _ = run_key.delete_value("QzyriumVPN");
            info!("Windows autostart disabled");
            return Ok(());
        }

        if as_admin {
            let _ = run_key.delete_value("QzyriumVPN");
            let out = Command::new("schtasks")
                .args([
                    "/Create",
                    "/RL",
                    "HIGHEST",
                    "/SC",
                    "ONLOGON",
                    "/TN",
                    "QzyriumVPN",
                    "/TR",
                    &cmd_val,
                    "/F",
                ])
                .creation_flags(CREATE_NO_WINDOW)
                .output();
            match out {
                Ok(o) if o.status.success() => {
                    info!("Windows elevated autostart task registered");
                }
                _ => {
                    warn!("Failed to create elevated startup task; falling back to HKCU Run");
                    run_key.set_value("QzyriumVPN", &cmd_val)?;
                }
            }
        } else {
            run_key.set_value("QzyriumVPN", &cmd_val)?;
            info!("Windows HKCU Run autostart enabled");
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (enabled, as_admin, silent);
    }
    Ok(())
}
