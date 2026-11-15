use crate::core::{CoreState, MihomoApiClient, MihomoProcessManager};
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

pub fn resolve_mihomo_path(app: &AppHandle, data_dir: &std::path::Path) -> PathBuf {
    // 1. Data dir override
    let p = data_dir.join("resources").join("sidecar").join("mihomo.exe");
    if p.exists() {
        return p;
    }

    // 2. Resource dir from Tauri
    if let Ok(res_dir) = app.path().resource_dir() {
        let p = res_dir.join("resources").join("sidecar").join("mihomo.exe");
        if p.exists() {
            return p;
        }
    }

    // 3. Beside current executable
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            let p = parent.join("resources").join("sidecar").join("mihomo.exe");
            if p.exists() {
                return p;
            }
            let p_up = parent.join("_up_").join("resources").join("sidecar").join("mihomo.exe");
            if p_up.exists() {
                return p_up;
            }
        }
    }

    // 4. Working directory
    let cwd_p = PathBuf::from("resources").join("sidecar").join("mihomo.exe");
    if cwd_p.exists() {
        return cwd_p;
    }

    let parent_cwd_p = PathBuf::from("..").join("resources").join("sidecar").join("mihomo.exe");
    if parent_cwd_p.exists() {
        return parent_cwd_p;
    }

    data_dir.join("resources").join("sidecar").join("mihomo.exe")
}

pub fn resolve_files_dir(app: &AppHandle, data_dir: &std::path::Path) -> Option<PathBuf> {
    let candidates = [
        data_dir.join("resources").join("files"),
        app.path().resource_dir().map(|r| r.join("resources").join("files")).unwrap_or_default(),
        app.path().resource_dir().map(|r| r.join("_up_").join("resources").join("files")).unwrap_or_default(),
        std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.join("resources").join("files"))).unwrap_or_default(),
        std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.join("_up_").join("resources").join("files"))).unwrap_or_default(),
        PathBuf::from("resources").join("files"),
        PathBuf::from("..").join("resources").join("files"),
    ];

    for candidate in candidates {
        if candidate.exists() && candidate.is_dir() {
            return Some(candidate);
        }
    }
    None
}

pub fn install_geo_resources(app: &AppHandle, data_dir: &std::path::Path) {
    if let Some(files_dir) = resolve_files_dir(app, data_dir) {
        for file in &["country.mmdb", "geosite.dat", "geoip.dat"] {
            let src = files_dir.join(file);
            let dst = data_dir.join(file);
            if src.exists() {
                let should_copy = if !dst.exists() {
                    true
                } else if let (Ok(src_meta), Ok(dst_meta)) = (src.metadata(), dst.metadata()) {
                    src_meta.len() != dst_meta.len()
                } else {
                    false
                };

                if should_copy {
                    if let Err(e) = std::fs::copy(&src, &dst) {
                        tracing::warn!("Failed to copy geo database {:?}: {}", file, e);
                    } else {
                        tracing::info!("Synchronized geo database {:?} to {:?}", file, dst);
                    }
                }
            }
        }
    }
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
            crate::tray::start_core_internal(&app, &state).await?;
            if let Some(tray) = app.try_state::<tauri::tray::TrayIcon>() {
                crate::tray::refresh_tray_menu(&app, &tray, &state).await;
            }
            Ok(Value::Null)
        }
        "kernel:stop" => {
            crate::tray::stop_core_internal(&state).await?;
            if let Some(tray) = app.try_state::<tauri::tray::TrayIcon>() {
                crate::tray::refresh_tray_menu(&app, &tray, &state).await;
            }
            Ok(Value::Null)
        }
        "kernel:restart" => {
            let _ = crate::tray::stop_core_internal(&state).await;
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            crate::tray::start_core_internal(&app, &state).await?;
            if let Some(tray) = app.try_state::<tauri::tray::TrayIcon>() {
                crate::tray::refresh_tray_menu(&app, &tray, &state).await;
            }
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
        "kernel:check-core-update" => {
            Ok(serde_json::json!({
                "status": "idle",
                "updateAvailable": false
            }))
        }
        "kernel:install-core-update" | "kernel:switch-channel" => {
            Ok(serde_json::json!({
                "channel": "stable",
                "currentVersion": "1.19.0",
                "latestVersion": "1.19.0"
            }))
        }

        // Mihomo Core commands
        "mihomo:get-configs" => {
            let (mixed, _, _, _) = state.settings_service.get_core_ports().await;
            if state.process_mgr.get_state().await != CoreState::Running {
                return Ok(serde_json::json!({
                    "port": mixed,
                    "socks-port": 0,
                    "mixed-port": mixed,
                    "mode": "rule",
                    "log-level": "info"
                }));
            }
            let client = state.api_client.lock().await;
            match client.get_configs().await {
                Ok(cfg) => Ok(cfg),
                Err(_) => Ok(serde_json::json!({
                    "port": mixed,
                    "socks-port": 0,
                    "mixed-port": mixed,
                    "mode": "rule",
                    "log-level": "info"
                })),
            }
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
            if state.process_mgr.get_state().await == CoreState::Running {
                let patch = payload.first().cloned().unwrap_or(Value::Null);
                let client = state.api_client.lock().await;
                let _ = client.patch_configs(patch).await;
            }
            Ok(Value::Null)
        }
        "mihomo:get-proxies" => {
            if state.process_mgr.get_state().await != CoreState::Running {
                if let Some(active) = state.profile_repo.get_active().await {
                    if let Ok(Some(yaml)) = state.profile_repo.get_raw_config(&active.id).await {
                        return Ok(crate::core::config_builder::parse_offline_proxies(&yaml));
                    }
                }
                return Ok(serde_json::json!({}));
            }
            let client = state.api_client.lock().await;
            match client.get_proxies().await {
                Ok(proxies) => Ok(proxies),
                Err(_) => {
                    if let Some(active) = state.profile_repo.get_active().await {
                        if let Ok(Some(yaml)) = state.profile_repo.get_raw_config(&active.id).await {
                            return Ok(crate::core::config_builder::parse_offline_proxies(&yaml));
                        }
                    }
                    Ok(serde_json::json!({}))
                }
            }
        }
        "mihomo:select-proxy" => {
            let group = payload.get(0).and_then(|v| v.as_str()).unwrap_or_default();
            let proxy = payload.get(1).and_then(|v| v.as_str()).unwrap_or_default();
            if state.process_mgr.get_state().await == CoreState::Running {
                let client = state.api_client.lock().await;
                let _ = client.select_proxy(group, proxy).await;
                if state.settings_service.get_value().await["general"]["autoCloseConnection"].as_bool().unwrap_or(false) {
                    let _ = client.close_all_connections().await;
                }
            }
            Ok(Value::Null)
        }
        "mihomo:test-delay" => {
            if state.process_mgr.get_state().await != CoreState::Running {
                return Ok(serde_json::json!(0));
            }
            let name = payload.get(0).and_then(|v| v.as_str()).unwrap_or_default();
            let url = payload.get(1).and_then(|v| v.as_str());
            let timeout = payload.get(2).and_then(|v| v.as_u64());
            let client = state.api_client.lock().await;
            let delay = client.test_delay(name, url, timeout).await.unwrap_or(0);
            Ok(serde_json::json!(delay))
        }
        "mihomo:get-rules" => {
            if state.process_mgr.get_state().await != CoreState::Running {
                return Ok(serde_json::json!([]));
            }
            let client = state.api_client.lock().await;
            match client.get_rules().await {
                Ok(rules) => Ok(rules),
                Err(_) => Ok(serde_json::json!([])),
            }
        }
        "mihomo:get-connections" => {
            if state.process_mgr.get_state().await != CoreState::Running {
                return Ok(serde_json::json!({
                    "downloadTotal": 0,
                    "uploadTotal": 0,
                    "connections": []
                }));
            }
            let client = state.api_client.lock().await;
            match client.get_connections().await {
                Ok(conns) => Ok(conns),
                Err(_) => Ok(serde_json::json!({
                    "downloadTotal": 0,
                    "uploadTotal": 0,
                    "connections": []
                })),
            }
        }
        "mihomo:get-providers" => {
            if state.process_mgr.get_state().await != CoreState::Running {
                return Ok(serde_json::json!([]));
            }
            let kind = payload.first().and_then(|v| v.as_str()).unwrap_or("proxy");
            let client = state.api_client.lock().await;
            match client.get_providers(kind).await {
                Ok(prov) => Ok(prov),
                Err(_) => Ok(serde_json::json!([])),
            }
        }
        "mihomo:update-provider" => {
            if state.process_mgr.get_state().await == CoreState::Running {
                let kind = payload.get(0).and_then(|v| v.as_str()).unwrap_or("proxy");
                let name = payload.get(1).and_then(|v| v.as_str()).unwrap_or_default();
                let client = state.api_client.lock().await;
                let _ = client.update_provider(kind, name).await;
            }
            Ok(Value::Null)
        }
        "mihomo:close-connection" => {
            if state.process_mgr.get_state().await == CoreState::Running {
                let id = payload.get(0).and_then(|v| v.as_str()).unwrap_or_default();
                let client = state.api_client.lock().await;
                let _ = client.close_connection(id).await;
            }
            Ok(Value::Null)
        }
        "mihomo:close-all-connections" => {
            if state.process_mgr.get_state().await == CoreState::Running {
                let client = state.api_client.lock().await;
                let _ = client.close_all_connections().await;
            }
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
            if let Some(tray) = app.try_state::<tauri::tray::TrayIcon>() {
                crate::tray::refresh_tray_menu(&app, &tray, &state).await;
            }
            Ok(Value::Null)
        }
        "profile:add" => {
            let dto_val = payload.first().cloned().unwrap_or(Value::Null);
            let dto: AddProfileDto = serde_json::from_value(dto_val).map_err(|e| e.to_string())?;
            let created = state.profile_repo.add(dto).await.map_err(|e| e.to_string())?;
            if let Some(tray) = app.try_state::<tauri::tray::TrayIcon>() {
                crate::tray::refresh_tray_menu(&app, &tray, &state).await;
            }
            Ok(serde_json::to_value(created).unwrap_or(Value::Null))
        }
        "profile:delete" => {
            let id = payload.get(0).and_then(|v| v.as_str()).unwrap_or_default();
            state.profile_repo.delete(id).await.map_err(|e| e.to_string())?;
            if let Some(tray) = app.try_state::<tauri::tray::TrayIcon>() {
                crate::tray::refresh_tray_menu(&app, &tray, &state).await;
            }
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
            drop(sp);
            if let Some(tray) = app.try_state::<tauri::tray::TrayIcon>() {
                crate::tray::refresh_tray_menu(&app, &tray, &state).await;
            }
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
            let (mixed, controller, secret, _) = state.settings_service.get_core_ports().await;
            state.sys_proxy.lock().await.set_port(mixed);
            state.api_client.lock().await.update_target(controller, secret);
            let _ = app.emit("settings:changed", ());
            let _ = app.emit("event:settings-changed", ());
            if let Some(tray) = app.try_state::<tauri::tray::TrayIcon>() {
                crate::tray::refresh_tray_menu(&app, &tray, &state).await;
            }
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
        "theme:save-custom-theme" | "theme:delete-custom-theme" => {
            Ok(serde_json::json!([]))
        }
        "config:open-json-file" => Ok(Value::Null),
        "config:save-text-file" => Ok(serde_json::json!(false)),

        // Miscellaneous app handlers
        "window:set-titlebar-overlay" => Ok(Value::Null),
        "app:open-folder" => {
            let target = payload.first().and_then(|v| v.as_str()).unwrap_or("data");
            let folder_path = match target {
                "profiles" => state.data_dir.join("profiles"),
                "logs" | "appLogs" | "connectionLogs" => state.data_dir.join("logs"),
                _ => state.data_dir.clone(),
            };
            let _ = std::fs::create_dir_all(&folder_path);
            let _ = open::that(&folder_path);
            Ok(Value::Null)
        }
        "app:copy-to-clipboard" => Ok(serde_json::json!(true)),
        "app:set-shortcut-recording" => Ok(Value::Null),
        "app:export-backup" | "app:import-backup" | "app:export-diagnostics" => Ok(serde_json::json!(false)),
        "app:enter-core-only" => Ok(Value::Null),
        "app:get-process-icon" => Ok(Value::Null),
        "app:complete-profile-import" => Ok(Value::Null),
        "profile:validate-custom-rules" => {
            let rules_val = payload.get(1).cloned().unwrap_or(Value::Array(vec![]));
            Ok(rules_val)
        }

        other => {
            warn!("Unhandled IPC channel requested: {}", other);
            Ok(Value::Null)
        }
    }
}
