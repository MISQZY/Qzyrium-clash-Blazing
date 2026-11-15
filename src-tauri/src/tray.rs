use crate::commands::{resolve_mihomo_path, AppState};
use crate::core::{ActiveConfigBuilder, CoreState};
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::TrayIcon;
use tauri::{AppHandle, Emitter, Manager};
use tracing::info;

pub async fn build_tray_menu(
    app: &AppHandle,
    state: &AppState,
) -> tauri::Result<(Menu<tauri::Wry>, String)> {
    let core_state = state.process_mgr.get_state().await;
    let is_running = core_state == CoreState::Running;
    let cfg = state.settings_service.get_value().await;

    let sp = state.sys_proxy.lock().await;
    let sys_proxy_enabled = sp.get_status().unwrap_or(false);
    drop(sp);

    let tun_enabled = cfg
        .get("kernel")
        .and_then(|k| k.get("tun"))
        .and_then(|t| t.get("enable"))
        .and_then(|e| e.as_bool())
        .unwrap_or(false);

    let mode = cfg
        .get("kernel")
        .and_then(|k| k.get("mode"))
        .and_then(|m| m.as_str())
        .unwrap_or("rule");

    let profiles = state.profile_repo.get_list().await;
    let active_profile = state.profile_repo.get_active().await;
    let active_id = active_profile.as_ref().map(|p| p.id.as_str()).unwrap_or("");
    let active_name = active_profile
        .as_ref()
        .map(|p| p.name.as_str())
        .unwrap_or("—");

    // 1. Open Window
    let open_i = MenuItem::with_id(app, "open", "Показать окно", true, None::<&str>)?;

    // 2. Toggle Core
    let toggle_label = if is_running {
        "Отключить"
    } else {
        "Подключить"
    };
    let toggle_core_i = MenuItem::with_id(app, "toggle_core", toggle_label, true, None::<&str>)?;

    let sep1 = PredefinedMenuItem::separator(app)?;

    // 3. Profiles submenu
    let mut profile_items = Vec::new();
    for p in &profiles {
        let is_selected = p.id == active_id;
        let item = CheckMenuItem::with_id(
            app,
            format!("profile:{}", p.id),
            &p.name,
            true,
            is_selected,
            None::<&str>,
        )?;
        profile_items.push(item);
    }
    let profile_items_refs: Vec<&dyn tauri::menu::IsMenuItem<tauri::Wry>> = profile_items
        .iter()
        .map(|i| i as &dyn tauri::menu::IsMenuItem<tauri::Wry>)
        .collect();
    let profiles_label = format!("Профили ({})", active_name);
    let profiles_sub = Submenu::with_items(app, &profiles_label, true, &profile_items_refs)?;

    let sep2 = PredefinedMenuItem::separator(app)?;

    // 4. Routing Type submenu
    let routing_type_current = if tun_enabled {
        "TUN"
    } else if sys_proxy_enabled {
        "Системный прокси"
    } else {
        "Выключено"
    };
    let rt_off = CheckMenuItem::with_id(
        app,
        "routing_type:off",
        "Выключено",
        true,
        !tun_enabled && !sys_proxy_enabled,
        None::<&str>,
    )?;
    let rt_sysproxy = CheckMenuItem::with_id(
        app,
        "routing_type:sysproxy",
        "Системный прокси",
        true,
        sys_proxy_enabled,
        None::<&str>,
    )?;
    let rt_tun = CheckMenuItem::with_id(
        app,
        "routing_type:tun",
        "TUN",
        true,
        tun_enabled,
        None::<&str>,
    )?;
    let rt_label = format!("Тип маршрутизации ({})", routing_type_current);
    let routing_type_sub =
        Submenu::with_items(app, &rt_label, true, &[&rt_off, &rt_sysproxy, &rt_tun])?;

    let sep3 = PredefinedMenuItem::separator(app)?;

    // 5. Routing Mode submenu
    let mode_current_name = match mode {
        "global" => "Глобальный",
        "direct" => "Прямой",
        _ => "Правило",
    };
    let mode_rule = CheckMenuItem::with_id(
        app,
        "mode:rule",
        "Правило (Rule)",
        true,
        mode == "rule",
        None::<&str>,
    )?;
    let mode_global = CheckMenuItem::with_id(
        app,
        "mode:global",
        "Глобальный (Global)",
        true,
        mode == "global",
        None::<&str>,
    )?;
    let mode_direct = CheckMenuItem::with_id(
        app,
        "mode:direct",
        "Прямой (Direct)",
        true,
        mode == "direct",
        None::<&str>,
    )?;
    let mode_label = format!("Режим ({})", mode_current_name);
    let mode_sub = Submenu::with_items(
        app,
        &mode_label,
        true,
        &[&mode_rule, &mode_global, &mode_direct],
    )?;

    let sep4 = PredefinedMenuItem::separator(app)?;

    // 6. Restart
    let restart_i =
        MenuItem::with_id(app, "restart", "Перезапустить ядро", true, None::<&str>)?;

    let sep5 = PredefinedMenuItem::separator(app)?;

    // 7. Quit
    let quit_i = MenuItem::with_id(app, "quit", "Выход", true, None::<&str>)?;

    let menu = Menu::with_items(
        app,
        &[
            &open_i,
            &toggle_core_i,
            &sep1,
            &profiles_sub,
            &sep2,
            &routing_type_sub,
            &sep3,
            &mode_sub,
            &sep4,
            &restart_i,
            &sep5,
            &quit_i,
        ],
    )?;

    let tooltip = if is_running {
        "Qzyrium-clash: Включено (running)".to_string()
    } else {
        "Qzyrium-clash: Отключено (stopped)".to_string()
    };

    Ok((menu, tooltip))
}

pub async fn refresh_tray_menu(app: &AppHandle, tray: &TrayIcon, state: &AppState) {
    if let Ok((menu, tooltip)) = build_tray_menu(app, state).await {
        let _ = tray.set_menu(Some(menu));
        let _ = tray.set_tooltip(Some(tooltip));
    }
}

pub async fn handle_tray_action(app: &AppHandle, event_id: &str, state: &AppState) {
    info!("Tray menu action triggered: {}", event_id);

    match event_id {
        "open" => {
            if let Some(win) = app.get_webview_window("main") {
                let is_visible = win.is_visible().unwrap_or(false);
                let is_focused = win.is_focused().unwrap_or(false);
                if is_visible && is_focused {
                    let _ = win.hide();
                } else {
                    let _ = win.show();
                    let _ = win.set_focus();
                }
            }
        }
        "toggle_core" => {
            if state.process_mgr.get_state().await == CoreState::Running {
                let _ = stop_core_internal(state).await;
            } else {
                let _ = start_core_internal(app, state).await;
            }
        }
        "restart" => {
            let _ = stop_core_internal(state).await;
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            let _ = start_core_internal(app, state).await;
        }
        "routing_type:off" => {
            let _ = state.sys_proxy.lock().await.set_proxy(false);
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
            let _ = state.sys_proxy.lock().await.set_proxy(true);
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
            let _ = state.sys_proxy.lock().await.set_proxy(false);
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
                let client = state.api_client.lock().await;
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
        "quit" => {
            let _ = state.sys_proxy.lock().await.set_proxy(false);
            let _ = stop_core_internal(state).await;
            app.exit(0);
        }
        _ => {}
    }

    if let Some(tray) = app.try_state::<TrayIcon>() {
        refresh_tray_menu(app, &tray, state).await;
    }
}

pub async fn start_core_internal(app: &AppHandle, state: &AppState) -> Result<(), String> {
    let (mixed, controller, secret, tun) = state.settings_service.get_core_ports().await;
    let active_profile = state.profile_repo.get_active().await;

    let profile_yaml = match active_profile {
        Some(p) => state
            .profile_repo
            .get_raw_config(&p.id)
            .await
            .ok()
            .flatten()
            .unwrap_or_default(),
        None => "".to_string(),
    };

    let config_path = state.data_dir.join("active-config.yaml");
    let builder = ActiveConfigBuilder::new(mixed, controller, secret.clone(), tun);
    builder
        .build_and_write(&profile_yaml, &config_path)
        .map_err(|e| e.to_string())?;

    crate::commands::install_geo_resources(app, &state.data_dir);
    let binary_path = resolve_mihomo_path(app, &state.data_dir);
    let _ = state
        .process_mgr
        .start(binary_path, config_path, state.data_dir.clone())
        .await?;

    let mut client = state.api_client.lock().await;
    client.update_target(controller, secret);

    Ok(())
}

pub async fn stop_core_internal(state: &AppState) -> Result<(), String> {
    if state.process_mgr.get_state().await == CoreState::Running {
        let client = state.api_client.lock().await;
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
    Ok(())
}
