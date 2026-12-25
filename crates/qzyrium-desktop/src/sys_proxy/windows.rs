use super::{
    is_owned_by_journal, journal_path, read_journal, restore, save_journal, ProxyRecoverySnapshot,
    Recovery,
};
use anyhow::Result;
use qzyrium_service::security::{
    current_user_sid_string, is_valid_sid_string, OwnedSecurityDescriptor,
};
use std::path::{Path, PathBuf};
use tracing::{info, warn};
use winreg::enums::*;
use winreg::RegKey;

/// Build an SDDL granting full mutex access to SYSTEM, Administrators, and the current user SID
/// (falling back to Interactive Users if the user SID is unavailable) so both elevated and
/// standard-privilege instances of the same user can coordinate `Local\QzyriumSysProxyLock`.
fn sys_proxy_mutex_sddl(user_sid: Option<&str>) -> String {
    match user_sid.filter(|s| is_valid_sid_string(s)) {
        Some(sid) => format!("D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;{sid})"),
        None => "D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;IU)".to_string(),
    }
}

fn sys_proxy_mutex_security_descriptor() -> Option<OwnedSecurityDescriptor> {
    let sid = current_user_sid_string().ok();
    let sddl = sys_proxy_mutex_sddl(sid.as_deref());
    match OwnedSecurityDescriptor::from_sddl(&sddl) {
        Ok(sd) => Some(sd),
        Err(e) => {
            warn!("Failed to build SysProxy mutex security descriptor: {}", e);
            None
        }
    }
}

struct SysProxyMutexGuard(windows::Win32::Foundation::HANDLE);

impl SysProxyMutexGuard {
    fn acquire() -> Option<Self> {
        use windows::core::w;
        Self::acquire_named(w!("Local\\QzyriumSysProxyLock"))
    }

    fn acquire_named(name: windows::core::PCWSTR) -> Option<Self> {
        use windows::Win32::Foundation::{WAIT_ABANDONED, WAIT_OBJECT_0};
        use windows::Win32::Security::SECURITY_ATTRIBUTES;
        use windows::Win32::System::Threading::{CreateMutexW, WaitForSingleObject};

        let sd = sys_proxy_mutex_security_descriptor();
        let sa = sd
            .as_ref()
            .map(OwnedSecurityDescriptor::security_attributes);
        let sa_ptr = sa.as_ref().map(|s| s as *const SECURITY_ATTRIBUTES);

        // Keep `sd` alive across `CreateMutexW`, then drop it immediately to call `LocalFree`.
        let created = unsafe { CreateMutexW(sa_ptr, false, name) };
        drop(sd);

        let Ok(h) = created else {
            return None;
        };
        unsafe {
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

impl Drop for SysProxyMutexGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = windows::Win32::System::Threading::ReleaseMutex(self.0);
            let _ = windows::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

fn optional<T>(value: std::io::Result<T>) -> Result<Option<T>> {
    match value {
        Ok(x) => Ok(Some(x)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

impl ProxyRecoverySnapshot {
    fn read(settings: &RegKey) -> Result<Self> {
        Ok(Self {
            proxy_enable: optional(settings.get_value("ProxyEnable"))?,
            proxy_server: optional(settings.get_value("ProxyServer"))?,
            proxy_override: optional(settings.get_value("ProxyOverride"))?,
            auto_config_url: optional(settings.get_value("AutoConfigURL"))?,
            ..Default::default()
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

fn resolve_recovery_dir(recovery_dir: Option<&Path>) -> Result<std::borrow::Cow<'_, Path>> {
    match recovery_dir {
        Some(dir) => Ok(std::borrow::Cow::Borrowed(dir)),
        None => Ok(std::borrow::Cow::Owned(
            PathBuf::from(std::env::var("APPDATA")?).join(crate::PRODUCT_NAME),
        )),
    }
}

fn open_internet_settings() -> Result<RegKey> {
    Ok(RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(
        r"Software\Microsoft\Windows\CurrentVersion\Internet Settings",
        KEY_READ | KEY_SET_VALUE,
    )?)
}

fn restore_windows_proxy(
    dir: &Path,
    settings: &RegKey,
    current: &ProxyRecoverySnapshot,
    expected_owner_pid: Option<u32>,
) -> Result<bool> {
    let restored = restore(dir, current, expected_owner_pid, |original| {
        if let Err(e) = original.write(settings) {
            current.write(settings)?;
            return Err(e);
        }
        Ok(())
    })?;
    if restored {
        flush_dns_async();
        notify_wininet();
    }
    Ok(restored)
}

pub(super) fn restore_if_owned_by(owner_pid: u32, recovery_dir: Option<&Path>) -> Result<bool> {
    let Some(_ipc_lock) = SysProxyMutexGuard::acquire() else {
        anyhow::bail!("Timed out acquiring system proxy lock");
    };
    let dir = resolve_recovery_dir(recovery_dir)?;
    if !journal_path(&dir).try_exists()? {
        return Ok(false);
    }
    let settings = open_internet_settings()?;
    let current = ProxyRecoverySnapshot::read(&settings)?;
    let restored = restore_windows_proxy(&dir, &settings, &current, Some(owner_pid))?;
    if restored {
        info!(
            "Restored previous Windows system proxy settings (watchdog for PID {})",
            owner_pid
        );
    }
    Ok(restored)
}

pub(super) fn apply(
    enable: bool,
    recovery_dir: Option<&Path>,
    configure: impl FnOnce(&mut ProxyRecoverySnapshot),
) -> Result<()> {
    let Some(_ipc_lock) = SysProxyMutexGuard::acquire() else {
        anyhow::bail!("Timed out acquiring system proxy lock");
    };
    let dir = resolve_recovery_dir(recovery_dir)?;
    if !enable && !journal_path(&dir).try_exists()? {
        return Ok(());
    }
    let settings = open_internet_settings()?;
    let current = ProxyRecoverySnapshot::read(&settings)?;
    if enable {
        let previous = read_journal(&dir)?;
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
            service_originals: Default::default(),
        };
        save_journal(&dir, &record)?;
        if let Err(e) = record.applied.write(&settings) {
            let _ = current.write(&settings);
            if let Some(old) = previous {
                let _ = save_journal(&dir, &old);
            } else {
                let _ = std::fs::remove_file(journal_path(&dir));
            }
            return Err(e);
        }
        notify_wininet();
    } else if restore_windows_proxy(&dir, &settings, &current, None)? {
        info!("Restored previous Windows system proxy settings");
    }
    Ok(())
}

fn notify_wininet() {
    unsafe {
        use windows::Win32::Networking::WinInet::{
            InternetSetOptionW, INTERNET_OPTION_REFRESH, INTERNET_OPTION_SETTINGS_CHANGED,
        };
        let _ = InternetSetOptionW(None, INTERNET_OPTION_SETTINGS_CHANGED, None, 0);
        let _ = InternetSetOptionW(None, INTERNET_OPTION_REFRESH, None, 0);
    }
}

fn flush_dns_async() {
    std::thread::spawn(|| {
        use qzyrium_core::process::{hidden_std_command, system32_binary};
        let ipconfig = system32_binary("ipconfig.exe");
        if let Err(e) = hidden_std_command(&ipconfig).arg("/flushdns").output() {
            warn!("DNS flush skipped: {}", e);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sys_proxy_mutex_sddl_formats_valid_sid_and_falls_back() {
        assert_eq!(
            sys_proxy_mutex_sddl(Some("S-1-5-21-3623811015-3361044348-30300820-1013")),
            "D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;S-1-5-21-3623811015-3361044348-30300820-1013)"
        );
        assert_eq!(
            sys_proxy_mutex_sddl(None),
            "D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;IU)"
        );
        assert_eq!(
            sys_proxy_mutex_sddl(Some("S-1-1-0")),
            "D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;IU)"
        );
        assert_eq!(
            sys_proxy_mutex_sddl(Some("bad)(inject")),
            "D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;IU)"
        );
    }

    #[test]
    fn sys_proxy_mutex_security_descriptor_and_create_mutex_succeed() {
        let fallback_sd = OwnedSecurityDescriptor::from_sddl(&sys_proxy_mutex_sddl(None))
            .expect("fallback SDDL must parse into a valid security descriptor");
        assert!(!fallback_sd.as_raw().0.is_null());

        let current_sd = sys_proxy_mutex_security_descriptor()
            .expect("current-user SysProxy mutex security descriptor must build");
        assert!(!current_sd.as_raw().0.is_null());

        let test_name = windows::core::HSTRING::from(format!(
            "Local\\QzyriumSysProxyLockTest{}",
            std::process::id()
        ));
        let name = windows::core::PCWSTR(test_name.as_ptr());

        let guard = SysProxyMutexGuard::acquire_named(name)
            .expect("CreateMutexW with explicit DACL must succeed");
        let reentrant = SysProxyMutexGuard::acquire_named(name)
            .expect("re-opening SysProxy mutex must succeed");
        drop(reentrant);
        drop(guard);

        let guard_again = SysProxyMutexGuard::acquire_named(name)
            .expect("re-acquiring released SysProxy mutex must succeed");
        drop(guard_again);
    }
}
