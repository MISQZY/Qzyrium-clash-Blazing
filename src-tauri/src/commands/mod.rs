use crate::core::{ActiveConfigBuilder, MihomoApiClient, MihomoProcessManager};
use crate::profile::models::{AddProfileDto, CustomRuleItem, ProfileInfoPatch};
use crate::profile::ProfileRepository;
use crate::settings::SettingService;
use crate::sys::{is_elevated, restart_as_admin, SysProxyService};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::Mutex;
use tracing::warn;

pub struct AppState {
    pub process_mgr: Arc<MihomoProcessManager>,
    pub api_client: Arc<Mutex<MihomoApiClient>>,
    pub profile_repo: Arc<ProfileRepository>,
    pub sys_proxy: Arc<Mutex<SysProxyService>>,
    pub settings_service: Arc<SettingService>,
    pub data_dir: PathBuf,
}

#[tauri::command]
pub async fn ipc_invoke(
    channel: String,
    payload: Vec<Value>,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<Value, String> {
    match channel.as_str() {
        // Kernel commands
        "kernel:get-status" => {
            let status = state.process_mgr.get_state().await;
            Ok(serde_json::to_value(status).unwrap_or(Value::Null))
        }
        "kernel:get-failure" => {
            let failure = state.process_mgr.get_failure().await;
            Ok(serde_json::to_value(failure).unwrap_or(Value::Null))
        }
        "kernel:get-session-started-at" => {
            let started = state.process_mgr.get_session_started_at().await;
            Ok(serde_json::to_value(started).unwrap_or(Value::Null))
        }
        "kernel:get-rule-warning" => Ok(Value::Null),
        "kernel:start" => {
            let (mixed, controller, secret, tun) = state.settings_service.get_core_ports().await;
            let active_profile = state.profile_repo.get_active().await;

            let profile_yaml = match active_profile {
                Some(p) => state.profile_repo.get_raw_config(&p.id).await.ok().flatten().unwrap_or_default(),
                None => "".to_string(),
            };

            let config_path = state.data_dir.join("active-config.yaml");
            let builder = ActiveConfigBuilder::new(mixed, controller, secret, tun);
            builder.build_and_write(&profile_yaml, &config_path).map_err(|e| e.to_string())?;

            let binary_path = state.data_dir.join("resources").join("sidecar").join("mihomo.exe");
            let _ = state.process_mgr.start(binary_path, config_path, state.data_dir.clone()).await?;
            Ok(Value::Null)
        }
        "kernel:stop" => {
            state.process_mgr.stop().await?;
            Ok(Value::Null)
        }
        "kernel:restart" => {
            let _ = state.process_mgr.stop().await;
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            let (mixed, controller, secret, tun) = state.settings_service.get_core_ports().await;
            let active_profile = state.profile_repo.get_active().await;
            let profile_yaml = match active_profile {
                Some(p) => state.profile_repo.get_raw_config(&p.id).await.ok().flatten().unwrap_or_default(),
                None => "".to_string(),
            };
            let config_path = state.data_dir.join("active-config.yaml");
            let builder = ActiveConfigBuilder::new(mixed, controller, secret, tun);
            builder.build_and_write(&profile_yaml, &config_path).map_err(|e| e.to_string())?;
            let binary_path = state.data_dir.join("resources").join("sidecar").join("mihomo.exe");
            let _ = state.process_mgr.start(binary_path, config_path, state.data_dir.clone()).await?;
            Ok(Value::Null)
        }
        "kernel:get-version" => {
            Ok(serde_json::json!({
                "version": "1.19.0",
                "meta": true,
                "premium": true
            }))
        }
        "kernel:get-core-info" => {
            Ok(serde_json::json!({
                "channel": "stable",
                "currentVersion": "1.19.0",
                "latestVersion": "1.19.0"
            }))
        }

        // Mihomo Core commands
        "mihomo:get-configs" => {
            let client = state.api_client.lock().await;
            client.get_configs().await.map_err(|e| e.to_string())
        }
        "mihomo:get-effective-core" => {
            let (mixed, controller, _, _) = state.settings_service.get_core_ports().await;
            Ok(serde_json::json!({
                "mixedPort": mixed,
                "controllerPort": controller,
                "mode": "rule",
                "logLevel": "info"
            }))
        }
        "mihomo:get-config-preview" => {
            let config_path = state.data_dir.join("active-config.yaml");
            let content = std::fs::read_to_string(config_path).unwrap_or_default();
            Ok(serde_json::json!({ "preview": content }))
        }
        "mihomo:patch-configs" => {
            let patch = payload.first().cloned().unwrap_or(Value::Null);
            let client = state.api_client.lock().await;
            client.patch_configs(patch).await.map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        "mihomo:get-proxies" => {
            let client = state.api_client.lock().await;
            client.get_proxies().await.map_err(|e| e.to_string())
        }
        "mihomo:select-proxy" => {
            let group = payload.get(0).and_then(|v| v.as_str()).unwrap_or_default();
            let proxy = payload.get(1).and_then(|v| v.as_str()).unwrap_or_default();
            let client = state.api_client.lock().await;
            client.select_proxy(group, proxy).await.map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        "mihomo:test-delay" => {
            let name = payload.get(0).and_then(|v| v.as_str()).unwrap_or_default();
            let url = payload.get(1).and_then(|v| v.as_str());
            let timeout = payload.get(2).and_then(|v| v.as_u64());
            let client = state.api_client.lock().await;
            let delay = client.test_delay(name, url, timeout).await.map_err(|e| e.to_string())?;
            Ok(serde_json::json!(delay))
        }
        "mihomo:get-rules" => {
            let client = state.api_client.lock().await;
            client.get_rules().await.map_err(|e| e.to_string())
        }
        "mihomo:get-connections" => {
            let client = state.api_client.lock().await;
            client.get_connections().await.map_err(|e| e.to_string())
        }
        "mihomo:close-connection" => {
            let id = payload.get(0).and_then(|v| v.as_str()).unwrap_or_default();
            let client = state.api_client.lock().await;
            client.close_connection(id).await.map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        "mihomo:close-all-connections" => {
            let client = state.api_client.lock().await;
            client.close_all_connections().await.map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        "mihomo:get-globe-locations" => {
            Ok(serde_json::json!({
                "locations": [],
                "routes": []
            }))
        }

        // Profiles commands
        "profile:get-list" => {
            let list = state.profile_repo.get_list().await;
            Ok(serde_json::to_value(list).unwrap_or(Value::Array(vec![])))
        }
        "profile:get-active" => {
            let active = state.profile_repo.get_active().await;
            Ok(serde_json::to_value(active).unwrap_or(Value::Null))
        }
        "profile:set-active" => {
            let id = payload.get(0).and_then(|v| v.as_str()).unwrap_or_default();
            state.profile_repo.set_active(id).await.map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        "profile:add" => {
            let dto_val = payload.first().cloned().unwrap_or(Value::Null);
            let dto: AddProfileDto = serde_json::from_value(dto_val).map_err(|e| e.to_string())?;
            let created = state.profile_repo.add(dto).await.map_err(|e| e.to_string())?;
            Ok(serde_json::to_value(created).unwrap_or(Value::Null))
        }
        "profile:delete" => {
            let id = payload.get(0).and_then(|v| v.as_str()).unwrap_or_default();
            state.profile_repo.delete(id).await.map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        "profile:update" => {
            let id = payload.get(0).and_then(|v| v.as_str()).unwrap_or_default();
            state.profile_repo.update(id).await.map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        "profile:get-raw-config" => {
            let id = payload.get(0).and_then(|v| v.as_str()).unwrap_or_default();
            let config = state.profile_repo.get_raw_config(id).await.map_err(|e| e.to_string())?;
            Ok(serde_json::to_value(config).unwrap_or(Value::Null))
        }
        "profile:save-raw-config" => {
            let id = payload.get(0).and_then(|v| v.as_str()).unwrap_or_default();
            let content = payload.get(1).and_then(|v| v.as_str()).unwrap_or_default();
            state.profile_repo.save_raw_config(id, content).await.map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        "profile:update-info" => {
            let id = payload.get(0).and_then(|v| v.as_str()).unwrap_or_default();
            let patch_val = payload.get(1).cloned().unwrap_or(Value::Null);
            let patch: ProfileInfoPatch = serde_json::from_value(patch_val).map_err(|e| e.to_string())?;
            let updated = state.profile_repo.update_info(id, patch).await.map_err(|e| e.to_string())?;
            Ok(serde_json::to_value(updated).unwrap_or(Value::Null))
        }
        "profile:get-custom-rules" => {
            let id = payload.get(0).and_then(|v| v.as_str()).unwrap_or_default();
            let rules = state.profile_repo.get_custom_rules(id).await.map_err(|e| e.to_string())?;
            Ok(serde_json::to_value(rules).unwrap_or(Value::Array(vec![])))
        }
        "profile:save-custom-rules" => {
            let id = payload.get(0).and_then(|v| v.as_str()).unwrap_or_default();
            let rules_val = payload.get(1).cloned().unwrap_or(Value::Null);
            let rules: Vec<CustomRuleItem> = serde_json::from_value(rules_val).map_err(|e| e.to_string())?;
            state.profile_repo.save_custom_rules(id, rules).await.map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }

        // System Proxy commands
        "sysproxy:get-status" => {
            let sp = state.sys_proxy.lock().await;
            let enabled = sp.get_status().unwrap_or(false);
            Ok(serde_json::json!({
                "enabled": enabled,
                "mode": "manual",
                "port": 7895,
                "host": "127.0.0.1"
            }))
        }
        "sysproxy:set" => {
            let enable = payload.first().and_then(|v| v.as_bool()).unwrap_or(false);
            let sp = state.sys_proxy.lock().await;
            sp.set_proxy(enable).map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }

        // Settings commands
        "app:get-settings" => {
            let cfg = state.settings_service.get_value().await;
            Ok(cfg)
        }
        "app:update-settings" => {
            let patch = payload.first().cloned().unwrap_or(Value::Null);
            let updated = state.settings_service.update_value(patch).await.map_err(|e| e.to_string())?;
            let _ = app.emit("settings:changed", ());
            Ok(updated)
        }

        // Window & App commands
        "app:minimize" => {
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.minimize();
            }
            Ok(Value::Null)
        }
        "app:maximize" => {
            if let Some(win) = app.get_webview_window("main") {
                if win.is_maximized().unwrap_or(false) {
                    let _ = win.unmaximize();
                } else {
                    let _ = win.maximize();
                }
            }
            Ok(Value::Null)
        }
        "app:close" => {
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.hide(); // Hide to tray
            }
            Ok(Value::Null)
        }
        "app:open-url" => {
            if let Some(url) = payload.first().and_then(|v| v.as_str()) {
                let _ = open::that(url);
            }
            Ok(Value::Null)
        }
        "app:is-elevated" => {
            Ok(serde_json::json!(is_elevated()))
        }
        "app:restart-as-admin" => {
            restart_as_admin().map_err(|e| e.to_string())?;
            Ok(Value::Null)
        }
        "app:get-app-version" => {
            Ok(serde_json::json!("0.3.2"))
        }
        "app:check-updates" | "app:get-updater-status" => {
            Ok(serde_json::json!({
                "status": "idle",
                "updateAvailable": false
            }))
        }
        "app:get-whats-new" => Ok(Value::Null),
        "app:get-boot-snapshot" => {
            let settings = state.settings_service.get_value().await;
            let profiles = state.profile_repo.get_list().await;
            let active_profile = state.profile_repo.get_active().await;
            let core_status = state.process_mgr.get_state().await;
            let session_started = state.process_mgr.get_session_started_at().await;
            let sp = state.sys_proxy.lock().await;
            let sp_enabled = sp.get_status().unwrap_or(false);

            Ok(serde_json::json!({
                "coreFailure": null,
                "settings": settings,
                "profiles": profiles,
                "activeProfile": active_profile,
                "coreStatus": core_status,
                "sessionStartedAt": session_started,
                "sysProxy": {
                    "enabled": sp_enabled,
                    "mode": "manual",
                    "port": 7895,
                    "host": "127.0.0.1"
                }
            }))
        }

        // Themes
        "theme:get-custom-themes" => {
            Ok(serde_json::json!({
                "themes": [],
                "skippedFiles": []
            }))
        }

        other => {
            warn!("Unhandled IPC channel requested: {}", other);
            Ok(Value::Null)
        }
    }
}
