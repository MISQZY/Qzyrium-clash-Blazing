use anyhow::Result;

#[cfg(windows)]
const INTERNET_SETTINGS: &str = r"Software\Microsoft\Windows\CurrentVersion\Internet Settings";
#[cfg(windows)]
const PROXY_VALUES: [&str; 4] = ["ProxyEnable", "ProxyServer", "ProxyOverride", "AutoConfigURL"];

#[cfg(windows)]
struct ProxySession {
    original: Vec<(&'static str, Option<winreg::RegValue>)>,
    endpoint: String,
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use winreg::{RegKey, enums::HKEY_CURRENT_USER};

    #[test]
    fn proxy_restores_original_values_and_preserves_external_changes() {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let path = format!(r"Software\QzyriumTests\{}", uuid::Uuid::new_v4());
        let (key, _) = hkcu.create_subkey(&path).unwrap();
        key.set_value("ProxyEnable", &1u32).unwrap();
        key.set_value("ProxyServer", &"original.example:8080").unwrap();
        key.set_value("AutoConfigURL", &"https://original.example/proxy.pac").unwrap();
        let mut service = SysProxyService::new(7895);
        service.registry_path = path.clone();
        service.set_proxy(false).unwrap();
        assert_eq!(key.get_value::<String, _>("ProxyServer").unwrap(), "original.example:8080");
        assert!(!service.get_status().unwrap());
        service.set_proxy(true).unwrap();
        assert!(service.get_status().unwrap());
        service.set_port(8123);
        service.set_proxy(true).unwrap();
        assert_eq!(key.get_value::<String, _>("ProxyServer").unwrap(), "127.0.0.1:8123");
        service.set_proxy(false).unwrap();
        assert_eq!(key.get_value::<String, _>("ProxyServer").unwrap(), "original.example:8080");
        assert_eq!(key.get_value::<u32, _>("ProxyEnable").unwrap(), 1);
        assert_eq!(key.get_value::<String, _>("AutoConfigURL").unwrap(), "https://original.example/proxy.pac");
        assert!(key.get_raw_value("ProxyOverride").is_err());
        service.set_proxy(true).unwrap();
        key.set_value("ProxyServer", &"another-app.example:9000").unwrap();
        assert!(!service.get_status().unwrap());
        service.set_proxy(false).unwrap();
        assert_eq!(key.get_value::<String, _>("ProxyServer").unwrap(), "another-app.example:9000");
        drop(key);
        hkcu.delete_subkey_all(path).unwrap();
    }
}

pub struct SysProxyService {
    port: u16,
    bypass: String,
    #[cfg(windows)]
    registry_path: String,
    #[cfg(windows)]
    session: std::sync::Mutex<Option<ProxySession>>,
}

impl SysProxyService {
    pub fn new(port: u16) -> Self {
        Self {
            port,
            bypass: "localhost;127.*;10.*;172.16.*;192.168.*;<local>".to_string(),
            #[cfg(windows)]
            registry_path: INTERNET_SETTINGS.into(),
            #[cfg(windows)]
            session: std::sync::Mutex::new(None),
        }
    }

    pub fn set_port(&mut self, port: u16) { self.port = port; }

    pub fn get_status(&self) -> Result<bool> {
        #[cfg(windows)]
        {
            let session = self.session.lock().unwrap();
            let Some(session) = session.as_ref() else { return Ok(false); };
            let settings = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).open_subkey(&self.registry_path)?;
            let enable: u32 = settings.get_value("ProxyEnable").unwrap_or(0);
            let server: String = settings.get_value("ProxyServer").unwrap_or_default();
            Ok(enable == 1 && server == session.endpoint)
        }
        #[cfg(not(windows))]
        { Ok(false) }
    }

    pub fn set_proxy(&self, enable: bool) -> Result<()> {
        #[cfg(windows)]
        {
            let mut session = self.session.lock().unwrap();
            // Never disable another application's proxy when we did not install one.
            if !enable && session.is_none() { return Ok(()); }
            let (settings, _) = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).create_subkey(&self.registry_path)?;
            if enable {
                if session.is_none() {
                    let mut original = Vec::new();
                    for name in PROXY_VALUES {
                        let value = match settings.get_raw_value(name) {
                            Ok(value) => Some(value),
                            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                            Err(e) => return Err(e.into()),
                        };
                        original.push((name, value));
                    }
                    *session = Some(ProxySession { original, endpoint: String::new() });
                }
                let endpoint = format!("127.0.0.1:{}", self.port);
                let result: std::io::Result<()> = (|| {
                    settings.set_value("AutoConfigURL", &"")?;
                    settings.set_value("ProxyServer", &endpoint)?;
                    settings.set_value("ProxyOverride", &self.bypass)?;
                    settings.set_value("ProxyEnable", &1u32)
                })();
                if let Err(error) = result {
                    Self::restore_values(&settings, session.as_ref().unwrap())?;
                    *session = None;
                    self.notify_change();
                    return Err(error.into());
                }
                session.as_mut().unwrap().endpoint = endpoint;
            } else {
                let current: String = settings.get_value("ProxyServer").unwrap_or_default();
                let owned = session.as_ref().unwrap();
                if current == owned.endpoint { Self::restore_values(&settings, owned)?; }
                *session = None;
            }
            self.notify_change();
            Ok(())
        }
        #[cfg(not(windows))]
        {
            if enable { anyhow::bail!("System proxy is not implemented on this platform"); }
            Ok(())
        }
    }

    #[cfg(windows)]
    fn restore_values(settings: &winreg::RegKey, session: &ProxySession) -> std::io::Result<()> {
        for (name, value) in &session.original {
            if let Some(value) = value { settings.set_raw_value(name, value)?; }
            else if let Err(error) = settings.delete_value(name) {
                if error.kind() != std::io::ErrorKind::NotFound { return Err(error); }
            }
        }
        Ok(())
    }

    #[cfg(windows)]
    fn notify_change(&self) {
        if self.registry_path == INTERNET_SETTINGS { self.refresh_system_proxy(); }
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
