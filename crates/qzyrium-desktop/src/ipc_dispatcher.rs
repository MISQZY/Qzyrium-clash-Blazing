use anyhow::Result;
use qzyrium_core::{
    ActiveConfigBuilder, AddProfileDto, MihomoApiClient, ProfileManager, SettingService,
};
use crate::events::AppEvent;
use crate::process_manager::MihomoSupervisor;
use crate::sys_proxy::DesktopSysProxy;
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use tao::event_loop::EventLoopProxy;
use tracing::{error, info, warn};

#[derive(Deserialize, Debug)]
pub struct IpcRequest {
    pub id: u64,
    pub channel: String,
    #[serde(default)]
    pub args: Vec<Value>,
}

pub struct IpcDispatcher {
    settings: Arc<SettingService>,
    profiles: Arc<ProfileManager>,
    supervisor: Arc<MihomoSupervisor>,
    api_client: Arc<MihomoApiClient>,
    event_proxy: EventLoopProxy<AppEvent>,
    _data_dir: PathBuf,
    run_dir: PathBuf,
    config_path: PathBuf,
    session_start: Arc<AtomicU64>,
}

impl IpcDispatcher {
    pub fn new(
        settings: Arc<SettingService>,
        profiles: Arc<ProfileManager>,
        supervisor: Arc<MihomoSupervisor>,
        api_client: Arc<MihomoApiClient>,
        event_proxy: EventLoopProxy<AppEvent>,
        data_dir: PathBuf,
        session_start: Arc<AtomicU64>,
    ) -> Self {
        let run_dir = data_dir.join("run");
        let config_path = run_dir.join("config.yaml");
        Self {
            settings,
            profiles,
            supervisor,
            api_client,
            event_proxy,
            _data_dir: data_dir,
            run_dir,
            config_path,
            session_start,
        }
    }

    pub fn send_reply(&self, id: u64, result: &Value, error: Option<&str>) {
        let script = match error {
            Some(err) => {
                let escaped_err = serde_json::to_string(err).unwrap_or_else(|_| "\"Internal Error\"".to_string());
                format!("window.__qzyrium_ipc_reply({}, null, {});", id, escaped_err)
            }
            None => {
                let serialized_res = serde_json::to_string(result).unwrap_or_else(|_| "null".to_string());
                format!("window.__qzyrium_ipc_reply({}, {}, null);", id, serialized_res)
            }
        };
        let _ = self.event_proxy.send_event(AppEvent::EvaluateScript(script));
    }

    pub fn emit_event(&self, event: &str, data: &Value) {
        let serialized_data = serde_json::to_string(data).unwrap_or_else(|_| "null".to_string());
        let script = format!("window.__qzyrium_ipc_emit('{}', {});", event, serialized_data);
        let _ = self.event_proxy.send_event(AppEvent::EvaluateScript(script));
    }

    pub async fn dispatch(self: Arc<Self>, req: IpcRequest) {
        let id = req.id;
        let channel = req.channel;
        let args = req.args;

        match self.handle_channel(&channel, args).await {
            Ok(val) => self.send_reply(id, &val, None),
            Err(e) => {
                error!("Error handling IPC channel {}: {}", channel, e);
                self.send_reply(id, &Value::Null, Some(&e.to_string()));
            }
        }
    }

    async fn handle_channel(&self, channel: &str, args: Vec<Value>) -> Result<Value> {
        match channel {
            // App / Lifecycle
            "app:get-boot-snapshot" => self.handle_get_boot_snapshot().await,
            "app:get-settings" => Ok(self.settings.get_value().await),
            "app:update-settings" => self.handle_update_settings(args.into_iter().next()).await,
            "app:minimize" => {
                let _ = self.event_proxy.send_event(AppEvent::Minimize);
                Ok(Value::Null)
            }
            "window:start-dragging" => {
                let _ = self.event_proxy.send_event(AppEvent::DragWindow);
                Ok(Value::Null)
            }
            "app:maximize" => {
                let _ = self.event_proxy.send_event(AppEvent::Maximize);
                Ok(Value::Null)
            }
            "app:close" => {
                let _ = self.event_proxy.send_event(AppEvent::Close);
                Ok(Value::Null)
            }
            "app:get-app-version" => Ok(json!("0.5.3")),
            "app:get-whats-new" => Ok(Value::Null),
            "app:get-updater-status" => Ok(json!({ "state": "idle" })),
            "app:check-updates" => Ok(Value::Null),
            "app:download-update" => Ok(Value::Null),
            "app:import-renderer-ready" => Ok(Value::Null),
            "app:complete-profile-import" => Ok(Value::Null),
            "window:set-titlebar-overlay" => Ok(Value::Null),
            "app:is-elevated" => Ok(json!(false)),
            "app:open-folder" => {
                if let Some(path) = args.first().and_then(|v| v.as_str()) {
                    #[cfg(windows)]
                    let _ = std::process::Command::new("explorer").arg(path).spawn();
                }
                Ok(Value::Null)
            }
            "app:open-url" => {
                if let Some(url) = args.first().and_then(|v| v.as_str()) {
                    #[cfg(windows)]
                    let _ = std::process::Command::new("cmd").args(["/c", "start", "", url]).spawn();
                }
                Ok(Value::Null)
            }
            "app:release-memory" => {
                Ok(Value::Null)
            }
            "app:copy-to-clipboard" => {
                if let Some(text) = args.first().and_then(|v| v.as_str()) {
                    #[cfg(windows)]
                    let _ = std::process::Command::new("powershell")
                        .args(["-NoProfile", "-Command", "Set-Clipboard", "-Value", &format!("@'\n{}\n'@", text)])
                        .spawn();
                }
                Ok(Value::Null)
            }
            "app:read-clipboard" => {
                #[cfg(windows)]
                let out = std::process::Command::new("powershell")
                    .args(["-NoProfile", "-Command", "Get-Clipboard"])
                    .output()
                    .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                    .unwrap_or_default();
                #[cfg(not(windows))]
                let out = String::new();
                Ok(json!(out))
            }

            // Kernel
            "kernel:get-status" => {
                let running = self.supervisor.is_running().await;
                Ok(json!(if running { "running" } else { "stopped" }))
            }
            "kernel:get-failure" => Ok(Value::Null),
            "kernel:get-session-started-at" => {
                let ts = self.session_start.load(Ordering::Relaxed);
                Ok(if ts > 0 { json!(ts) } else { Value::Null })
            }
            "kernel:start" => {
                self.supervisor.start(&self.run_dir, &self.config_path).await?;
                self.emit_event("event:core-status", &json!("running"));
                Ok(Value::Null)
            }
            "kernel:stop" => {
                self.supervisor.stop().await?;
                self.emit_event("event:core-status", &json!("stopped"));
                Ok(Value::Null)
            }
            "kernel:restart" => {
                self.supervisor.restart(&self.run_dir, &self.config_path).await?;
                self.emit_event("event:core-status", &json!("running"));
                Ok(Value::Null)
            }
            "kernel:get-version" => self.api_client.get_version().await.map(|v| json!(v)),
            "kernel:get-core-info" => self.api_client.get_version().await.map(|v| json!(v)),
            "kernel:get-rule-warning" => Ok(Value::Null),
            "kernel:update-geo-data" => Ok(Value::Null),
            "kernel:check-core-update" => Ok(json!({ "updateAvailable": false })),
            "kernel:install-core-update" => Ok(Value::Null),
            "kernel:switch-channel" => Ok(Value::Null),

            // Mihomo Core API
            "mihomo:get-configs" => self.api_client.get_configs().await.map(|c| json!(c)),
            "mihomo:get-effective-core" => Ok(Value::Null),
            "mihomo:get-config-preview" => Ok(Value::Null),
            "mihomo:patch-configs" => {
                if let Some(patch) = args.into_iter().next() {
                    self.api_client.patch_configs(patch).await?;
                }
                Ok(Value::Null)
            }
            "mihomo:get-proxies" => {
                let (groups, nodes) = self.api_client.get_proxies().await?;
                let mut map = serde_json::Map::new();
                for g in groups {
                    map.insert(g.name.clone(), json!({
                        "name": g.name,
                        "type": g.group_type,
                        "now": g.now,
                        "all": g.all
                    }));
                }
                for n in nodes {
                    map.insert(n.name.clone(), json!({
                        "name": n.name,
                        "type": n.node_type,
                        "history": if let Some(d) = n.delay { json!([{ "delay": d }]) } else { json!([]) }
                    }));
                }
                Ok(json!({ "proxies": map }))
            }
            "mihomo:get-providers" => Ok(json!({ "providers": {} })),
            "mihomo:select-proxy" => {
                if let (Some(group), Some(proxy)) = (args.get(0).and_then(|v| v.as_str()), args.get(1).and_then(|v| v.as_str())) {
                    self.api_client.select_proxy(group, proxy).await?;
                }
                Ok(Value::Null)
            }
            "mihomo:test-delay" => {
                let name = args.get(0).and_then(|v| v.as_str()).unwrap_or_default();
                let url = args.get(1).and_then(|v| v.as_str()).unwrap_or("http://www.gstatic.com/generate_204");
                let timeout = args.get(2).and_then(|v| v.as_u64()).unwrap_or(5000);
                self.api_client.test_delay(name, Some(url), Some(timeout)).await.map(|d| json!(d))
            }
            "mihomo:get-rules" => self.api_client.get_rules().await.map(|r| json!({ "rules": r })),
            "mihomo:get-connections" => self.api_client.get_connections().await.map(|c| json!({ "connections": c })),
            "mihomo:get-globe-locations" => Ok(json!({ "origin": null, "routes": [], "status": "ready" })),
            "mihomo:check-services" => Ok(json!([])),
            "mihomo:close-connection" => {
                if let Some(conn_id) = args.first().and_then(|v| v.as_str()) {
                    self.api_client.close_connection(conn_id).await?;
                }
                Ok(Value::Null)
            }
            "mihomo:close-all-connections" => {
                Ok(Value::Null)
            }

            // Profiles
            "profile:get-list" => {
                let list = self.profiles.get_profiles().await;
                Ok(json!(list))
            }
            "profile:get-active" => {
                let active_id = self.profiles.get_active_profile_id().await;
                if let Some(id) = active_id {
                    let p = self.profiles.get_profile_by_id(&id).await;
                    Ok(json!(p))
                } else {
                    Ok(Value::Null)
                }
            }
            "profile:set-active" => {
                let id = args.first().and_then(|v| v.as_str()).unwrap_or_default();
                self.profiles.set_active_profile_id(Some(id.to_string())).await;
                self.reload_active_profile().await?;
                Ok(Value::Null)
            }
            "profile:add" => {
                let dto: AddProfileDto = serde_json::from_value(args.into_iter().next().unwrap_or(Value::Null))?;
                let profile = self.profiles.add_profile(dto).await?;
                Ok(json!(profile))
            }
            "profile:delete" => {
                let id = args.first().and_then(|v| v.as_str()).unwrap_or_default();
                self.profiles.delete_profile(id).await?;
                Ok(Value::Null)
            }
            "profile:update" => {
                let id = args.first().and_then(|v| v.as_str()).unwrap_or_default();
                let updated = self.profiles.update_profile(id).await?;
                Ok(json!(updated))
            }
            "profile:get-raw-config" => {
                let id = args.first().and_then(|v| v.as_str()).unwrap_or_default();
                let content = self.profiles.get_profile_content(id).await?;
                Ok(json!(content))
            }
            "profile:save-raw-config" => {
                let id = args.get(0).and_then(|v| v.as_str()).unwrap_or_default();
                let content = args.get(1).and_then(|v| v.as_str()).unwrap_or_default();
                self.profiles.save_profile_content(id, content).await?;
                Ok(Value::Null)
            }
            "profile:get-custom-rules" => Ok(json!([])),
            "profile:save-custom-rules" => Ok(Value::Null),
            "profile:validate-custom-rules" => Ok(json!({ "valid": true })),
            "profile:update-info" => Ok(Value::Null),

            // SysProxy
            "sysproxy:get-status" => {
                let settings_val = self.settings.get_value().await;
                let mixed_port = settings_val["kernel"]["mixedPort"].as_u64().unwrap_or(7895) as u16;
                let enabled = settings_val["sysProxy"]["enable"].as_bool().unwrap_or(false);
                Ok(json!({
                    "enabled": enabled,
                    "mode": "manual",
                    "host": "127.0.0.1",
                    "port": mixed_port
                }))
            }
            "sysproxy:set" => {
                let enable = args.first().and_then(|v| v.as_bool()).unwrap_or(false);
                let settings_val = self.settings.get_value().await;
                let mixed_port = settings_val["kernel"]["mixedPort"].as_u64().unwrap_or(7895) as u16;

                let _ = self.settings.update_value(json!({ "sysProxy": { "enable": enable } })).await;
                if let Err(e) = DesktopSysProxy::set_proxy(enable, "127.0.0.1", mixed_port) {
                    warn!("System proxy update warning: {}", e);
                }
                Ok(Value::Null)
            }

            // Theme & Custom Themes
            "theme:get-custom-themes" => Ok(json!([])),
            "theme:save-custom-theme" => Ok(Value::Null),
            "theme:delete-custom-theme" => Ok(Value::Null),

            other => {
                info!("Unhandled IPC channel: {}", other);
                Ok(Value::Null)
            }
        }
    }

    async fn handle_get_boot_snapshot(&self) -> Result<Value> {
        let settings = self.settings.get_value().await;
        let profiles = self.profiles.get_profiles().await;
        let active_id = self.profiles.get_active_profile_id().await;
        let active_profile = if let Some(ref id) = active_id {
            self.profiles.get_profile_by_id(id).await
        } else {
            None
        };
        let running = self.supervisor.is_running().await;
        let ts = self.session_start.load(Ordering::Relaxed);
        let mixed_port = settings["kernel"]["mixedPort"].as_u64().unwrap_or(7895) as u16;
        let sys_proxy_enabled = settings["sysProxy"]["enable"].as_bool().unwrap_or(false);

        Ok(json!({
            "settings": settings,
            "profiles": profiles,
            "activeProfile": active_profile,
            "coreStatus": if running { "running" } else { "stopped" },
            "sessionStartedAt": if ts > 0 { json!(ts) } else { Value::Null },
            "coreFailure": null,
            "sysProxy": {
                "enabled": sys_proxy_enabled,
                "mode": "manual",
                "host": "127.0.0.1",
                "port": mixed_port
            }
        }))
    }

    async fn handle_update_settings(&self, patch_opt: Option<Value>) -> Result<Value> {
        let patch = patch_opt.unwrap_or(Value::Null);
        let updated = self.settings.update_value(patch).await?;
        self.emit_event("event:settings-changed", &Value::Null);
        Ok(updated)
    }

    async fn reload_active_profile(&self) -> Result<()> {
        let settings = self.settings.get_value().await;
        let active_id = self.profiles.get_active_profile_id().await;
        if let Some(id) = active_id {
            if let Ok(content) = self.profiles.get_profile_content(&id).await {
                let builder = ActiveConfigBuilder::from_settings(settings);
                let built_yaml = builder.render(&content)?;
                let run_path = self.run_dir.join("config.yaml");
                if let Some(parent) = run_path.parent() {
                    tokio::fs::create_dir_all(parent).await?;
                }
                tokio::fs::write(&run_path, built_yaml).await?;
                info!("Active config rewritten, restarting supervisor...");
                let _ = self.supervisor.restart(&self.run_dir, &self.config_path).await;
            }
        }
        Ok(())
    }
}
