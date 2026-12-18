use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::Path;
#[cfg(any(windows, test))]
use std::path::PathBuf;
use tracing::{info, warn};

#[cfg(windows)]
use winreg::enums::*;
#[cfg(windows)]
use winreg::RegKey;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct ProxyRecoverySnapshot {
    #[cfg_attr(not(windows), allow(dead_code))]
    proxy_enable: Option<u32>,
    proxy_server: Option<String>,
    proxy_override: Option<String>,
    auto_config_url: Option<String>,
}

#[cfg(any(windows, test))]
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Recovery {
    original: ProxyRecoverySnapshot,
    applied: ProxyRecoverySnapshot,
    #[serde(default)]
    owner_pid: Option<u32>,
}

#[cfg(any(windows, test))]
fn journal_path(dir: &Path) -> PathBuf {
    dir.join("system-proxy-recovery.json")
}

// No journal means that this process does not own the proxy settings.
// Reject corrupted snapshots without touching the live configuration.
#[cfg(any(windows, test))]
fn read_journal(dir: &Path) -> Result<Option<Recovery>> {
    match std::fs::read(journal_path(dir)) {
        Ok(data) => match serde_json::from_slice(&data) {
            Ok(journal) => Ok(Some(journal)),
            Err(e) => {
                // Older releases stored only the original proxy, without proof of
                // ownership. Preserve those files for manual recovery.
                let archive = dir.join(format!(
                    "system-proxy-recovery-{}.bak",
                    chrono::Utc::now().timestamp_micros()
                ));
                std::fs::rename(journal_path(dir), &archive)?;
                warn!("Unverified system proxy snapshot at {archive:?}: {e}");
                Ok(None)
            }
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

#[cfg(any(windows, test))]
fn save_journal(dir: &Path, recovery: &Recovery) -> Result<()> {
    qzyrium_core::atomic::write_atomic(&journal_path(dir), &serde_json::to_vec(recovery)?, false)
}

#[cfg(any(windows, test))]
fn norm_opt(val: &Option<String>) -> Option<&str> {
    val.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

/// Semantic ownership match: tolerates Windows normalizing empty `AutoConfigURL` or `ProxyOverride`
/// while never overwriting a proxy owned by another application.
#[cfg(any(windows, test))]
fn is_owned_by_journal(applied: &ProxyRecoverySnapshot, current: &ProxyRecoverySnapshot) -> bool {
    if applied == current {
        return true;
    }
    if applied.proxy_enable == Some(1)
        && current.proxy_enable == Some(1)
        && norm_opt(&applied.proxy_server).is_some()
        && norm_opt(&applied.proxy_server) == norm_opt(&current.proxy_server)
    {
        return true;
    }
    if let Some(applied_pac) = norm_opt(&applied.auto_config_url) {
        if norm_opt(&current.auto_config_url) == Some(applied_pac) {
            return true;
        }
    }
    false
}

#[cfg(windows)]
struct SysProxyMutexGuard(windows::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl SysProxyMutexGuard {
    fn acquire() -> Option<Self> {
        use windows::core::w;
        use windows::Win32::Foundation::{WAIT_ABANDONED, WAIT_OBJECT_0};
        use windows::Win32::System::Threading::{CreateMutexW, WaitForSingleObject};
        unsafe {
            let Ok(h) = CreateMutexW(None, false, w!("Local\\QzyriumSysProxyLock")) else {
                return None;
            };
            let wait = WaitForSingleObject(h, 5000);
            if wait == WAIT_OBJECT_0 || wait == WAIT_ABANDONED {
                Some(Self(h))
            } else {
                let _ = windows::Win32::Foundation::CloseHandle(h);
                None
            }
        }
    }
}

#[cfg(windows)]
impl Drop for SysProxyMutexGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = windows::Win32::System::Threading::ReleaseMutex(self.0);
            let _ = windows::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

fn restore(
    dir: &Path,
    current: &ProxyRecoverySnapshot,
    expected_owner_pid: Option<u32>,
    write: impl FnOnce(&ProxyRecoverySnapshot) -> Result<()>,
) -> Result<bool> {
    let Some(recovery) = read_journal(dir)? else {
        return Ok(false);
    };
    if let Some(expected_pid) = expected_owner_pid {
        if recovery.owner_pid.is_some_and(|pid| pid != expected_pid) {
            // Another live instance (e.g. elevated replacement) now owns the journal.
            return Ok(false);
        }
    }
    let owned = is_owned_by_journal(&recovery.applied, current);
    if owned {
        write(&recovery.original)?;
    }
    // A user or another application has changed the proxy. Do not overwrite it.
    std::fs::remove_file(journal_path(dir))?;
    Ok(owned)
}

#[cfg(windows)]
fn optional<T>(value: std::io::Result<T>) -> Result<Option<T>> {
    match value {
        Ok(x) => Ok(Some(x)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

#[cfg(windows)]
impl ProxyRecoverySnapshot {
    fn read(settings: &RegKey) -> Result<Self> {
        Ok(Self {
            proxy_enable: optional(settings.get_value("ProxyEnable"))?,
            proxy_server: optional(settings.get_value("ProxyServer"))?,
            proxy_override: optional(settings.get_value("ProxyOverride"))?,
            auto_config_url: optional(settings.get_value("AutoConfigURL"))?,
        })
    }

    fn write(&self, settings: &RegKey) -> Result<()> {
        for (name, value) in [
            ("ProxyServer", &self.proxy_server),
            ("ProxyOverride", &self.proxy_override),
            ("AutoConfigURL", &self.auto_config_url),
        ] {
            if let Some(value) = value {
                settings.set_value(name, value)?;
            } else {
                optional(settings.delete_value(name))?;
            }
        }
        if let Some(value) = self.proxy_enable {
            settings.set_value("ProxyEnable", &value)?;
        } else {
            optional(settings.delete_value("ProxyEnable"))?;
        }
        Ok(())
    }
}

pub struct DesktopSysProxy;

impl DesktopSysProxy {
    pub fn set_proxy(enable: bool, host: &str, port: u16) -> Result<()> {
        Self::apply_manual(enable, host, port, &[], None)
    }

    pub fn apply_manual(
        enable: bool,
        host: &str,
        port: u16,
        bypass: &[String],
        recovery_dir: Option<&Path>,
    ) -> Result<()> {
        let host_trimmed = host.trim();
        let proxy_endpoint = if host_trimmed.contains(':') && !host_trimmed.starts_with('[') {
            format!("[{host_trimmed}]:{port}")
        } else {
            format!("{host_trimmed}:{port}")
        };
        Self::apply(enable, recovery_dir, |target| {
            target.proxy_enable = Some(1);
            target.proxy_server = Some(proxy_endpoint);
            target.proxy_override = Some(if bypass.is_empty() {
                "localhost;127.*;10.*;172.16.*;172.17.*;172.18.*;172.19.*;172.20.*;172.21.*;172.22.*;172.23.*;172.24.*;172.25.*;172.26.*;172.27.*;172.28.*;172.29.*;172.30.*;172.31.*;192.168.*;<local>".to_owned()
            } else {
                bypass.join(";")
            });
            target.auto_config_url = None;
        })
    }

    pub fn apply_pac(enable: bool, pac_url: &str, recovery_dir: Option<&Path>) -> Result<()> {
        Self::apply(enable, recovery_dir, |target| {
            target.proxy_enable = Some(0);
            target.auto_config_url = Some(pac_url.to_owned());
        })
    }

    /// Restore the system proxy only if the recovery journal still belongs to `owner_pid`.
    /// Prevents a dying process's crash-recovery watchdog from overwriting a newly launched
    /// (e.g. UAC-elevated) replacement instance's proxy settings.
    pub fn restore_if_owned_by(owner_pid: u32, recovery_dir: Option<&Path>) -> Result<bool> {
        #[cfg(windows)]
        {
            let _ipc_lock = SysProxyMutexGuard::acquire();
            let default_dir;
            let dir = match recovery_dir {
                Some(dir) => dir,
                None => {
                    default_dir =
                        PathBuf::from(std::env::var("APPDATA")?).join(crate::PRODUCT_NAME);
                    &default_dir
                }
            };
            if !journal_path(dir).try_exists()? {
                return Ok(false);
            }
            let settings = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(
                r"Software\Microsoft\Windows\CurrentVersion\Internet Settings",
                KEY_READ | KEY_SET_VALUE,
            )?;
            let current = ProxyRecoverySnapshot::read(&settings)?;
            let restored = restore(dir, &current, Some(owner_pid), |original| {
                if let Err(e) = original.write(&settings) {
                    current.write(&settings)?;
                    return Err(e);
                }
                Ok(())
            })?;
            if restored {
                info!(
                    "Restored previous Windows system proxy settings (watchdog for PID {})",
                    owner_pid
                );
                Self::flush_dns_async();
                Self::notify_wininet();
            }
            Ok(restored)
        }
        #[cfg(not(windows))]
        {
            let _ = (owner_pid, recovery_dir);
            Ok(false)
        }
    }

    #[cfg(target_os = "macos")]
    fn apply(
        enable: bool,
        _: Option<&Path>,
        configure: impl FnOnce(&mut ProxyRecoverySnapshot),
    ) -> Result<()> {
        let mut target = ProxyRecoverySnapshot::default();
        configure(&mut target);

        let list = std::process::Command::new("networksetup")
            .arg("-listallnetworkservices")
            .output()?;
        let stdout = String::from_utf8_lossy(&list.stdout);
        let services: Vec<&str> = stdout
            .lines()
            .skip(1)
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.starts_with('*'))
            .collect();

        for svc in services {
            if !enable {
                let _ = std::process::Command::new("networksetup")
                    .args(["-setwebproxystate", svc, "off"])
                    .output();
                let _ = std::process::Command::new("networksetup")
                    .args(["-setsecurewebproxystate", svc, "off"])
                    .output();
                let _ = std::process::Command::new("networksetup")
                    .args(["-setsocksfirewallproxystate", svc, "off"])
                    .output();
                let _ = std::process::Command::new("networksetup")
                    .args(["-setautoproxystate", svc, "off"])
                    .output();
            } else if let Some(ref pac) = target.auto_config_url {
                let _ = std::process::Command::new("networksetup")
                    .args(["-setautoproxyurl", svc, pac])
                    .output();
                let _ = std::process::Command::new("networksetup")
                    .args(["-setautoproxystate", svc, "on"])
                    .output();
            } else if let Some(ref server) = target.proxy_server {
                let (host, port) = server.rsplit_once(':').unwrap_or(("127.0.0.1", "7895"));
                let host_clean = host.trim_matches(|c| c == '[' || c == ']');
                let _ = std::process::Command::new("networksetup")
                    .args(["-setwebproxy", svc, host_clean, port])
                    .output();
                let _ = std::process::Command::new("networksetup")
                    .args(["-setsecurewebproxy", svc, host_clean, port])
                    .output();
                let _ = std::process::Command::new("networksetup")
                    .args(["-setsocksfirewallproxy", svc, host_clean, port])
                    .output();
                if let Some(ref ovr) = target.proxy_override {
                    let mut args = vec!["-setproxybypassdomains".to_string(), svc.to_string()];
                    args.extend(
                        ovr.split(';')
                            .map(str::trim)
                            .filter(|s| !s.is_empty() && *s != "<local>")
                            .map(String::from),
                    );
                    if args.len() > 2 {
                        let _ = std::process::Command::new("networksetup")
                            .args(&args)
                            .output();
                    }
                }
            }
        }
        info!("Updated macOS system proxy (enable={enable})");
        Ok(())
    }

    #[cfg(target_os = "linux")]
    fn apply(
        enable: bool,
        _: Option<&Path>,
        configure: impl FnOnce(&mut ProxyRecoverySnapshot),
    ) -> Result<()> {
        let mut target = ProxyRecoverySnapshot::default();
        configure(&mut target);

        let run_gsettings = |args: &[&str]| -> Result<()> {
            let status = std::process::Command::new("gsettings").args(args).status();
            match status {
                Ok(s) if s.success() => Ok(()),
                Ok(_) if !enable => Ok(()),
                Ok(s) => anyhow::bail!("gsettings failed with status {s}"),
                Err(e) if !enable => {
                    warn!("gsettings unavailable during proxy disable: {e}");
                    Ok(())
                }
                Err(e) => anyhow::bail!("gsettings unavailable on this Linux session: {e}"),
            }
        };

        if !enable {
            return run_gsettings(&["set", "org.gnome.system.proxy", "mode", "none"]);
        }

        if let Some(ref pac) = target.auto_config_url {
            run_gsettings(&["set", "org.gnome.system.proxy", "autoconfig-url", pac])?;
            run_gsettings(&["set", "org.gnome.system.proxy", "mode", "auto"])?;
        } else if let Some(ref server) = target.proxy_server {
            let (host, port) = server.rsplit_once(':').unwrap_or(("127.0.0.1", "7895"));
            let host_clean = host.trim_matches(|c| c == '[' || c == ']');
            for schema in [
                "org.gnome.system.proxy.http",
                "org.gnome.system.proxy.https",
                "org.gnome.system.proxy.socks",
            ] {
                run_gsettings(&["set", schema, "host", host_clean])?;
                run_gsettings(&["set", schema, "port", port])?;
            }
            if let Some(ref ovr) = target.proxy_override {
                let items: Vec<String> = ovr
                    .split(';')
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && *s != "<local>")
                    .map(|s| format!("'{}'", s.replace('\'', "")))
                    .collect();
                if !items.is_empty() {
                    let list = format!("[{}]", items.join(", "));
                    let _ = run_gsettings(&["set", "org.gnome.system.proxy", "ignore-hosts", &list]);
                }
            }
            run_gsettings(&["set", "org.gnome.system.proxy", "mode", "manual"])?;
        }
        info!("Updated Linux GNOME system proxy (enable={enable})");
        Ok(())
    }

    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    fn apply(
        enable: bool,
        _: Option<&Path>,
        _: impl FnOnce(&mut ProxyRecoverySnapshot),
    ) -> Result<()> {
        anyhow::ensure!(
            !enable,
            "System proxy integration unavailable on this platform"
        );
        Ok(())
    }

    #[cfg(windows)]
    fn apply(
        enable: bool,
        recovery_dir: Option<&Path>,
        configure: impl FnOnce(&mut ProxyRecoverySnapshot),
    ) -> Result<()> {
        let _ipc_lock = SysProxyMutexGuard::acquire();
        let default_dir;
        let dir = match recovery_dir {
            Some(dir) => dir,
            None => {
                default_dir = PathBuf::from(std::env::var("APPDATA")?).join(crate::PRODUCT_NAME);
                &default_dir
            }
        };
        if !enable && !journal_path(dir).try_exists()? {
            return Ok(());
        }
        let settings = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(
            r"Software\Microsoft\Windows\CurrentVersion\Internet Settings",
            KEY_READ | KEY_SET_VALUE,
        )?;
        let current = ProxyRecoverySnapshot::read(&settings)?;
        if enable {
            let previous = read_journal(dir)?;
            let original = previous
                .as_ref()
                .filter(|r| is_owned_by_journal(&r.applied, &current))
                .map(|r| r.original.clone())
                .unwrap_or_else(|| current.clone());
            let mut applied = current.clone();
            configure(&mut applied);
            let record = Recovery {
                original,
                applied,
                owner_pid: Some(std::process::id()),
            };
            save_journal(dir, &record)?;
            if let Err(e) = record.applied.write(&settings) {
                let _ = current.write(&settings);
                if let Some(old) = previous {
                    let _ = save_journal(dir, &old);
                } else {
                    let _ = std::fs::remove_file(journal_path(dir));
                }
                return Err(e);
            }
        } else {
            if !restore(dir, &current, None, |original| {
                if let Err(e) = original.write(&settings) {
                    current.write(&settings)?;
                    return Err(e);
                }
                Ok(())
            })? {
                return Ok(());
            }
            info!("Restored previous Windows system proxy settings");
            Self::flush_dns_async();
        }
        Self::notify_wininet();
        Ok(())
    }

    #[cfg(windows)]
    fn notify_wininet() {
        unsafe {
            use windows::Win32::Networking::WinInet::{
                InternetSetOptionW, INTERNET_OPTION_REFRESH, INTERNET_OPTION_SETTINGS_CHANGED,
            };
            let _ = InternetSetOptionW(None, INTERNET_OPTION_SETTINGS_CHANGED, None, 0);
            let _ = InternetSetOptionW(None, INTERNET_OPTION_REFRESH, None, 0);
        }
    }

    #[cfg(windows)]
    fn flush_dns_async() {
        std::thread::spawn(|| {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x08000000;
            let root = std::env::var_os("SystemRoot")
                .or_else(|| std::env::var_os("WINDIR"))
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
            let ipconfig = root.join("System32").join("ipconfig.exe");
            if let Err(e) = std::process::Command::new(&ipconfig)
                .arg("/flushdns")
                .creation_flags(CREATE_NO_WINDOW)
                .output()
            {
                warn!("DNS flush skipped: {}", e);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn proxy_restore_once_and_preserve_missing_values() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let previous = ProxyRecoverySnapshot {
            auto_config_url: Some("example".into()),
            ..Default::default()
        };
        let applied = ProxyRecoverySnapshot {
            proxy_enable: Some(1),
            ..Default::default()
        };
        let mut current = applied.clone();
        save_journal(
            dir.path(),
            &Recovery {
                original: previous.clone(),
                applied,
                owner_pid: Some(1234),
            },
        )?;
        assert!(restore(dir.path(), &current.clone(), None, |value| {
            current = value.clone();
            Ok(())
        })?);
        assert_eq!(current, previous);
        assert!(!restore(dir.path(), &current, None, |_| panic!(
            "unexpected write"
        ))?);
        Ok(())
    }

    #[test]
    fn watchdog_skips_restore_when_another_pid_owns_journal() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let original = ProxyRecoverySnapshot {
            proxy_enable: Some(0),
            ..Default::default()
        };
        let applied = ProxyRecoverySnapshot {
            proxy_enable: Some(1),
            proxy_server: Some("127.0.0.1:7895".into()),
            ..Default::default()
        };
        save_journal(
            dir.path(),
            &Recovery {
                original: original.clone(),
                applied: applied.clone(),
                owner_pid: Some(9999),
            },
        )?;
        // Old parent PID 1111 must NOT touch PID 9999's journal or proxy
        assert!(!restore(dir.path(), &applied, Some(1111), |_| panic!(
            "unexpected write for foreign owner_pid"
        ))?);
        assert!(journal_path(dir.path()).exists());
        // Matching owner PID 9999 restores cleanly
        let mut current = applied.clone();
        assert!(restore(dir.path(), &applied, Some(9999), |val| {
            current = val.clone();
            Ok(())
        })?);
        assert_eq!(current, original);
        assert!(!journal_path(dir.path()).exists());
        Ok(())
    }

    #[test]
    fn legacy_snapshot_is_preserved_and_never_blindly_restored() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let old = br#"{"proxy_enable":1}"#;
        std::fs::write(journal_path(dir.path()), old)?;
        assert!(!restore(dir.path(), &Default::default(), None, |_| panic!(
            "unexpected write"
        ))?);
        let archived = std::fs::read_dir(dir.path())?.next().unwrap()?.path();
        assert_eq!(std::fs::read(archived)?, old);
        Ok(())
    }

    #[test]
    fn failed_restore_is_retryable_and_external_changes_win() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let record = Recovery {
            original: Default::default(),
            applied: ProxyRecoverySnapshot {
                proxy_enable: Some(1),
                ..Default::default()
            },
            owner_pid: Some(42),
        };
        save_journal(dir.path(), &record)?;
        assert!(restore(dir.path(), &record.applied, None, |_| anyhow::bail!(
            "write denied"
        ))
        .is_err());
        assert!(read_journal(dir.path())?.is_some());
        assert!(!restore(dir.path(), &record.original, None, |_| panic!(
            "unexpected write"
        ))?);
        assert!(!journal_path(dir.path()).exists());
        Ok(())
    }
}
