use super::DesktopBridgeHooks;
#[cfg(windows)]
use crate::win_sys;
use anyhow::Result;
use qzyrium_desktop::{
    generate_default_pac_script, render_custom_pac_script, DesktopSysProxy, PacServer,
};

impl DesktopBridgeHooks {
    /// Capture the currently applied system proxy from the recovery journal (if owned by this
    /// process) so a failed hot-reload can restore it after a pre-reload `clear_proxy()`.
    pub(super) async fn snapshot_active_sys_proxy(
        &self,
        current_settings: &serde_json::Value,
        fallback_port: u16,
    ) -> Option<(serde_json::Value, u16)> {
        let journal_file = self.data_dir.join("system-proxy-recovery.json");
        let bytes = tokio::fs::read(&journal_file).await.ok()?;
        let json: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
        if let Some(pid) = json["owner_pid"].as_u64() {
            if pid != u64::from(std::process::id()) {
                return None;
            }
        }
        let applied = &json["applied"];
        if applied["auto_config_url"]
            .as_str()
            .is_some_and(|u| !u.trim().is_empty())
        {
            let mut snap = current_settings.clone();
            if !snap.is_object() {
                snap = serde_json::json!({});
            }
            if !snap["sysProxy"].is_object() {
                snap["sysProxy"] = serde_json::json!({});
            }
            snap["sysProxy"]["mode"] = serde_json::Value::String("pac".to_string());
            return Some((snap, fallback_port));
        }
        if applied["proxy_enable"].as_u64() == Some(1) {
            let server = applied["proxy_server"].as_str()?.trim();
            let (host_part, port_part) = server.rsplit_once(':')?;
            let host = host_part.trim().trim_matches(['[', ']']);
            let port = port_part.trim().parse::<u16>().ok()?;
            if host.is_empty() || port == 0 {
                return None;
            }
            let bypass: Vec<String> = applied["proxy_override"]
                .as_str()
                .map(|ovr| {
                    ovr.split(';')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(String::from)
                        .collect()
                })
                .unwrap_or_default();
            let snap = serde_json::json!({
                "sysProxy": {
                    "mode": "manual",
                    "host": host,
                    "bypass": bypass,
                }
            });
            return Some((snap, port));
        }
        None
    }

    pub(super) async fn apply_sys_proxy_from_settings(
        &self,
        enable: bool,
        s: &serde_json::Value,
        mixed_port: u16,
    ) -> Result<()> {
        if !enable {
            let dir = self.data_dir.clone();
            let apply_res = tokio::task::spawn_blocking(move || {
                DesktopSysProxy::apply_manual(false, "127.0.0.1", 0, &[], Some(&dir))
            })
            .await;
            // Always tear down the local PAC server and proxy watchdog even if clearing the OS proxy failed.
            #[cfg(windows)]
            {
                let _ = tokio::task::spawn_blocking(win_sys::stop_proxy_watchdog).await;
            }
            *self.pac_server.lock().await = None;
            apply_res??;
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
                    let dir_wd = self.data_dir.clone();
                    let _ = tokio::task::spawn_blocking(move || {
                        win_sys::ensure_proxy_watchdog_spawned(&dir_wd);
                    })
                    .await;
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
            {
                let dir_wd = self.data_dir.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    win_sys::ensure_proxy_watchdog_spawned(&dir_wd);
                })
                .await;
            }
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
            let _ = tokio::task::spawn_blocking(win_sys::stop_proxy_watchdog).await;
            res
        }
        #[cfg(not(windows))]
        {
            self.apply_sys_proxy_from_settings(false, &serde_json::Value::Null, 0)
                .await
        }
    }
}
