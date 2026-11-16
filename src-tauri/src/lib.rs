#![recursion_limit = "256"]

pub mod runtime;
pub mod commands;
pub mod core;
pub mod profile;
pub mod settings;
pub mod sys;
pub mod theme;
pub mod tray;
pub mod maintenance;

use commands::{ipc_invoke, AppState};
use core::{MihomoApiClient, MihomoProcessManager};
use profile::ProfileRepository;
use settings::SettingService;
use std::sync::{Arc, atomic::{AtomicU8, Ordering}};
use sys::SysProxyService;
use theme::ThemeStore;
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, Manager};
use tokio::sync::Mutex;
use tracing::info;

pub fn run() {
    use tracing_subscriber::prelude::*;
    let _ = tracing_subscriber::registry()
        .with(tracing_subscriber::fmt::layer().with_ansi(false))
        .with(crate::maintenance::logging::TracingFileLayer)
        .try_init();
    info!("Starting Qzyrium-clash Tauri 2 application runtime");

    #[cfg(windows)]
    {
        crate::sys::elevation::wait_for_restart_parent().expect("Cannot complete application handover");
        crate::sys::process_job::ensure_child_job().expect("Cannot protect application child processes");
    }

    let shutdown = Arc::new(AtomicU8::new(0));
    #[allow(unused_mut)]
    let mut context = tauri::generate_context!();
    #[cfg(debug_assertions)]
    if std::env::var_os("QZYRIUM_TEST_DATA_DIR").is_some() {
        if let Ok(instance) = std::env::var("QZYRIUM_TEST_INSTANCE_ID") {
            assert!(!instance.is_empty() && instance.len() <= 64
                && instance.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-'),
                "Invalid native test instance ID");
            context.config_mut().identifier.push_str(&format!(".test-{instance}"));
        }
    }
    for window in &mut context.config_mut().app.windows {
        if window.label == "main" { window.create = false; }
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            let handle = app.clone();
            tauri::async_runtime::spawn(async move {
                for arg in &args {
                    if let Some(request) = crate::sys::deeplink::parse_subscription_import_url(arg) {
                        crate::runtime::imports::enqueue(&handle, request).await;
                    }
                }
                let _ = crate::runtime::windows::show(&handle).await;
            });
        }))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--silent"]),
        ))
        .setup(|app| {
            let app_handle = app.handle().clone();
            let data_dir = app.path().app_data_dir()?;
            #[cfg(debug_assertions)]
            let data_dir = std::env::var_os("QZYRIUM_TEST_DATA_DIR").map(std::path::PathBuf::from).unwrap_or(data_dir);
            std::fs::create_dir_all(&data_dir)?;
            if let Err(e) = crate::maintenance::apply_pending_backup(&data_dir) {
                tracing::error!("Failed to apply pending backup restore: {}", e);
            }
            let mut recovered_channel = None;
            for channel in ["stable", "alpha"] {
                if let Some(previous) = crate::core::updater::recover_installation(&data_dir, channel, &serde_json::Value::Null)? {
                    recovered_channel = Some(previous);
                }
            }

            crate::core::resources::install_geo_resources(&app_handle, &data_dir);

            let settings_service = Arc::new(SettingService::new(&data_dir));
            settings_service.check_storage()?;
            if let Some(channel) = recovered_channel {
                tauri::async_runtime::block_on(settings_service.update_value(serde_json::json!({
                    "kernel": { "channel": channel }
                })))?;
            }
            let preferences = settings_service.get_value_sync();
            let logging = Arc::new(crate::maintenance::logging::AppLogging::new(data_dir.join("logs")));
            logging.configure(&preferences["general"]);
            logging.init();
            crate::maintenance::logging::set_global_logging(logging.clone());
            crate::runtime::rendering::configure(&preferences);
            #[cfg(windows)]
            if preferences["general"]["autoStartAsAdmin"] == true && std::env::args().any(|arg| arg == "--silent") && !crate::sys::is_elevated() {
                crate::sys::restart_as_admin()?;
                app_handle.exit(0);
                return Ok(());
            }
            let (mixed_port, controller_port, secret, _) = settings_service.get_core_ports_sync();
            let process_mgr = Arc::new(MihomoProcessManager::new());
            let proxy_service = SysProxyService::new(mixed_port, &data_dir);
            proxy_service.recover()?;
            let sys_proxy = Arc::new(Mutex::new(proxy_service));
            let api_client = Arc::new(Mutex::new(MihomoApiClient::new(controller_port, secret.clone())));
            let profile_repo = Arc::new(ProfileRepository::new(data_dir.join("profiles")).with_runtime(
                crate::profile::repository::SubscriptionRuntime {
                    settings: settings_service.clone(), process: process_mgr.clone(), api: api_client.clone(),
                    bundled_binary: crate::core::resources::resolve_bundled_core_path(&app_handle, &data_dir), data_dir: data_dir.clone(),
                }
            ));

            profile_repo.check_storage()?;

            let power_mgr = Arc::new(crate::sys::PowerManager::new());
            let shortcut_mgr = Arc::new(crate::sys::ShortcutManager::new());

            // Subscribe to process manager state changes and emit to webview
            let mut state_rx = process_mgr.subscribe_state();
            let emit_handle = app_handle.clone();
            let pm_state = power_mgr.clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    let state = match state_rx.recv().await {
                        Ok(value) => value,
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    };
                    let _ = emit_handle.emit("core:status", state);
                    let _ = emit_handle.emit("event:core-status", state);
                    if state == crate::core::CoreState::Stopped {
                        let h = emit_handle.clone();
                        let pm_clone = pm_state.clone();
                        tauri::async_runtime::spawn(async move {
                            pm_clone.on_unexpected_stop(h).await;
                        });
                    }
                    if let Some(tray) = emit_handle.try_state::<tauri::tray::TrayIcon>() {
                        if let Some(app_state) = emit_handle.try_state::<AppState>() {
                            if state == crate::core::CoreState::Stopped {
                                let _operation = app_state.core_operation.lock().await;
                                if app_state.process_mgr.get_state().await == crate::core::CoreState::Stopped {
                                    let settings = app_state.settings_service.get_value().await;
                                    if let Err(error) = app_state.sys_proxy.lock().await.apply_proxy(false, &settings, 0).await {
                                        tracing::warn!("Failed to restore proxy after core stopped: {}", error);
                                    }
                                }
                            }
                            crate::tray::refresh_tray_menu(&emit_handle, &tray, &app_state).await;
                        }
                    }
                }
            });

            // Subscribe to process manager failures and emit to webview
            let mut failure_rx = process_mgr.subscribe_failures();
            let emit_fail_handle = app_handle.clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    let fail = match failure_rx.recv().await {
                        Ok(value) => value,
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    };
                    let _ = emit_fail_handle.emit("core:failure", &fail);
                    let _ = emit_fail_handle.emit("event:core-failure", &fail);
                }
            });

            // Subscribe to process manager logs and emit to webview
            let mut log_rx = process_mgr.subscribe_logs();
            let emit_log_handle = app_handle.clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    let line = match log_rx.recv().await {
                        Ok(value) => value,
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    };
                    let log_entry = serde_json::json!({
                        "type": "info",
                        "payload": line,
                        "time": chrono::Utc::now().to_rfc3339()
                    });
                    let _ = emit_log_handle.emit("logs", &log_entry);
                    let _ = emit_log_handle.emit("event:log", &log_entry);
                }
            });

            // Start WebSocket workers for live traffic and core logs
            let (traffic_tx, mut traffic_rx) = tokio::sync::broadcast::channel(64);
            let (logs_tx, mut logs_rx) = tokio::sync::broadcast::channel(128);
            {
                let client = api_client.try_lock().expect("new API client is unlocked");
                client.start_traffic_ws(traffic_tx);
                client.start_logs_ws(logs_tx);
            }
            let emit_traffic = app_handle.clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    let val = match traffic_rx.recv().await {
                        Ok(value) => value,
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    };
                    let _ = emit_traffic.emit("traffic", &val);
                    let _ = emit_traffic.emit("event:traffic", &val);
                    if let Some(tray) = emit_traffic.try_state::<tauri::tray::TrayIcon>() {
                        if let Some(state) = emit_traffic.try_state::<AppState>() {
                            let up = val.get("up").and_then(|v| v.as_u64()).unwrap_or(0);
                            let down = val.get("down").and_then(|v| v.as_u64()).unwrap_or(0);
                            let cfg = state.settings_service.get_value_sync();
                            let lang = cfg
                                .get("general")
                                .and_then(|g| g.get("language"))
                                .and_then(|l| l.as_str())
                                .unwrap_or("en");
                            let tip = crate::tray::localization::get_tray_tooltip(lang, true, down, up);
                            let _ = tray.set_tooltip(Some(tip));
                        }
                    }
                }
            });
            let emit_ws_logs = app_handle.clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    let val = match logs_rx.recv().await {
                        Ok(value) => value,
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    };
                    let log_type = val.get("type").and_then(|v| v.as_str()).unwrap_or("info");
                    let payload = val.get("payload").and_then(|v| v.as_str()).unwrap_or_default();
                    if let Some(logging) = crate::maintenance::logging::get_global_logging() {
                        logging.log_connection(log_type, payload);
                    }
                    let log_entry = serde_json::json!({
                        "type": log_type,
                        "payload": payload,
                        "time": chrono::Utc::now().to_rfc3339(),
                        "source": "mihomo"
                    });
                    let _ = emit_ws_logs.emit("logs", &log_entry);
                    let _ = emit_ws_logs.emit("event:log", &log_entry);
                }
            });

            let theme_store = Arc::new(ThemeStore::new(&data_dir));
            let maintenance_mgr = Arc::new(crate::maintenance::MaintenanceManager::default());
            let app_updater = Arc::new(crate::maintenance::AppUpdateManager::new());
            let globe_resolver = Arc::new(crate::core::GlobeResolver::new());
            let icon_cache = Arc::new(crate::sys::ProcessIconCache::new());
            let state = AppState {
                pending_imports: Mutex::new(std::collections::VecDeque::new()),
                import_ready: std::sync::atomic::AtomicBool::new(false),
                shutting_down: std::sync::atomic::AtomicBool::new(false),
                core_operation: Mutex::new(()),
                window_mgr: crate::runtime::windows::WindowManager::new(),
                core_only: std::sync::atomic::AtomicBool::new(false),
                process_mgr: process_mgr.clone(),
                api_client,
                profile_repo,
                sys_proxy,
                settings_service,
                theme_store,
                maintenance_mgr,
                app_updater,
                power_mgr: power_mgr.clone(),
                shortcut_mgr,
                globe_resolver,
                icon_cache,
                data_dir,
            };

            #[cfg(windows)]
            if !(cfg!(debug_assertions) && std::env::var_os("QZYRIUM_TEST_DATA_DIR").is_some()) {
                let _ = crate::sys::deeplink::register_protocol_handlers();
            }

            let args: Vec<String> = std::env::args().collect();
            let is_silent = args.iter().any(|a| a == "--silent")
                || state.settings_service.get_value_sync().pointer("/general/silentStart").and_then(|v| v.as_bool()).unwrap_or(false);
            if is_silent {
                if let Some(window) = app_handle.get_webview_window("main") {
                    let _ = window.hide();
                    let _ = app_handle.emit("event:window-visibility", false);
                }
            }

            for arg in &args {
                if let Some(import_req) = crate::sys::deeplink::parse_subscription_import_url(arg) {
                    state.pending_imports.try_lock().expect("new import queue is unlocked").push_back(import_req);
                }
            }

            // Construct the full menu after setup, when the native event loop can
            // dispatch menu operations from asynchronous workers.
            let initial_settings = state.settings_service.get_value_sync();
            let lang = initial_settings["general"]["language"].as_str().unwrap_or("en");
            let initial_tooltip = crate::tray::localization::get_tray_tooltip(lang, false, 0, 0);
            let mut tray_builder = TrayIconBuilder::with_id("main")
                .tooltip(initial_tooltip)
                .show_menu_on_left_click(false);

            if let Some(icon) = app.default_window_icon() {
                tray_builder = tray_builder.icon(icon.clone());
            }

            let tray = tray_builder
                .on_menu_event(|app, event| {
                    let app_clone = app.clone();
                    let event_id = event.id.as_ref().to_string();
                    tauri::async_runtime::spawn(async move {
                        if let Some(state) = app_clone.try_state::<AppState>() {
                            crate::tray::handle_tray_action(&app_clone, &state, &event_id).await;
                        }
                    });
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let app = tray.app_handle().clone();
                        tauri::async_runtime::spawn(async move { let _ = crate::runtime::windows::toggle(&app).await; });
                    }
                })
                .build(app)?;

            app.manage(state);
            app.manage(tray);
            if !is_silent {
                let show_app = app_handle.clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(error) = crate::runtime::windows::show(&show_app).await { tracing::error!("Cannot create main window: {error}"); }
                });
            }
            tauri::async_runtime::spawn(crate::runtime::desktop::initialize(app_handle.clone()));
            tauri::async_runtime::spawn(crate::runtime::windows::run(app_handle.clone()));
            tauri::async_runtime::spawn(crate::profile::scheduler::run(app_handle.clone()));
            info!("Application services initialized");
            let menu_app = app_handle.clone();
            tauri::async_runtime::spawn(async move {
                if let (Some(state), Some(tray)) = (menu_app.try_state::<AppState>(), menu_app.try_state::<tauri::tray::TrayIcon>()) {
                    crate::tray::refresh_tray_menu(&menu_app, &tray, &state).await;
                }
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![ipc_invoke])
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let app = window.app_handle();
                let quit = app.state::<AppState>().settings_service.get_value_sync()["general"]["closeAction"] == "quit";
                if quit {
                    let _ = window.destroy();
                    app.exit(0);
                } else {
                    let _ = window.hide();
                    let _ = app.emit("event:window-visibility", false);
                }
            }
        })
        .build(context)
        .expect("error while building tauri application")
        .run(move |app, event| {
            if let tauri::RunEvent::ExitRequested { api, code, .. } = event {
                if code.is_none() && app.try_state::<AppState>().is_some_and(|state|
                    state.core_only.load(Ordering::SeqCst) || state.window_mgr.releasing.load(Ordering::SeqCst)) {
                    api.prevent_exit();
                    return;
                }

                if shutdown.load(Ordering::SeqCst) == 2 { return; }
                api.prevent_exit();
                if shutdown.compare_exchange(0, 1, Ordering::SeqCst, Ordering::SeqCst).is_ok() {
                    if let Some(state) = app.try_state::<AppState>() {
                        state.shutting_down.store(true, Ordering::SeqCst);
                    }
                    let app = app.clone();
                    let shutdown = shutdown.clone();
                    tauri::async_runtime::spawn(async move {
                        if let Some(state) = app.try_state::<AppState>() {
                            if let Err(error) = crate::core::lifecycle::stop_core_internal(&state).await {
                                tracing::error!("Failed to stop core during shutdown: {}", error);
                            }
                        }
                        shutdown.store(2, Ordering::SeqCst);
                        app.exit(code.unwrap_or(0));
                    });
                }
            }
        });
}
