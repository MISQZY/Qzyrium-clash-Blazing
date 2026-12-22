#[cfg(windows)]
mod windows;

use anyhow::Result;
#[cfg(any(target_os = "macos", target_os = "linux"))]
use tracing::info;

#[cfg(any(windows, target_os = "macos"))]
pub(super) fn xml_escape(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

#[cfg(target_os = "macos")]
fn set_auto_start_macos(enabled: bool, silent: bool) -> Result<()> {
    let home = std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .ok_or_else(|| anyhow::anyhow!("HOME environment variable not set"))?;
    let agents_dir = home.join("Library").join("LaunchAgents");
    let plist_path = agents_dir.join(format!("{}.plist", crate::APP_ID));
    if !enabled {
        let _ = std::fs::remove_file(&plist_path);
        info!("macOS LaunchAgent autostart disabled");
        return Ok(());
    }
    std::fs::create_dir_all(&agents_dir)?;
    let exe = std::env::current_exe()?;
    let exe_str = exe.to_string_lossy();
    let silent_arg = if silent {
        "\n    <string>--silent</string>"
    } else {
        ""
    };
    let exe_escaped = xml_escape(&exe_str);
    let app_id = crate::APP_ID;
    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{app_id}</string>
  <key>ProgramArguments</key>
  <array>
    <string>{exe_escaped}</string>{silent_arg}
  </array>
  <key>RunAtLoad</key>
  <true/>
</dict>
</plist>
"#
    );
    std::fs::write(&plist_path, plist)?;
    info!("macOS LaunchAgent autostart enabled");
    Ok(())
}

#[cfg(any(target_os = "linux", test))]
fn escape_xdg_exec_path(raw: &str) -> Result<String> {
    if raw.contains(['\r', '\n', '\0']) {
        anyhow::bail!("Autostart executable path contains forbidden control characters");
    }
    Ok(raw
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('$', "\\$")
        .replace('`', "\\`")
        .replace('%', "%%"))
}

#[cfg(target_os = "linux")]
fn set_auto_start_linux(enabled: bool, silent: bool) -> Result<()> {
    let config_dir = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")))
        .ok_or_else(|| anyhow::anyhow!("HOME environment variable not set"))?;
    let autostart_dir = config_dir.join("autostart");
    let desktop_path = autostart_dir.join("qzyrium-clash-blaze.desktop");
    if !enabled {
        let _ = std::fs::remove_file(&desktop_path);
        info!("Linux XDG autostart disabled");
        return Ok(());
    }
    std::fs::create_dir_all(&autostart_dir)?;
    let exe = match std::env::var_os("APPIMAGE")
        .map(std::path::PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty() && p.is_file())
    {
        Some(appimage) => appimage,
        None => std::env::current_exe()?,
    };
    let escaped_exe = escape_xdg_exec_path(&exe.to_string_lossy())?;
    let exec_line = if silent {
        format!("\"{}\" --silent", escaped_exe)
    } else {
        format!("\"{}\"", escaped_exe)
    };
    let entry = format!(
        "[Desktop Entry]\nType=Application\nName={}\nExec={}\nX-GNOME-Autostart-enabled=true\n",
        crate::PRODUCT_NAME,
        exec_line
    );
    std::fs::write(&desktop_path, entry)?;
    info!("Linux XDG autostart enabled");
    Ok(())
}

/// Configure OS autostart (Windows HKCU Run / elevated Scheduled Task XML, macOS LaunchAgent,
/// or Linux XDG `.desktop` entry).
pub fn set_auto_start(enabled: bool, as_admin: bool, silent: bool) -> Result<()> {
    #[cfg(windows)]
    {
        windows::set_auto_start_windows(enabled, as_admin, silent)
    }
    #[cfg(target_os = "macos")]
    {
        let _ = as_admin;
        set_auto_start_macos(enabled, silent)
    }
    #[cfg(target_os = "linux")]
    {
        let _ = as_admin;
        set_auto_start_linux(enabled, silent)
    }
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    {
        let _ = (enabled, as_admin, silent);
        Ok(())
    }
}

/// If an existing Windows autostart entry (HKCU `Run` or elevated Scheduled Task) still points
/// to the legacy `qzyrium-vpn.exe` in the same installation directory, seamlessly update it to
/// the current executable path (`Qzyrium - Clash (Blaze).exe`) while preserving `--silent`.
pub fn refresh_auto_start_exe_path() {
    #[cfg(windows)]
    windows::refresh_auto_start_exe_path();
}

#[cfg(test)]
mod tests {
    use super::escape_xdg_exec_path;

    #[test]
    fn escapes_xdg_exec_metacharacters() {
        assert_eq!(
            escape_xdg_exec_path(r#"/opt/app "1"/$HOME/`id`/100%\bin"#).unwrap(),
            r#"/opt/app \"1\"/\$HOME/\`id\`/100%%\\bin"#
        );
    }
}
