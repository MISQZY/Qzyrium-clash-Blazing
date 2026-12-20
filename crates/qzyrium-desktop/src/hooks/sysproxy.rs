use super::DesktopBridgeHooks;
#[cfg(windows)]
use crate::win_sys;
use anyhow::Result;
use qzyrium_desktop::{
    generate_default_pac_script, render_custom_pac_script, DesktopSysProxy, PacServer,
};

impl DesktopBridgeHooks {
    pub(super) async fn apply_sys_proxy_from_settings(
        &self,
        enable: bool,
        s: &serde_json::Value,
        mixed_port: u16,
    ) -> Result<()> {
        if !enable {
            let dir = self.data_dir.clone();
            tokio::task::spawn_blocking(move || {
                DesktopSysProxy::apply_manual(false, "127.0.0.1", 0, &[], Some(&dir))
            })
            .await??;
            #[cfg(windows)]
            win_sys::stop_proxy_watchdog();
            *self.pac_server.lock().await = None;
            return Ok(());
        }
        let mode = s["sysProxy"]["mode"].as_str().unwrap_or("manual");
        let host = s["sysProxy"]["host"]
            .as_str()
            .unwrap_or("127.0.0.1")
            .to_string();
        let bypass: Vec<String> = s["sysProxy"]["bypass"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();

        if mode == "pac" {
            let custom_pac = s["sysProxy"]["pacScript"].as_str().unwrap_or("").trim();
            let script = if custom_pac.is_empty() {
                generate_default_pac_script(&host, mixed_port, &bypass)
            } else {
                render_custom_pac_script(custom_pac, &host, mixed_port)?
            };
            let mut guard = self.pac_server.lock().await;
            let pac_url = if let Some(ref srv) = *guard {
                srv.update_script(script);
                srv.pac_url()
            } else {
                let srv = PacServer::start(script).await?;
                let url = srv.pac_url();
                *guard = Some(srv);
                url
            };
            let dir = self.data_dir.clone();
            #[cfg(windows)]
            {
                let res = tokio::task::spawn_blocking(move || {
                    DesktopSysProxy::apply_pac(true, &pac_url, Some(&dir))
                })
                .await?;
                if res.is_ok() {
                    win_sys::ensure_proxy_watchdog_spawned(&self.data_dir);
                }
                res
            }
            #[cfg(not(windows))]
            {
                tokio::task::spawn_blocking(move || {
                    DesktopSysProxy::apply_pac(true, &pac_url, Some(&dir))
                })
                .await?
            }
        } else {
            let dir = self.data_dir.clone();
            tokio::task::spawn_blocking(move || {
                DesktopSysProxy::apply_manual(true, &host, mixed_port, &bypass, Some(&dir))
            })
            .await??;
            #[cfg(windows)]
            win_sys::ensure_proxy_watchdog_spawned(&self.data_dir);
            *self.pac_server.lock().await = None;
            Ok(())
        }
    }

    pub(crate) async fn clear_proxy(&self) -> Result<()> {
        #[cfg(windows)]
        {
            let res = self
                .apply_sys_proxy_from_settings(false, &serde_json::Value::Null, 0)
                .await;
            win_sys::stop_proxy_watchdog();
            res
        }
        #[cfg(not(windows))]
        {
            self.apply_sys_proxy_from_settings(false, &serde_json::Value::Null, 0)
                .await
        }
    }
}
