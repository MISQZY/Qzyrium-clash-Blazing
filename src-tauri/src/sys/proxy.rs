use anyhow::Result;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::Mutex as TokioMutex;
#[cfg(windows)]
use {
    anyhow::{bail, Context},
    serde::{Deserialize, Serialize},
    std::collections::BTreeMap,
};

#[cfg(windows)]
const INTERNET_SETTINGS: &str = r"Software\Microsoft\Windows\CurrentVersion\Internet Settings";
// Restore activation last, after restoring endpoint/PAC and bypass settings.
#[cfg(windows)]
const PROXY_VALUES: [&str; 4] = [
    "AutoConfigURL",
    "ProxyServer",
    "ProxyOverride",
    "ProxyEnable",
];

#[cfg(windows)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum ValueKind {
    #[serde(rename = "REG_SZ")]
    String,
    #[serde(rename = "REG_EXPAND_SZ")]
    ExpandString,
    #[serde(rename = "REG_DWORD")]
    Dword,
}
#[cfg(windows)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RegistryValue {
    kind: ValueKind,
    bytes: Vec<u8>,
}
#[cfg(windows)]
type Snapshot = BTreeMap<String, Option<RegistryValue>>;

#[cfg(windows)]
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Recovery {
    version: u32,
    original: Snapshot,
    expected: Snapshot,
    previous: Option<Snapshot>,
}

pub struct SysProxyService {
    port: u16,
    host: String,
    bypass: String,
    mode: String,
    pac_server: Arc<TokioMutex<Option<crate::sys::pac::PacServer>>>,
    #[cfg(windows)]
    registry_path: String,
    #[cfg(windows)]
    recovery_path: PathBuf,
    #[cfg(windows)]
    operation: std::sync::Mutex<()>,
    pub linux_proxy: crate::sys::linux_proxy::LinuxProxySettings,
    pub macos_proxy: crate::sys::macos_proxy::MacosProxySettings,
}

impl SysProxyService {
    pub fn new(port: u16, data_dir: &Path) -> Self {
        Self {
            port,
            host: "127.0.0.1".into(),
            bypass: "localhost;127.*;10.*;172.16.*;192.168.*;<local>".into(),
            mode: "manual".into(),
            pac_server: Arc::new(TokioMutex::new(None)),
            #[cfg(windows)]
            registry_path: INTERNET_SETTINGS.into(),
            #[cfg(windows)]
            recovery_path: data_dir.join("system-proxy-recovery.json"),
            #[cfg(windows)]
            operation: std::sync::Mutex::new(()),
            linux_proxy: crate::sys::linux_proxy::LinuxProxySettings::new(
                data_dir.join("linux-proxy-recovery.json"),
            ),
            macos_proxy: crate::sys::macos_proxy::MacosProxySettings::new(
                data_dir.join("macos-proxy-recovery.json"),
            ),
        }
    }

    pub fn set_port(&mut self, port: u16) {
        self.port = port;
    }

    /// Called after acquiring the single-instance lock, before any core starts.
    pub fn recover(&self) -> Result<()> {
        self.set_proxy(false)
    }

    pub fn get_status(&self) -> Result<bool> {
        #[cfg(windows)]
        {
            let _operation = self.operation.lock().unwrap();
            let Some(recovery) = self.read_recovery()? else {
                return Ok(false);
            };
            let key = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
                .open_subkey(&self.registry_path)?;
            let current = read_registry(&key)?;
            let is_manual = current["ProxyServer"] == recovery.expected["ProxyServer"]
                && current["AutoConfigURL"] == recovery.expected["AutoConfigURL"]
                && key.get_value::<u32, _>("ProxyEnable").unwrap_or(0) == 1;

            let is_pac = current["AutoConfigURL"] == recovery.expected["AutoConfigURL"]
                && recovery.expected["AutoConfigURL"]
                    .as_ref()
                    .is_some_and(|v| !v.bytes.is_empty())
                && key.get_value::<u32, _>("ProxyEnable").unwrap_or(0) == 0;

            Ok(is_manual || is_pac)
        }
        #[cfg(target_os = "linux")]
        {
            self.linux_proxy.get_status()
        }
        #[cfg(target_os = "macos")]
        {
            self.macos_proxy.get_status()
        }
        #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
        {
            Ok(false)
        }
    }

    pub async fn apply_proxy(
        &self,
        enable: bool,
        settings: &serde_json::Value,
        effective_port: u16,
    ) -> Result<()> {
        #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
        if enable { anyhow::bail!("System proxy integration is supported on Windows, Linux, and macOS"); }
        let mode = settings
            .pointer("/sysProxy/mode")
            .and_then(|m| m.as_str())
            .unwrap_or("manual");
        let raw_host = settings
            .pointer("/sysProxy/host")
            .and_then(|h| h.as_str())
            .unwrap_or("127.0.0.1")
            .trim();
        let host = if raw_host.is_empty() {
            "127.0.0.1"
        } else {
            raw_host
        };

        let bypass_vec: Vec<String> = if let Some(arr) =
            settings.pointer("/sysProxy/bypass").and_then(|b| b.as_array())
        {
            arr.iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect()
        } else {
            self.bypass
                .split(';')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        };
        let bypass_str = bypass_vec.join(";");

        let had_server = self.pac_server.lock().await.is_some();
        let mut pac_url = String::new();

        if enable && mode == "pac" {
            let script = crate::sys::pac::generate_pac_script(settings, effective_port)?;
            let mut server_guard = self.pac_server.lock().await;
            if let Some(ref server) = *server_guard {
                server.update_script(script).await;
                pac_url = server.url();
            } else {
                let server = crate::sys::pac::PacServer::start(script).await?;
                pac_url = server.url();
                *server_guard = Some(server);
            }
        }

        #[cfg(windows)]
        {
            let res = self.set_proxy_internal(
                enable,
                mode,
                host,
                effective_port,
                &bypass_str,
                &pac_url,
            );
            if res.is_err() {
                if !had_server {
                    let mut server_guard = self.pac_server.lock().await;
                    if let Some(mut server) = server_guard.take() {
                        server.stop();
                    }
                }
                return res;
            }
        }

        #[cfg(target_os = "linux")]
        {
            let res = if enable && mode == "manual" {
                self.linux_proxy.set_manual(host, effective_port, &bypass_vec)
            } else if enable && mode == "pac" {
                self.linux_proxy.set_auto(&pac_url)
            } else {
                self.linux_proxy.disable()
            };

            if res.is_err() {
                if !had_server {
                    let mut server_guard = self.pac_server.lock().await;
                    if let Some(mut server) = server_guard.take() {
                        server.stop();
                    }
                }
                return res;
            }
        }

        #[cfg(target_os = "macos")]
        {
            let res = if enable && mode == "manual" {
                self.macos_proxy.set_manual(host, effective_port)
            } else if enable && mode == "pac" {
                self.macos_proxy.set_auto(&pac_url)
            } else {
                self.macos_proxy.disable()
            };

            if res.is_err() {
                if !had_server {
                    let mut server_guard = self.pac_server.lock().await;
                    if let Some(mut server) = server_guard.take() {
                        server.stop();
                    }
                }
                return res;
            }
        }

        if !enable || mode != "pac" {
            let mut server_guard = self.pac_server.lock().await;
            if let Some(mut server) = server_guard.take() {
                server.stop();
            }
        }

        if !enable {
            crate::sys::linux_proxy::flush_system_dns();
        }

        Ok(())
    }

    pub fn set_proxy(&self, enable: bool) -> Result<()> {
        #[cfg(windows)]
        {
            self.set_proxy_internal(
                enable,
                &self.mode,
                &self.host,
                self.port,
                &self.bypass,
                "",
            )
        }
        #[cfg(target_os = "linux")]
        {
            if enable {
                self.linux_proxy.set_manual(&self.host, self.port, &[])
            } else {
                self.linux_proxy.disable()
            }
        }
        #[cfg(target_os = "macos")]
        {
            if enable {
                self.macos_proxy.set_manual(&self.host, self.port)
            } else {
                self.macos_proxy.disable()
            }
        }
        #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
        {
            Ok(())
        }
    }

    #[cfg(windows)]
    fn set_proxy_internal(
        &self,
        enable: bool,
        mode: &str,
        host: &str,
        port: u16,
        bypass: &str,
        pac_url: &str,
    ) -> Result<()> {
        let _operation = self.operation.lock().unwrap();
        let mut recovery = self.read_recovery()?;
        if !enable && recovery.is_none() {
            return Ok(());
        }
        let (key, _) = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
            .create_subkey(&self.registry_path)?;
        if !enable {
            return self.restore(&key, recovery.as_ref().unwrap());
        }
        let current = read_registry(&key)?;
        if recovery
            .as_ref()
            .is_some_and(|saved| externally_replaced(&current, saved))
        {
            // A new explicit enable takes ownership of the current external
            // configuration, not the obsolete snapshot from our last session.
            self.clear_recovery()?;
            recovery = None;
        }
        let expected = desired_snapshot_mode(port, host, bypass, mode, pac_url);
        let next = match recovery {
            Some(saved) => Recovery {
                version: 1,
                original: saved.original,
                previous: Some(saved.expected),
                expected,
            },
            None => Recovery {
                version: 1,
                original: current,
                previous: None,
                expected,
            },
        };
        // Persist and flush BEFORE the first registry write. A crash between
        // individual writes can be recovered using expected + previous values.
        self.write_recovery(&next)?;
        let result = write_values(&key, &next.expected);
        self.notify_change();
        if let Err(error) = result {
            self.restore(&key, &next)
                .context("Failed to roll back partial system proxy update")?;
            return Err(error);
        }
        Ok(())
    }

    #[cfg(windows)]
    fn read_recovery(&self) -> Result<Option<Recovery>> {
        let bytes = match std::fs::read(&self.recovery_path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let saved: Recovery =
            serde_json::from_slice(&bytes).context("Invalid system proxy recovery file")?;
        if saved.version != 1
            || !valid_snapshot(&saved.original)
            || !valid_snapshot(&saved.expected)
            || saved
                .previous
                .as_ref()
                .is_some_and(|snapshot| !valid_snapshot(snapshot))
        {
            bail!("Invalid system proxy recovery snapshot");
        }
        Ok(Some(saved))
    }

    #[cfg(windows)]
    fn write_recovery(&self, saved: &Recovery) -> Result<()> {
        use std::io::Write;
        if let Some(parent) = self.recovery_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let temp = self
            .recovery_path
            .with_extension(format!("tmp.{}", uuid::Uuid::new_v4()));
        let result = (|| -> Result<()> {
            let mut file = std::fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&temp)?;
            file.write_all(&serde_json::to_vec_pretty(saved)?)?;
            file.sync_all()?;
            drop(file);
            std::fs::rename(&temp, &self.recovery_path)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(&temp);
        }
        result.context("Cannot persist system proxy recovery snapshot")
    }

    #[cfg(windows)]
    fn clear_recovery(&self) -> Result<()> {
        match std::fs::remove_file(&self.recovery_path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.into()),
        }
    }

    #[cfg(windows)]
    fn restore(&self, key: &winreg::RegKey, saved: &Recovery) -> Result<()> {
        let current = read_registry(key)?;
        if !externally_replaced(&current, saved) {
            // Preserve independently edited fields (for example a new bypass).
            // Already restored fields are left alone, making recovery repeatable
            // even after a second crash in the middle of restoration.
            for name in PROXY_VALUES {
                if known_value(&current, saved, name) && current[name] != saved.original[name] {
                    write_value(key, name, saved.original[name].as_ref())?;
                }
            }
            self.notify_change();
        }
        // On failure retain the file so a later startup can retry safely.
        self.clear_recovery()
    }

    #[cfg(windows)]
    fn notify_change(&self) {
        if self.registry_path == INTERNET_SETTINGS {
            self.refresh_system_proxy();
        }
    }

    #[cfg(windows)]
    fn refresh_system_proxy(&self) {
        #[link(name = "wininet")]
        extern "system" {
            fn InternetSetOptionW(
                h_internet: usize,
                dw_option: u32,
                lp_buffer: usize,
                dw_buffer_length: u32,
            ) -> i32;
        }

        const INTERNET_OPTION_SETTINGS_CHANGED: u32 = 39;
        const INTERNET_OPTION_REFRESH: u32 = 37;

        unsafe {
            InternetSetOptionW(0, INTERNET_OPTION_SETTINGS_CHANGED, 0, 0);
            InternetSetOptionW(0, INTERNET_OPTION_REFRESH, 0, 0);
        }
    }
}

#[cfg(windows)]
fn valid_snapshot(snapshot: &Snapshot) -> bool {
    snapshot.len() == PROXY_VALUES.len()
        && PROXY_VALUES.iter().all(|name| snapshot.contains_key(*name))
}

#[cfg(windows)]
fn known_value(current: &Snapshot, saved: &Recovery, name: &str) -> bool {
    current[name] == saved.original[name]
        || current[name] == saved.expected[name]
        || saved
            .previous
            .as_ref()
            .is_some_and(|previous| current[name] == previous[name])
}

#[cfg(windows)]
fn externally_replaced(current: &Snapshot, saved: &Recovery) -> bool {
    !known_value(current, saved, "ProxyServer") || !known_value(current, saved, "AutoConfigURL")
}

#[cfg(windows)]
#[allow(dead_code)]
fn desired_snapshot(port: u16, bypass: &str) -> Snapshot {
    desired_snapshot_mode(port, "127.0.0.1", bypass, "manual", "")
}

#[cfg(windows)]
fn desired_snapshot_mode(
    port: u16,
    host: &str,
    bypass: &str,
    mode: &str,
    pac_url: &str,
) -> Snapshot {
    fn text(value: &str) -> Option<RegistryValue> {
        Some(RegistryValue {
            kind: ValueKind::String,
            bytes: value
                .encode_utf16()
                .chain(std::iter::once(0))
                .flat_map(u16::to_le_bytes)
                .collect(),
        })
    }

    if mode == "pac" {
        BTreeMap::from([
            ("ProxyServer".into(), text("")),
            ("ProxyOverride".into(), text("")),
            ("AutoConfigURL".into(), text(pac_url)),
            (
                "ProxyEnable".into(),
                Some(RegistryValue {
                    kind: ValueKind::Dword,
                    bytes: 0u32.to_le_bytes().to_vec(),
                }),
            ),
        ])
    } else {
        let server = if host.contains(':') && !host.starts_with('[') {
            format!("[{}]:{}", host, port)
        } else {
            format!("{}:{}", host, port)
        };
        BTreeMap::from([
            ("ProxyServer".into(), text(&server)),
            ("ProxyOverride".into(), text(bypass)),
            ("AutoConfigURL".into(), text("")),
            (
                "ProxyEnable".into(),
                Some(RegistryValue {
                    kind: ValueKind::Dword,
                    bytes: 1u32.to_le_bytes().to_vec(),
                }),
            ),
        ])
    }
}

#[cfg(windows)]
fn read_registry(key: &winreg::RegKey) -> Result<Snapshot> {
    use winreg::enums::*;
    let mut snapshot = Snapshot::new();
    for name in PROXY_VALUES {
        let value = match key.get_raw_value(name) {
            Ok(value) => Some(RegistryValue {
                kind: match value.vtype {
                    REG_SZ => ValueKind::String,
                    REG_EXPAND_SZ => ValueKind::ExpandString,
                    REG_DWORD => ValueKind::Dword,
                    _ => bail!("Unsupported system proxy registry value type"),
                },
                bytes: value.bytes,
            }),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };
        snapshot.insert(name.into(), value);
    }
    Ok(snapshot)
}

#[cfg(windows)]
fn write_value(key: &winreg::RegKey, name: &str, value: Option<&RegistryValue>) -> Result<()> {
    use winreg::enums::*;
    if let Some(value) = value {
        key.set_raw_value(
            name,
            &winreg::RegValue {
                bytes: value.bytes.clone(),
                vtype: match value.kind {
                    ValueKind::String => REG_SZ,
                    ValueKind::ExpandString => REG_EXPAND_SZ,
                    ValueKind::Dword => REG_DWORD,
                },
            },
        )?;
    } else if let Err(error) = key.delete_value(name) {
        if error.kind() != std::io::ErrorKind::NotFound {
            return Err(error.into());
        }
    }
    Ok(())
}

#[cfg(windows)]
fn write_values(key: &winreg::RegKey, snapshot: &Snapshot) -> Result<()> {
    for name in PROXY_VALUES {
        write_value(key, name, snapshot[name].as_ref())?;
    }
    Ok(())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};

    fn isolated(dir: &Path, registry_path: &str) -> SysProxyService {
        let mut service = SysProxyService::new(7895, dir);
        service.registry_path = registry_path.into();
        service
    }

    #[test]
    fn recovery_is_durable_and_preserves_absent_and_external_values() {
        let dir = tempfile::tempdir().unwrap();
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let path = format!(r"Software\QzyriumTests\{}", uuid::Uuid::new_v4());
        let (key, _) = hkcu.create_subkey(&path).unwrap();
        key.set_value("ProxyEnable", &0u32).unwrap();
        key.set_value("ProxyServer", &"prior.example:8080").unwrap();
        let original = read_registry(&key).unwrap();
        let service = isolated(dir.path(), &path);
        service.set_proxy(true).unwrap();
        assert!(service.recovery_path.exists());
        drop(service); // No cleanup: equivalent state after losing process memory.
        let restarted = isolated(dir.path(), &path);
        restarted.recover().unwrap();
        assert_eq!(read_registry(&key).unwrap(), original);
        assert!(!restarted.recovery_path.exists());
        restarted.recover().unwrap(); // Idempotent startup without snapshot.

        restarted.set_proxy(true).unwrap();
        key.set_value("ProxyOverride", &"external-bypass").unwrap();
        isolated(dir.path(), &path).recover().unwrap();
        assert_eq!(
            key.get_value::<String, _>("ProxyOverride").unwrap(),
            "external-bypass"
        );
        assert_eq!(
            key.get_value::<String, _>("ProxyServer").unwrap(),
            "prior.example:8080"
        );
        restarted.set_proxy(true).unwrap();
        key.set_value("AutoConfigURL", &"https://other.example/proxy.pac")
            .unwrap();
        let external = read_registry(&key).unwrap();
        isolated(dir.path(), &path).recover().unwrap();
        assert_eq!(
            read_registry(&key).unwrap(),
            external,
            "external PAC takeover preserved"
        );
        assert!(!restarted.recovery_path.exists());
        drop(key);
        hkcu.delete_subkey_all(path).unwrap();
    }

    #[test]
    fn partial_port_change_and_interrupted_restore_are_repeatable() {
        let dir = tempfile::tempdir().unwrap();
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let path = format!(r"Software\QzyriumTests\{}", uuid::Uuid::new_v4());
        let (key, _) = hkcu.create_subkey(&path).unwrap();
        key.set_value("ProxyEnable", &1u32).unwrap();
        key.set_value("ProxyServer", &"prior.example:8080").unwrap();
        let original = read_registry(&key).unwrap();
        let service = isolated(dir.path(), &path);
        service.set_proxy(true).unwrap();
        let mut saved = service.read_recovery().unwrap().unwrap();
        saved.previous = Some(saved.expected.clone());
        saved.expected = desired_snapshot(8123, "changed-bypass");
        service.write_recovery(&saved).unwrap();
        // Crash after changing only one of four values.
        write_value(&key, "ProxyServer", saved.expected["ProxyServer"].as_ref()).unwrap();
        // A subsequent restore crashed after restoring the endpoint.
        write_value(&key, "ProxyServer", saved.original["ProxyServer"].as_ref()).unwrap();
        isolated(dir.path(), &path).recover().unwrap();
        assert_eq!(read_registry(&key).unwrap(), original);
        assert!(!service.recovery_path.exists());
        drop(key);
        hkcu.delete_subkey_all(path).unwrap();
    }

    #[test]
    fn corrupt_snapshot_prevents_registry_changes() {
        let dir = tempfile::tempdir().unwrap();
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let path = format!(r"Software\QzyriumTests\{}", uuid::Uuid::new_v4());
        let (key, _) = hkcu.create_subkey(&path).unwrap();
        let original = read_registry(&key).unwrap();
        let service = isolated(dir.path(), &path);
        std::fs::write(&service.recovery_path, "{corrupt").unwrap();
        assert!(service.set_proxy(true).is_err());
        assert!(service.recover().is_err());
        assert_eq!(read_registry(&key).unwrap(), original);
        assert_eq!(
            std::fs::read_to_string(&service.recovery_path).unwrap(),
            "{corrupt"
        );
        drop(key);
        hkcu.delete_subkey_all(path).unwrap();
    }

    #[test]
    fn recovery_after_forced_process_termination() {
        use std::os::windows::process::CommandExt;
        let dir = tempfile::tempdir().unwrap();
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let path = format!(r"Software\QzyriumTests\{}", uuid::Uuid::new_v4());
        let (key, _) = hkcu.create_subkey(&path).unwrap();
        key.set_value("ProxyEnable", &0u32).unwrap();
        let original = read_registry(&key).unwrap();
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "sys::proxy::tests::proxy_crash_helper",
                "--nocapture",
            ])
            .env("QZYRIUM_PROXY_TEST_DATA", dir.path())
            .env("QZYRIUM_PROXY_TEST_KEY", &path)
            .creation_flags(0x08000000)
            .spawn()
            .unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !dir.path().join("ready").exists() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let ready = dir.path().join("ready").exists();
        let _ = child.kill();
        let status = child.wait().unwrap();
        assert!(ready, "crash helper did not enable proxy: {:?}", status);
        let service = isolated(dir.path(), &path);
        assert!(service.recovery_path.exists());
        service.recover().unwrap();
        assert_eq!(read_registry(&key).unwrap(), original);
        assert!(!service.recovery_path.exists());
        drop(key);
        hkcu.delete_subkey_all(path).unwrap();
    }

    #[test]
    fn proxy_crash_helper() {
        let Some(data) = std::env::var_os("QZYRIUM_PROXY_TEST_DATA") else {
            return;
        };
        let key = std::env::var("QZYRIUM_PROXY_TEST_KEY").unwrap();
        let service = isolated(Path::new(&data), &key);
        service.set_proxy(true).unwrap();
        std::fs::write(Path::new(&data).join("ready"), "enabled").unwrap();
        std::thread::sleep(std::time::Duration::from_secs(60));
    }

    #[test]
    fn proxy_restores_original_values_and_preserves_external_changes() {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let path = format!(r"Software\QzyriumTests\{}", uuid::Uuid::new_v4());
        let (key, _) = hkcu.create_subkey(&path).unwrap();
        key.set_value("ProxyEnable", &1u32).unwrap();
        key.set_value("ProxyServer", &"original.example:8080")
            .unwrap();
        key.set_value("AutoConfigURL", &"https://original.example/proxy.pac")
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let mut service = SysProxyService::new(7895, dir.path());
        service.registry_path = path.clone();
        service.set_proxy(false).unwrap();
        assert_eq!(
            key.get_value::<String, _>("ProxyServer").unwrap(),
            "original.example:8080"
        );
        assert!(!service.get_status().unwrap());
        service.set_proxy(true).unwrap();
        assert!(service.get_status().unwrap());
        service.set_port(8123);
        service.set_proxy(true).unwrap();
        assert_eq!(
            key.get_value::<String, _>("ProxyServer").unwrap(),
            "127.0.0.1:8123"
        );
        service.set_proxy(false).unwrap();
        assert_eq!(
            key.get_value::<String, _>("ProxyServer").unwrap(),
            "original.example:8080"
        );
        assert_eq!(key.get_value::<u32, _>("ProxyEnable").unwrap(), 1);
        assert_eq!(
            key.get_value::<String, _>("AutoConfigURL").unwrap(),
            "https://original.example/proxy.pac"
        );
        assert!(key.get_raw_value("ProxyOverride").is_err());
        service.set_proxy(true).unwrap();
        key.set_value("ProxyServer", &"another-app.example:9000")
            .unwrap();
        assert!(!service.get_status().unwrap());
        service.set_proxy(false).unwrap();
        assert_eq!(
            key.get_value::<String, _>("ProxyServer").unwrap(),
            "another-app.example:9000"
        );
        drop(key);
        hkcu.delete_subkey_all(path).unwrap();
    }
}
