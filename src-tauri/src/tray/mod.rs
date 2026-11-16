pub mod localization;
pub mod menu_builder;

use crate::commands::AppState;
use crate::core::config_builder::ActiveConfigBuilder;
use crate::core::CoreState;
use menu_builder::build_tray_context_menu;
use serde_json::Value;
use std::collections::HashMap;
use tauri::tray::TrayIcon;
use tauri::{AppHandle, Emitter, Manager};

pub async fn get_cached_proxies(state: &AppState) -> HashMap<String, Value> {
    if state.process_mgr.get_state().await == CoreState::Running {
        let client = state.api_client.lock().await.clone();
        if let Ok(Value::Object(map)) = client.get_proxies().await {
            return map.into_iter().collect();
        }
    } else if let Some(active) = state.profile_repo.get_active().await {
        if let Ok(Some(yaml)) = state.profile_repo.get_raw_config(&active.id).await {
            if let Value::Object(map) = crate::core::config_builder::parse_offline_proxies(&yaml) {
                return map.into_iter().collect();
            }
        }
    }
    HashMap::new()
}

pub async fn build_tray_menu(
    app: &AppHandle,
    state: &AppState,
) -> Result<(tauri::menu::Menu<tauri::Wry>, String), tauri::Error> {
    let settings = state.settings_service.get_value().await;
    let lang = settings
        .get("general")
        .and_then(|g| g.get("language"))
        .and_then(|l| l.as_str())
        .unwrap_or("en");

    let is_running = state.process_mgr.get_state().await == CoreState::Running;
    let tooltip = localization::get_tray_tooltip(lang, is_running, 0, 0);

    let proxies = get_cached_proxies(state).await;
    let menu = build_tray_context_menu(app, state, &proxies, lang).await?;
    Ok((menu, tooltip))
}

pub async fn refresh_tray_menu(app: &AppHandle, tray: &TrayIcon, state: &AppState) {
    if let Ok((menu, tooltip)) = build_tray_menu(app, state).await {
        let _ = tray.set_menu(Some(menu));
        let _ = tray.set_tooltip(Some(tooltip));
    }
}

pub async fn handle_tray_action(app: &AppHandle, state: &AppState, id: &str) {
    match id {
        "open" | "show_window" => {
            state.core_only.store(false, std::sync::atomic::Ordering::SeqCst);
            if let Some(window) = app.get_webview_window("main") {
                let is_minimized = window.is_minimized().unwrap_or(false);
                let is_visible = window.is_visible().unwrap_or(false);
                let is_focused = window.is_focused().unwrap_or(false);

                if !is_visible || is_minimized {
                    let _ = window.show();
                    let _ = window.unminimize();
                    let _ = window.set_focus();
                    let _ = app.emit("event:window-visibility", true);
                } else if !is_focused {
                    let _ = window.set_focus();
                } else {
                    let _ = window.hide();
                    let _ = app.emit("event:window-visibility", false);
                }
            }
            if let Some(tray) = app.try_state::<TrayIcon>() {
                refresh_tray_menu(app, &tray, state).await;
            }
        }
        "toggle_core_only" => {
            let current = state.core_only.load(std::sync::atomic::Ordering::SeqCst);
            let next = !current;
            state.core_only.store(next, std::sync::atomic::Ordering::SeqCst);
            if next {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.hide();
                    let _ = app.emit("event:window-visibility", false);
                }
            } else {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.show();
                    let _ = window.unminimize();
                    let _ = window.set_focus();
                    let _ = app.emit("event:window-visibility", true);
                }
            }
            if let Some(tray) = app.try_state::<TrayIcon>() {
                refresh_tray_menu(app, &tray, state).await;
            }
        }
        "toggle_core" => {
            let current_state = state.process_mgr.get_state().await;
            if current_state == CoreState::Running {
                let _ = stop_core_internal(state).await;
            } else {
                let _ = start_core_internal(app, state).await;
            }
            if let Some(tray) = app.try_state::<TrayIcon>() {
                refresh_tray_menu(app, &tray, state).await;
            }
        }
        "restart" | "restart_core" => {
            let _ = stop_core_internal(state).await;
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            let _ = start_core_internal(app, state).await;
            if let Some(tray) = app.try_state::<TrayIcon>() {
                refresh_tray_menu(app, &tray, state).await;
            }
        }
        "routing_type:off" => {
            let settings = state.settings_service.get_value().await;
            let _ = state.sys_proxy.lock().await.apply_proxy(false, &settings, 0).await;
            let patch = serde_json::json!({
                "sysProxy": { "enable": false },
                "kernel": { "tun": { "enable": false } }
            });
            let _ = state.settings_service.update_value(patch).await;
            if state.process_mgr.get_state().await == CoreState::Running {
                let _ = stop_core_internal(state).await;
                let _ = start_core_internal(app, state).await;
            }
            let _ = app.emit("settings:changed", ());
            let _ = app.emit("event:settings-changed", ());
        }
        "routing_type:sysproxy" => {
            let settings = state.settings_service.get_value().await;
            let (mixed, _, _, _) = state.settings_service.get_core_ports().await;
            let _ = state.sys_proxy.lock().await.apply_proxy(true, &settings, mixed).await;
            let patch = serde_json::json!({
                "sysProxy": { "enable": true },
                "kernel": { "tun": { "enable": false } }
            });
            let _ = state.settings_service.update_value(patch).await;
            if state.process_mgr.get_state().await == CoreState::Running {
                let _ = stop_core_internal(state).await;
                let _ = start_core_internal(app, state).await;
            }
            let _ = app.emit("settings:changed", ());
            let _ = app.emit("event:settings-changed", ());
        }
        "routing_type:tun" => {
            let settings = state.settings_service.get_value().await;
            let _ = state.sys_proxy.lock().await.apply_proxy(false, &settings, 0).await;
            let patch = serde_json::json!({
                "sysProxy": { "enable": false },
                "kernel": { "tun": { "enable": true } }
            });
            let _ = state.settings_service.update_value(patch).await;
            if state.process_mgr.get_state().await == CoreState::Running {
                let _ = stop_core_internal(state).await;
                let _ = start_core_internal(app, state).await;
            }
            let _ = app.emit("settings:changed", ());
            let _ = app.emit("event:settings-changed", ());
        }
        id if id.starts_with("mode:") => {
            let mode = id.trim_start_matches("mode:");
            let patch = serde_json::json!({
                "kernel": { "mode": mode }
            });
            let _ = state.settings_service.update_value(patch).await;
            if state.process_mgr.get_state().await == CoreState::Running {
                let client = state.api_client.lock().await.clone();
                let _ = client
                    .patch_configs(serde_json::json!({ "mode": mode }))
                    .await;
            }
            let _ = app.emit("settings:changed", ());
            let _ = app.emit("event:settings-changed", ());
        }
        id if id.starts_with("profile:") => {
            let profile_id = id.trim_start_matches("profile:");
            if let Ok(()) = state.profile_repo.set_active(profile_id).await {
                if state.process_mgr.get_state().await == CoreState::Running {
                    let _ = stop_core_internal(state).await;
                    let _ = start_core_internal(app, state).await;
                }
                let _ = app.emit("settings:changed", ());
                let _ = app.emit("event:settings-changed", ());
            }
        }
        id if id.starts_with("proxy_select:") => {
            let rest = id.trim_start_matches("proxy_select:");
            if let Some((group, node)) = rest.split_once("::") {
                if state.process_mgr.get_state().await == CoreState::Running {
                    let client = state.api_client.lock().await.clone();
                    let _ = client.select_proxy(group, node).await;
                    if state.settings_service.get_value().await["general"]["autoCloseConnection"]
                        .as_bool()
                        .unwrap_or(false)
                    {
                        let _ = client.close_all_connections().await;
                    }
                }
                if let Some(tray) = app.try_state::<TrayIcon>() {
                    refresh_tray_menu(app, &tray, state).await;
                }
            }
        }
        "quit" => {
            app.exit(0);
        }
        _ => {}
    }
}

pub async fn start_core_internal(app: &AppHandle, state: &AppState) -> Result<(), String> {
    let _operation = state.core_operation.lock().await;
    state.power_mgr.set_desired_running(true);
    let result = start_core_locked(app, state).await;
    if result.is_err() { state.power_mgr.set_desired_running(false); }
    result
}

pub(crate) async fn recover_core_internal(app: &AppHandle, state: &AppState, sequence: u32, after_sleep: bool) -> Result<(), String> {
    let _operation = state.core_operation.lock().await;
    if !state.power_mgr.can_recover(sequence) || state.shutting_down.load(std::sync::atomic::Ordering::SeqCst) { return Ok(()); }
    let settings = state.settings_service.get_value().await;
    let preference = if after_sleep { "reconnectAfterSleep" } else { "autoRestartCore" };
    if settings["general"][preference] != true { return Ok(()); }
    if state.process_mgr.get_state().await == CoreState::Running {
        if !after_sleep { return Ok(()); }
        stop_core_locked(state).await?;
    }
    start_core_locked(app, state).await
}

/// Caller holds core_operation for the entire lifecycle transaction.
pub(crate) async fn start_core_locked(app: &AppHandle, state: &AppState) -> Result<(), String> {
    if state.shutting_down.load(std::sync::atomic::Ordering::SeqCst) { return Err("Application is shutting down".into()); }
    if state.process_mgr.get_state().await == CoreState::Running { return Ok(()); }
    let settings = state.settings_service.get_value().await;
    let (_, controller, secret, _) = crate::settings::SettingService::extract_ports(&settings);
    let active_profile = state.profile_repo.get_active().await;
    let _profile_operation = match &active_profile {
        Some(profile) => Some(state.profile_repo.profile_guard(&profile.id).await.map_err(|e| e.to_string())?),
        None => None,
    };

    let profile_yaml = match &active_profile {
        Some(p) => state.profile_repo.get_raw_config(&p.id).await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("Profile file is missing: {}", p.name))?,
        None => String::new(),
    };

    let config_path = state.data_dir.join("active-config.yaml");
    let proxy_enabled = settings["sysProxy"]["enable"] == true && settings["kernel"]["tun"]["enable"] != true;
    let mut builder = ActiveConfigBuilder::from_settings(settings.clone());
    let binary_path = crate::commands::resolve_mihomo_path(app, &state.data_dir);
    crate::commands::install_geo_resources(app, &state.data_dir);
    if let Some(profile) = &active_profile {
        let rules = state.profile_repo.get_custom_rules(&profile.id).await.map_err(|e| e.to_string())?;
        if !rules.is_empty() {
            let checked = crate::core::rule_validation::validate_rules(&builder, &profile_yaml, rules, &binary_path, &state.data_dir).await.map_err(|e| e.to_string())?;
            state.profile_repo.save_custom_rules(&profile.id, checked.clone()).await.map_err(|e| e.to_string())?;
            builder = builder.with_rules(checked);
        }
    }
    let effective = builder.effective_values(&profile_yaml).map_err(|e| e.to_string())?;
    let proxy_port = effective["ports"]["mixed-port"]["value"].as_u64().unwrap() as u16;
    builder.build_and_write(&profile_yaml, &config_path).map_err(|e| e.to_string())?;

    let _ = state
        .process_mgr
        .start(binary_path, config_path, state.data_dir.clone())
        .await?;

    let client = {
        let mut client = state.api_client.lock().await;
        client.update_target(controller, secret);
        client.clone()
    };
    let ready = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            if state.process_mgr.get_state().await != CoreState::Running {
                return Err("Mihomo exited before its API became ready".to_string());
            }
            if client.get_version().await.is_ok() { return Ok(()); }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    }).await.unwrap_or_else(|_| Err("Mihomo API did not become ready in 5 seconds".into()));
    if let Err(error) = ready {
        state.process_mgr.stop().await?;
        return Err(error);
    }
    let proxy = state.sys_proxy.lock().await;
    if let Err(error) = proxy.apply_proxy(proxy_enabled, &settings, proxy_port).await {
        state.process_mgr.stop().await?;
        return Err(error.to_string());
    }
    Ok(())
}

pub async fn stop_core_internal(state: &AppState) -> Result<(), String> {
    let _operation = state.core_operation.lock().await;
    state.power_mgr.set_desired_running(false);
    stop_core_locked(state).await
}

/// Caller holds core_operation for the entire lifecycle transaction.
pub(crate) async fn stop_core_locked(state: &AppState) -> Result<(), String> {
    let settings = state.settings_service.get_value().await;
    let proxy_result = state
        .sys_proxy
        .lock()
        .await
        .apply_proxy(false, &settings, 0)
        .await
        .map_err(|e| e.to_string());
    if state.process_mgr.get_state().await == CoreState::Running {
        let client = state.api_client.lock().await.clone();
        let _ = tokio::time::timeout(
            std::time::Duration::from_millis(600),
            client.patch_configs(serde_json::json!({ "tun": { "enable": false } })),
        )
        .await;
        let _ = tokio::time::timeout(
            std::time::Duration::from_millis(400),
            client.close_all_connections(),
        )
        .await;
    }
    state.process_mgr.stop().await?;
    proxy_result
}
