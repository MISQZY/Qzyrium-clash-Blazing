use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tracing::{info, warn};

#[cfg(windows)]
use winreg::enums::*;
#[cfg(windows)]
use winreg::RegKey;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct ProxyRecoverySnapshot {
    proxy_enable: Option<u32>,
    proxy_server: Option<String>,
    proxy_override: Option<String>,
    auto_config_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Recovery {
    original: ProxyRecoverySnapshot,
    applied: ProxyRecoverySnapshot,
}

fn journal_path(dir: &Path) -> PathBuf {
    dir.join("system-proxy-recovery.json")
}

// No journal means that this process does not own the proxy settings.
// Reject corrupted snapshots without touching the live configuration.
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

fn save_journal(dir: &Path, recovery: &Recovery) -> Result<()> {
    qzyrium_core::atomic::write_atomic(&journal_path(dir), &serde_json::to_vec(recovery)?, false)
}

fn restore(
    dir: &Path,
    current: &ProxyRecoverySnapshot,
    write: impl FnOnce(&ProxyRecoverySnapshot) -> Result<()>,
) -> Result<bool> {
    let Some(recovery) = read_journal(dir)? else {
        return Ok(false);
    };
    let owned = recovery.applied == *current;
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
        Self::apply(enable, recovery_dir, |target| {
            target.proxy_enable = Some(1);
            target.proxy_server = Some(format!("{host}:{port}"));
            target.proxy_override = Some(if bypass.is_empty() {
                "localhost;127.*;10.*;172.16.*;192.168.*;<local>".to_owned()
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

    #[cfg(not(windows))]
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
        let default_dir;
        let dir = match recovery_dir {
            Some(dir) => dir,
            None => {
                default_dir = PathBuf::from(std::env::var("APPDATA")?).join("Qzyrium-clash");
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
                .filter(|r| r.applied == current)
                .map(|r| r.original.clone())
                .unwrap_or_else(|| current.clone());
            let mut applied = current.clone();
            configure(&mut applied);
            let record = Recovery { original, applied };
            save_journal(dir, &record)?;
            if let Err(e) = record.applied.write(&settings) {
                current.write(&settings)?;
                if let Some(old) = previous {
                    save_journal(dir, &old)?;
                } else {
                    std::fs::remove_file(journal_path(dir))?;
                }
                return Err(e);
            }
        } else {
            if !restore(dir, &current, |original| {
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
            if let Err(e) = std::process::Command::new("ipconfig")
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
            },
        )?;
        assert!(restore(dir.path(), &current.clone(), |value| {
            current = value.clone();
            Ok(())
        })?);
        assert_eq!(current, previous);
        assert!(!restore(dir.path(), &current, |_| panic!(
            "unexpected write"
        ))?);
        Ok(())
    }

    #[test]
    fn legacy_snapshot_is_preserved_and_never_blindly_restored() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let old = br#"{"proxy_enable":1}"#;
        std::fs::write(journal_path(dir.path()), old)?;
        assert!(!restore(dir.path(), &Default::default(), |_| panic!(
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
        };
        save_journal(dir.path(), &record)?;
        assert!(restore(dir.path(), &record.applied, |_| anyhow::bail!(
            "write denied"
        ))
        .is_err());
        assert!(read_journal(dir.path())?.is_some());
        assert!(!restore(dir.path(), &record.original, |_| panic!(
            "unexpected write"
        ))?);
        assert!(!journal_path(dir.path()).exists());
        Ok(())
    }
}
