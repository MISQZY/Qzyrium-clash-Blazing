use anyhow::Result;
use tracing::info;

#[cfg(windows)]
use winreg::enums::*;
#[cfg(windows)]
use winreg::RegKey;

pub struct DesktopSysProxy;

impl DesktopSysProxy {
    pub fn set_proxy(enable: bool, host: &str, port: u16) -> Result<()> {
        #[cfg(windows)]
        {
            let hkcu = RegKey::predef(HKEY_CURRENT_USER);
            let settings = hkcu.open_subkey_with_flags(
                r"Software\Microsoft\Windows\CurrentVersion\Internet Settings",
                KEY_SET_VALUE,
            )?;

            if enable {
                let proxy_server = format!("{}:{}", host, port);
                let proxy_override = "localhost;127.*;10.*;172.16.*;192.168.*;<local>";
                settings.set_value("ProxyServer", &proxy_server)?;
                settings.set_value("ProxyOverride", &proxy_override)?;
                settings.set_value("ProxyEnable", &1u32)?;
                info!("Windows System Proxy enabled: {}", proxy_server);
            } else {
                settings.set_value("ProxyEnable", &0u32)?;
                info!("Windows System Proxy disabled");
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (enable, host, port);
        }
        Ok(())
    }
}
