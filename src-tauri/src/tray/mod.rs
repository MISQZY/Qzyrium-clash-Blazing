use crate::core::lifecycle::{start_core_internal, stop_core_internal};
pub mod localization;
pub mod menu_builder;

use crate::runtime::AppState;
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
        "routing_type:off" | "routing_type:sysproxy" | "routing_type:tun" => {
            let patch = serde_json::json!({
                "sysProxy": { "enable": id == "routing_type:sysproxy" },
                "kernel": { "tun": { "enable": id == "routing_type:tun" } }
            });
            if let Err(error) = crate::core::runtime_settings::update(app, state, patch).await {
                let _ = app.emit("event:warning", error);
            }
        }
        id if id.starts_with("mode:") => {
            let mode = id.trim_start_matches("mode:");
            if let Err(error) = crate::core::runtime_settings::update(app, state,
                serde_json::json!({"kernel": {"mode": mode}})).await {
                let _ = app.emit("event:warning", error);
            }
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

