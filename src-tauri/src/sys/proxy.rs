use anyhow::{Context, Result};
use tracing::{error, info};

pub struct SysProxyService {
    port: u16,
    bypass: String,
}

impl SysProxyService {
    pub fn new(port: u16) -> Self {
        Self {
            port,
            bypass: "localhost;127.*;10.*;172.16.*;192.168.*;<local>".to_string(),
        }
    }

    pub fn set_port(&mut self, port: u16) {
        self.port = port;
    }

    pub fn get_status(&self) -> Result<bool> {
        #[cfg(windows)]
        {
            use winreg::enums::*;
            use winreg::RegKey;

            let hkcu = RegKey::predef(HKEY_CURRENT_USER);
            let settings = hkcu.open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings")?;
            let enable: u32 = settings.get_value("ProxyEnable").unwrap_or(0);
            Ok(enable == 1)
        }

        #[cfg(not(windows))]
        {
            Ok(false)
        }
    }

    pub fn set_proxy(&self, enable: bool) -> Result<()> {
        #[cfg(windows)]
        {
            use winreg::enums::*;
            use winreg::RegKey;

            let hkcu = RegKey::predef(HKEY_CURRENT_USER);
            let (settings, _) = hkcu.create_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings")?;

            if enable {
                let proxy_server = format!("127.0.0.1:{}", self.port);
                settings.set_value("ProxyEnable", &(1u32))?;
                settings.set_value("ProxyServer", &proxy_server)?;
                settings.set_value("ProxyOverride", &self.bypass)?;
                info!("System proxy enabled: {}", proxy_server);
            } else {
                settings.set_value("ProxyEnable", &(0u32))?;
                info!("System proxy disabled");
            }

            // Notify WinINet of registry change
            self.refresh_system_proxy();
            Ok(())
        }

        #[cfg(not(windows))]
        {
            let _ = enable;
            Ok(())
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
