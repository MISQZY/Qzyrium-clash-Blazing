#[cfg(windows)]
use anyhow::bail;
use anyhow::Result;
use tracing::info;

#[cfg(windows)]
fn system32_binary(name: &str) -> std::path::PathBuf {
    let root = std::env::var_os("SystemRoot")
        .or_else(|| std::env::var_os("WINDIR"))
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Windows"));
    root.join("System32").join(name)
}

#[cfg(windows)]
fn decode_windows_codepage(bytes: &[u8], codepage: u32) -> Option<String> {
    use windows::Win32::Globalization::{
        MultiByteToWideChar, MB_ERR_INVALID_CHARS, MULTI_BYTE_TO_WIDE_CHAR_FLAGS,
    };

    if bytes.is_empty() {
        return Some(String::new());
    }
    for flags in [MB_ERR_INVALID_CHARS, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0)] {
        // SAFETY: `bytes` is a valid slice; we first query the required UTF-16 code unit count
        // and then decode into a buffer of that exact size.
        let len = unsafe { MultiByteToWideChar(codepage, flags, bytes, None) };
        if len <= 0 {
            continue;
        }
        let mut wide = vec![0u16; len as usize];
        let written = unsafe { MultiByteToWideChar(codepage, flags, bytes, Some(&mut wide)) };
        if written > 0 {
            wide.truncate(written as usize);
            return Some(String::from_utf16_lossy(&wide));
        }
    }
    None
}

/// Decode console output from Windows utilities like `schtasks.exe`, which write localized
/// messages in the active OEM code page (e.g. CP866 on Russian Windows) rather than UTF-8.
#[cfg(windows)]
fn decode_windows_console_output(bytes: &[u8]) -> String {
    use windows::Win32::Globalization::{CP_ACP, CP_OEMCP};

    if bytes.is_empty() {
        return String::new();
    }
    if bytes.starts_with(&[0xFF, 0xFE]) && bytes.len() >= 2 {
        let units: Vec<u16> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    if bytes.is_ascii() {
        return String::from_utf8_lossy(bytes).into_owned();
    }
    decode_windows_codepage(bytes, CP_OEMCP)
        .or_else(|| std::str::from_utf8(bytes).ok().map(str::to_string))
        .or_else(|| decode_windows_codepage(bytes, CP_ACP))
        .unwrap_or_else(|| String::from_utf8_lossy(bytes).into_owned())
}

/// Write Task Scheduler XML as UTF-16LE with BOM to a temporary file and close the write handle
/// before returning `TempPath`. `schtasks.exe /Create /XML` opens the XML with `FILE_SHARE_READ`
/// only, so keeping `NamedTempFile` open causes `ERROR_SHARING_VIOLATION` on Windows.
#[cfg(windows)]
fn write_task_xml_temp(task_xml: &str) -> Result<tempfile::TempPath> {
    use std::io::Write;

    let mut tmp = tempfile::Builder::new().suffix(".xml").tempfile()?;
    let mut utf16 = Vec::with_capacity(2 + task_xml.len() * 2);
    utf16.extend_from_slice(&[0xFF, 0xFE]);
    for unit in task_xml.encode_utf16() {
        utf16.extend_from_slice(&unit.to_le_bytes());
    }
    tmp.write_all(&utf16)?;
    tmp.flush()?;
    Ok(tmp.into_temp_path())
}

#[cfg(any(windows, target_os = "macos"))]
fn xml_escape(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// Configure Windows autostart via HKCU Run registry key or elevated Scheduled Task
/// (using XML so battery & 72h execution time limits never kill the VPN).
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
        let args = if silent { "--silent" } else { "" };
        let cmd_val = if silent {
            format!("\"{}\" --silent", exe_str)
        } else {
            format!("\"{}\"", exe_str)
        };
        let schtasks = system32_binary("schtasks.exe");

        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let (run_key, _) = hkcu.create_subkey_with_flags(
            r"Software\Microsoft\Windows\CurrentVersion\Run",
            KEY_SET_VALUE,
        )?;

        // Clean existing scheduled task first; fail cleanly if an elevated task exists and we lack privileges to remove it
        let del_out = Command::new(&schtasks)
            .args(["/Delete", "/TN", crate::PRODUCT_NAME, "/F"])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        let task_still_exists = Command::new(&schtasks)
            .args(["/Query", "/TN", crate::PRODUCT_NAME])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .is_ok_and(|o| o.status.success());
        if task_still_exists && !del_out.is_ok_and(|o| o.status.success()) {
            bail!(
                "Administrator privileges are required to remove the existing elevated startup task"
            );
        }

        if !enabled {
            let _ = run_key.delete_value(crate::PRODUCT_NAME);
            info!("Windows autostart disabled");
            return Ok(());
        }

        // Only register a HighestAvailable scheduled task if the executable resides in an
        // admin-protected directory (prevents LPE from user-writable install locations).
        // When installed in a user-chosen folder, HKCU Run + QzyriumTunService starts TUN safely without UAC.
        let can_register_elevated_task =
            as_admin && qzyrium_service::security::is_path_admin_protected(&exe);
        if as_admin && !can_register_elevated_task {
            info!(
                "Executable is in a user-writable folder; using safe HKCU Run autostart (QzyriumTunService handles TUN without UAC)"
            );
        }

        if can_register_elevated_task {
            if !crate::elevation::is_elevated() {
                bail!("Administrator privileges are required to register an elevated startup task");
            }
            let _ = run_key.delete_value(crate::PRODUCT_NAME);
            let args_xml = if args.is_empty() {
                String::new()
            } else {
                format!("<Arguments>{}</Arguments>", xml_escape(args))
            };
            let task_xml = format!(
                r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
      <Delay>PT3S</Delay>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>true</AllowHardTerminate>
    <StartWhenAvailable>true</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <Hidden>false</Hidden>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>7</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{}</Command>
      {}
    </Exec>
  </Actions>
</Task>"#,
                xml_escape(&exe_str),
                args_xml
            );
            let tmp_path = write_task_xml_temp(&task_xml)?;
            let out = Command::new(&schtasks)
                .arg("/Create")
                .arg("/TN")
                .arg(crate::PRODUCT_NAME)
                .arg("/XML")
                .arg(&*tmp_path)
                .arg("/F")
                .creation_flags(CREATE_NO_WINDOW)
                .output()?;
            if out.status.success() {
                info!("Windows elevated autostart task registered (XML)");
            } else {
                let stderr = decode_windows_console_output(&out.stderr);
                let stdout = decode_windows_console_output(&out.stdout);
                let err = if !stderr.trim().is_empty() {
                    stderr
                } else {
                    stdout
                };
                bail!("Failed to create elevated startup task: {}", err.trim());
            }
        } else {
            run_key.set_value(crate::PRODUCT_NAME, &cmd_val)?;
            info!("Windows HKCU Run autostart enabled");
        }
    }
    #[cfg(target_os = "macos")]
    {
        let _ = as_admin;
        let home = std::env::var_os("HOME")
            .map(std::path::PathBuf::from)
            .ok_or_else(|| anyhow::anyhow!("HOME environment variable not set"))?;
        let agents_dir = home.join("Library").join("LaunchAgents");
        let plist_path = agents_dir.join("com.misqzy.qzyrium.clash.blaze.plist");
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
        let plist = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>com.misqzy.qzyrium.clash.blaze</string>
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
    }
    #[cfg(target_os = "linux")]
    {
        let _ = as_admin;
        let config_dir = std::env::var_os("XDG_CONFIG_HOME")
            .map(std::path::PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| {
                std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config"))
            })
            .ok_or_else(|| anyhow::anyhow!("HOME environment variable not set"))?;
        let autostart_dir = config_dir.join("autostart");
        let desktop_path = autostart_dir.join("qzyrium-clash-blaze.desktop");
        if !enabled {
            let _ = std::fs::remove_file(&desktop_path);
            info!("Linux XDG autostart disabled");
            return Ok(());
        }
        std::fs::create_dir_all(&autostart_dir)?;
        let exe = std::env::current_exe()?;
        let escaped_exe = exe
            .to_string_lossy()
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('%', "%%");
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
    }
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    {
        let _ = (enabled, as_admin, silent);
    }
    Ok(())
}

#[cfg(windows)]
fn xml_unescape(input: &str) -> String {
    input
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

#[cfg(windows)]
fn decode_schtasks_xml(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xFF, 0xFE]) && bytes.len() >= 2 {
        let units: Vec<u16> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

#[cfg(windows)]
fn extract_xml_tag(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let rest = &xml[start..];
    let end = rest.find(&close)?;
    Some(xml_unescape(rest[..end].trim()))
}

#[cfg(windows)]
fn normalized_win_path(path: &str) -> String {
    path.trim()
        .trim_matches('"')
        .trim_start_matches(r"\\?\")
        .replace('/', "\\")
        .to_ascii_lowercase()
}

/// If an existing Windows autostart entry (HKCU `Run` or elevated Scheduled Task) still points
/// to the legacy `qzyrium-vpn.exe` in the same installation directory, seamlessly update it to
/// the current executable path (`Qzyrium - Clash (Blaze).exe`) while preserving `--silent`.
pub fn refresh_auto_start_exe_path() {
    #[cfg(windows)]
    {
        if std::env::args_os().skip(1).any(|a| a == "--portable")
            || std::env::var_os("QZYRIUM_USER_DATA").is_some_and(|v| !v.is_empty())
        {
            return;
        }
        use std::os::windows::process::CommandExt;
        use std::process::Command;
        use winreg::enums::*;
        use winreg::RegKey;

        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        let Some(install_dir) = exe.parent() else {
            return;
        };
        let legacy_norm = normalized_win_path(&install_dir.join("qzyrium-vpn.exe").to_string_lossy());
        let current_norm = normalized_win_path(&exe.to_string_lossy());
        if legacy_norm == current_norm {
            return;
        }

        // 1. Migrate HKCU Run autostart entry if present.
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        if let Ok(run_key) = hkcu.open_subkey_with_flags(
            r"Software\Microsoft\Windows\CurrentVersion\Run",
            KEY_READ | KEY_SET_VALUE,
        ) {
            if let Ok(existing) = run_key.get_value::<String, _>(crate::PRODUCT_NAME) {
                if existing.to_ascii_lowercase().contains(&legacy_norm) {
                    let silent = existing.contains("--silent");
                    let exe_str = exe.to_string_lossy();
                    let updated = if silent {
                        format!("\"{exe_str}\" --silent")
                    } else {
                        format!("\"{exe_str}\"")
                    };
                    let _ = run_key.set_value(crate::PRODUCT_NAME, &updated);
                    info!("Migrated Windows HKCU Run autostart entry to {}", exe_str);
                }
            }
        }

        // 2. Migrate elevated Scheduled Task autostart entry when running as Administrator.
        if crate::elevation::is_elevated() {
            const CREATE_NO_WINDOW: u32 = 0x08000000;
            let schtasks = system32_binary("schtasks.exe");
            if let Ok(out) = Command::new(&schtasks)
                .args(["/Query", "/TN", crate::PRODUCT_NAME, "/XML"])
                .creation_flags(CREATE_NO_WINDOW)
                .output()
            {
                if out.status.success() {
                    let xml = decode_schtasks_xml(&out.stdout);
                    if let Some(cmd) = extract_xml_tag(&xml, "Command") {
                        if normalized_win_path(&cmd) == legacy_norm {
                            let silent = extract_xml_tag(&xml, "Arguments")
                                .is_some_and(|a| a.contains("--silent"));
                            if set_auto_start(true, true, silent).is_ok() {
                                info!(
                                    "Migrated Windows elevated autostart task to {}",
                                    exe.display()
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn parses_legacy_autostart_task_xml() {
        let xml = r#"<?xml version="1.0" encoding="UTF-16"?>
<Task><Actions><Exec>
  <Command>C:\Users\Test\AppData\Local\Programs\Qzyrium - Clash (Blaze)\qzyrium-vpn.exe</Command>
  <Arguments>--silent</Arguments>
</Exec></Actions></Task>"#;
        let mut utf16 = vec![0xFF, 0xFE];
        for u in xml.encode_utf16() {
            utf16.extend_from_slice(&u.to_le_bytes());
        }
        let decoded = decode_schtasks_xml(&utf16);
        let cmd = extract_xml_tag(&decoded, "Command").unwrap();
        let args = extract_xml_tag(&decoded, "Arguments").unwrap();
        assert_eq!(
            normalized_win_path(&cmd),
            r"c:\users\test\appdata\local\programs\qzyrium - clash (blaze)\qzyrium-vpn.exe"
        );
        assert!(args.contains("--silent"));
    }

    #[test]
    fn decodes_cp866_schtasks_error_without_mojibake() {
        // Exact CP866 bytes emitted by Russian Windows `schtasks.exe`:
        // "ОШИБКА: Отказано в доступе."
        let cp866_access_denied: &[u8] = &[
            0x8E, 0x98, 0x88, 0x81, 0x8A, 0x80, 0x3A, 0x20, 0x8E, 0xE2, 0xAA, 0xA0, 0xA7, 0xA0,
            0xAD, 0xAE, 0x20, 0xA2, 0x20, 0xA4, 0xAE, 0xE1, 0xE2, 0xE3, 0xAF, 0xA5, 0x2E,
        ];
        // Prove the old UTF-8 decoding produces U+FFFD replacement mojibake
        assert!(String::from_utf8_lossy(cp866_access_denied).contains('\u{FFFD}'));
        assert_eq!(
            decode_windows_codepage(cp866_access_denied, 866).as_deref(),
            Some("ОШИБКА: Отказано в доступе.")
        );
    }

    #[test]
    fn schtasks_xml_tempfile_closed_before_import() {
        use std::io::Write;
        use std::os::windows::process::CommandExt;
        use std::process::Command;

        const CREATE_NO_WINDOW: u32 = 0x08000000;
        let schtasks = system32_binary("schtasks.exe");
        let user = match (std::env::var("USERDOMAIN"), std::env::var("USERNAME")) {
            (Ok(d), Ok(u)) if !d.is_empty() && !u.is_empty() => format!(r"{d}\{u}"),
            (_, Ok(u)) if !u.is_empty() => u,
            _ => return,
        };
        let task_name = format!("QzyriumStartupTest-{}", std::process::id());
        let task_xml = format!(
            r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
      <Delay>PT3S</Delay>
      <UserId>{user}</UserId>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>{user}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>LeastPrivilege</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>C:\Windows\System32\cmd.exe</Command>
      <Arguments>/c exit 0</Arguments>
    </Exec>
  </Actions>
</Task>"#,
            user = xml_escape(&user)
        );

        // 1. Reproduce the previous bug: keeping NamedTempFile open fails with sharing violation
        let mut open_tmp = tempfile::Builder::new().suffix(".xml").tempfile().unwrap();
        let mut utf16 = Vec::with_capacity(2 + task_xml.len() * 2);
        utf16.extend_from_slice(&[0xFF, 0xFE]);
        for unit in task_xml.encode_utf16() {
            utf16.extend_from_slice(&unit.to_le_bytes());
        }
        open_tmp.write_all(&utf16).unwrap();
        open_tmp.flush().unwrap();
        let open_out = Command::new(&schtasks)
            .arg("/Create")
            .arg("/TN")
            .arg(&task_name)
            .arg("/XML")
            .arg(open_tmp.path())
            .arg("/F")
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .unwrap();
        assert!(
            !open_out.status.success(),
            "open NamedTempFile should trigger schtasks sharing violation"
        );
        let decoded_err = decode_windows_console_output(&open_out.stderr);
        assert!(
            !decoded_err.contains('\u{FFFD}') && !decoded_err.trim().is_empty(),
            "decoded schtasks error should be readable without U+FFFD: {decoded_err:?}"
        );
        drop(open_tmp);

        // 2. Verify the fix: write_task_xml_temp closes the handle via into_temp_path()
        let closed_path = write_task_xml_temp(&task_xml).unwrap();
        let closed_out = Command::new(&schtasks)
            .arg("/Create")
            .arg("/TN")
            .arg(&task_name)
            .arg("/XML")
            .arg(&*closed_path)
            .arg("/F")
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .unwrap();
        // Clean up the sandbox task regardless of assertion outcome
        let _ = Command::new(&schtasks)
            .args(["/Delete", "/TN", &task_name, "/F"])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        assert!(
            closed_out.status.success(),
            "closed TempPath XML should succeed in schtasks: stderr={:?}, stdout={:?}",
            decode_windows_console_output(&closed_out.stderr),
            decode_windows_console_output(&closed_out.stdout)
        );
    }
}
