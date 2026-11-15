#![recursion_limit = "256"]

pub mod commands;
pub mod core;
pub mod profile;
pub mod settings;
pub mod sys;

use commands::{ipc_invoke, AppState};
use core::{MihomoApiClient, MihomoProcessManager};
use profile::ProfileRepository;
use settings::SettingService;
use std::sync::Arc;
use sys::SysProxyService;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, Manager};
use tokio::sync::Mutex;
use tracing::info;

pub fn run() {
    tracing_subscriber::fmt::init();
    info!("Starting Qzyrium-clash Tauri 2 application runtime");

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--silent"]),
        ))
        .setup(|app| {
            let app_handle = app.handle().clone();
            let data_dir = app.path().app_data_dir().unwrap_or_else(|_| std::env::current_dir().unwrap());
            std::fs::create_dir_all(&data_dir).ok();

            let settings_service = Arc::new(SettingService::new(&data_dir));
            let (mixed_port, controller_port, secret, _) = settings_service.get_core_ports_sync();
            let profile_repo = Arc::new(ProfileRepository::new(data_dir.join("profiles")));
            let process_mgr = Arc::new(MihomoProcessManager::new());
            let sys_proxy = Arc::new(Mutex::new(SysProxyService::new(mixed_port)));
            let api_client = Arc::new(Mutex::new(MihomoApiClient::new(controller_port, secret.clone())));

            // Subscribe to process manager state changes and emit to webview
            let mut state_rx = process_mgr.subscribe_state();
            let emit_handle = app_handle.clone();
            tauri::async_runtime::spawn(async move {
                while let Ok(state) = state_rx.recv().await {
                    let _ = emit_handle.emit("core:status", state);
                }
            });

            // Subscribe to process manager logs and emit to webview
            let mut log_rx = process_mgr.subscribe_logs();
            let emit_log_handle = app_handle.clone();
            tauri::async_runtime::spawn(async move {
                while let Ok(line) = log_rx.recv().await {
                    let log_entry = serde_json::json!({
                        "type": "info",
                        "payload": line,
                        "time": chrono::Utc::now().to_rfc3339()
                    });
                    let _ = emit_log_handle.emit("logs", log_entry);
                }
            });

            // Start WebSocket workers for live traffic and core logs
            let (traffic_tx, mut traffic_rx) = tokio::sync::broadcast::channel(64);
            api_client.blocking_lock().start_traffic_ws(controller_port, secret, traffic_tx);
            let emit_traffic = app_handle.clone();
            tauri::async_runtime::spawn(async move {
                while let Ok(val) = traffic_rx.recv().await {
                    let _ = emit_traffic.emit("traffic", val);
                }
            });

            let state = AppState {
                process_mgr,
                api_client,
                profile_repo,
                sys_proxy,
                settings_service,
                data_dir,
            };
            app.manage(state);

            // Tray menu setup
            let toggle_i = MenuItem::with_id(app, "toggle", "Show/Hide Window", true, None::<&str>)?;
            let quit_i = MenuItem::with_id(app, "quit", "Quit Qzyrium", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&toggle_i, &quit_i])?;

            let mut tray_builder = TrayIconBuilder::with_id("main")
                .menu(&menu)
                .tooltip("Qzyrium-clash")
                .show_menu_on_left_click(false);

            if let Some(icon) = app.default_window_icon() {
                tray_builder = tray_builder.icon(icon.clone());
            }

            let tray = tray_builder
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "toggle" => {
                        if let Some(window) = app.get_webview_window("main") {
                            let is_visible = window.is_visible().unwrap_or(false);
                            if is_visible {
                                let _ = window.hide();
                            } else {
                                let _ = window.show();
                                let _ = window.set_focus();
                            }
                        }
                    }
                    "quit" => {
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let app = tray.app_handle();
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.show();
                            let _ = window.set_focus();
                        }
                    }
                })
                .build(app)?;

            app.manage(tray);

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![ipc_invoke])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
