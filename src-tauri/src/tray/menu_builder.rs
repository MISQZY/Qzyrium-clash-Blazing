use crate::commands::AppState;
use crate::core::CoreState;
use crate::tray::localization::get_message;
use serde_json::Value;
use std::collections::HashMap;
use tauri::menu::{CheckMenuItem, IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::AppHandle;

pub async fn build_tray_context_menu(
    app: &AppHandle,
    state: &AppState,
    proxies: &HashMap<String, Value>,
    lang: &str,
) -> tauri::Result<Menu<tauri::Wry>> {
    let is_running = state.process_mgr.get_state().await == CoreState::Running;
    let active_profile_id = state.profile_repo.get_active().await.map(|p| p.id);
    let profiles = state.profile_repo.get_list().await;
    let sysproxy_enabled = state.sys_proxy.lock().await.get_status().unwrap_or(false);
    let cfg = state.settings_service.get_value().await;
    let tun_enabled = cfg["kernel"]["tun"]["enable"] == true;
    let current_mode = cfg["kernel"]["mode"].as_str().unwrap_or("rule").to_string();

    // 1. Open Window
    let open_label = get_message(lang, "open");
    let open_i = MenuItem::with_id(app, "open", &open_label, true, None::<&str>)?;

    // 2. Toggle Core
    let toggle_label = if is_running {
        get_message(lang, "disconnect")
    } else {
        get_message(lang, "connect")
    };
    let toggle_core_i = MenuItem::with_id(app, "toggle_core", &toggle_label, true, None::<&str>)?;

    let sep1 = PredefinedMenuItem::separator(app)?;

    // 3. Profiles submenu
    let mut profile_items = Vec::new();
    for p in &profiles {
        let is_selected = Some(&p.id) == active_profile_id.as_ref();
        let display_name = if p.name.chars().count() > 35 {
            format!("{}...", p.name.chars().take(32).collect::<String>())
        } else {
            p.name.clone()
        };
        let item = CheckMenuItem::with_id(
            app,
            format!("profile:{}", p.id),
            &display_name,
            true,
            is_selected,
            None::<&str>,
        )?;
        profile_items.push(item);
    }
    let profile_items_refs: Vec<&dyn IsMenuItem<tauri::Wry>> = profile_items
        .iter()
        .map(|i| i as &dyn IsMenuItem<tauri::Wry>)
        .collect();
    let active_name = profiles
        .iter()
        .find(|p| Some(&p.id) == active_profile_id.as_ref())
        .map(|p| p.name.as_str())
        .unwrap_or("—");
    let profiles_label = format!("{} ({})", get_message(lang, "profiles"), active_name);
    let profiles_sub = Submenu::with_items(app, &profiles_label, true, &profile_items_refs)?;

    let sep2 = PredefinedMenuItem::separator(app)?;

    // 4. Routing Type submenu
    let routing_type_name = if tun_enabled {
        get_message(lang, "routingTypeTun")
    } else if sysproxy_enabled {
        get_message(lang, "routingTypeProxy")
    } else {
        get_message(lang, "routingTypeDisabled")
    };
    let rt_off = CheckMenuItem::with_id(
        app,
        "routing_type:off",
        &get_message(lang, "routingTypeDisabled"),
        true,
        !tun_enabled && !sysproxy_enabled,
        None::<&str>,
    )?;
    let rt_sysproxy = CheckMenuItem::with_id(
        app,
        "routing_type:sysproxy",
        &get_message(lang, "routingTypeProxy"),
        true,
        !tun_enabled && sysproxy_enabled,
        None::<&str>,
    )?;
    let rt_tun = CheckMenuItem::with_id(
        app,
        "routing_type:tun",
        &get_message(lang, "routingTypeTun"),
        true,
        tun_enabled,
        None::<&str>,
    )?;
    let rt_label = format!("{} ({})", get_message(lang, "routingType"), routing_type_name);
    let routing_type_sub =
        Submenu::with_items(app, &rt_label, true, &[&rt_off, &rt_sysproxy, &rt_tun])?;

    let sep3 = PredefinedMenuItem::separator(app)?;

    // 5. Routing Mode submenu
    let mode_display = match current_mode.as_str() {
        "global" => get_message(lang, "modeGlobal"),
        "direct" => get_message(lang, "modeDirect"),
        _ => get_message(lang, "modeRule"),
    };
    let mode_rule = CheckMenuItem::with_id(
        app,
        "mode:rule",
        &get_message(lang, "modeRule"),
        true,
        current_mode == "rule",
        None::<&str>,
    )?;
    let mode_global = CheckMenuItem::with_id(
        app,
        "mode:global",
        &get_message(lang, "modeGlobal"),
        true,
        current_mode == "global",
        None::<&str>,
    )?;
    let mode_direct = CheckMenuItem::with_id(
        app,
        "mode:direct",
        &get_message(lang, "modeDirect"),
        true,
        current_mode == "direct",
        None::<&str>,
    )?;
    let mode_label = format!("{} ({})", get_message(lang, "routingMode"), mode_display);
    let mode_sub = Submenu::with_items(
        app,
        &mode_label,
        true,
        &[&mode_rule, &mode_global, &mode_direct],
    )?;

    // 6. Dynamic Proxy Groups
    let mut proxy_group_submenus = Vec::new();
    let mut eligible_groups = Vec::new();
    for (name, val) in proxies {
        let g_type = val
            .get("type")
            .and_then(|t| t.as_str())
            .unwrap_or_default()
            .to_lowercase();
        if (g_type == "select" || g_type == "selector")
            && val
                .get("all")
                .and_then(|a| a.as_array())
                .map_or(false, |a| !a.is_empty())
        {
            if name == "GLOBAL" && current_mode != "global" {
                continue;
            }
            eligible_groups.push(name.clone());
        }
    }
    eligible_groups.sort();

    for g_name in &eligible_groups {
        if let Some(g_val) = proxies.get(g_name) {
            let now_node = g_val
                .get("now")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            let group_title = if !now_node.is_empty() {
                format!("{}: {}", g_name, now_node)
            } else {
                g_name.clone()
            };

            let mut node_items = Vec::new();
            if let Some(nodes) = g_val.get("all").and_then(|a| a.as_array()) {
                for n in nodes {
                    if let Some(n_str) = n.as_str() {
                        let is_active = n_str == now_node;
                        let item = CheckMenuItem::with_id(
                            app,
                            format!("proxy_select:{}::{}", g_name, n_str),
                            n_str,
                            true,
                            is_active,
                            None::<&str>,
                        )?;
                        node_items.push(item);
                    }
                }
            }
            let node_items_refs: Vec<&dyn IsMenuItem<tauri::Wry>> = node_items
                .iter()
                .map(|i| i as &dyn IsMenuItem<tauri::Wry>)
                .collect();
            let g_sub = Submenu::with_items(app, &group_title, true, &node_items_refs)?;
            proxy_group_submenus.push(g_sub);
        }
    }

    // Core-only mode
    let is_core_only = state.core_only.load(std::sync::atomic::Ordering::SeqCst);
    let core_only_label = get_message(lang, "coreOnlyMode");
    let core_only_i = CheckMenuItem::with_id(
        app,
        "toggle_core_only",
        &core_only_label,
        true,
        is_core_only,
        None::<&str>,
    )?;

    let sep4 = PredefinedMenuItem::separator(app)?;

    // 7. Restart
    let restart_label = get_message(lang, "restart");
    let restart_i = MenuItem::with_id(app, "restart", &restart_label, true, None::<&str>)?;

    let sep5 = PredefinedMenuItem::separator(app)?;

    // 8. Quit
    let quit_label = get_message(lang, "quit");
    let quit_i = MenuItem::with_id(app, "quit", &quit_label, true, None::<&str>)?;

    // Assemble root menu
    let mut menu_items: Vec<&dyn IsMenuItem<tauri::Wry>> = vec![&open_i, &toggle_core_i, &sep1];
    if !profiles.is_empty() {
        menu_items.push(&profiles_sub);
        menu_items.push(&sep2);
    }
    menu_items.push(&routing_type_sub);
    menu_items.push(&sep3);
    menu_items.push(&mode_sub);

    let proxy_sub_sep = PredefinedMenuItem::separator(app)?;
    if !proxy_group_submenus.is_empty() {
        menu_items.push(&proxy_sub_sep);
        for sub in &proxy_group_submenus {
            menu_items.push(sub);
        }
    }

    menu_items.push(&sep4);
    menu_items.push(&core_only_i);
    menu_items.push(&restart_i);
    menu_items.push(&sep5);
    menu_items.push(&quit_i);

    Menu::with_items(app, &menu_items)
}
