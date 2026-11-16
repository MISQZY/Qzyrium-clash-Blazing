use crate::runtime::AppState;
use crate::sys::{is_elevated, restart_as_admin};
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager};

pub async fn handle(
    channel: &str,
    payload: &[Value],
    state: &AppState,
    app: &AppHandle,
) -> Result<Option<Value>, String> {
    match channel {
        "app:minimize" => {
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.minimize();
            }
            Ok(Some(Value::Null))
        }
        "app:maximize" => {
            if let Some(win) = app.get_webview_window("main") {
                if win.is_maximized().unwrap_or(false) {
                    let _ = win.unmaximize();
                } else {
                    let _ = win.maximize();
                }
            }
            Ok(Some(Value::Null))
        }
        "app:close" => {
            if state.settings_service.get_value().await["general"]["closeAction"] == "quit" {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.destroy();
                }
                app.exit(0);
            } else if let Some(win) = app.get_webview_window("main") {
                win.hide().map_err(|e| e.to_string())?;
                let _ = app.emit("event:window-visibility", false);
            }
            Ok(Some(Value::Null))
        }
        "app:open-url" => {
            if let Some(url) = payload.first().and_then(|v| v.as_str()) {
                let _ = open::that(url);
            }
            Ok(Some(Value::Null))
        }
        "app:is-elevated" => Ok(Some(serde_json::json!(is_elevated()))),
        "app:restart-as-admin" => {
            if is_elevated() { return Ok(Some(Value::Null)); }
            restart_as_admin().map_err(|e| e.to_string())?;
            #[cfg(windows)]
            app.exit(0);
            Ok(Some(Value::Null))
        }
        "app:get-app-version" => Ok(Some(serde_json::json!(app.package_info().version.to_string()))),
        "app:check-updates" => {
            let status = state.app_updater.check_updates(app).await.map_err(|e| e.to_string())?;
            Ok(Some(serde_json::to_value(status).unwrap_or(Value::Null)))
        }
        "app:get-updater-status" => {
            let status = state.app_updater.get_status().await;
            Ok(Some(serde_json::to_value(status).unwrap_or(Value::Null)))
        }
        "app:download-update" => {
            state.app_updater.download_update(app).await.map_err(|e| e.to_string())?;
            Ok(Some(Value::Null))
        }
        "app:get-whats-new" => {
            let ver = app.package_info().version.to_string();
            let payload = state.app_updater.get_whats_new(&state.data_dir, &ver).await;
            Ok(Some(serde_json::to_value(payload).unwrap_or(Value::Null)))
        }
        "app:get-boot-snapshot" => {
            let settings = state.settings_service.get_value().await;
            let profiles = state.profile_repo.get_list().await;
            let active_profile = state.profile_repo.get_active().await;
            let core_status = state.process_mgr.get_state().await;
            let core_failure = state.process_mgr.get_failure().await;
            let session_started = state.process_mgr.get_session_started_at().await;
            let proxy_status = crate::core::system_proxy::status(state).await?;

            Ok(Some(serde_json::json!({
                "coreFailure": core_failure,
                "settings": settings,
                "profiles": profiles,
                "activeProfile": active_profile,
                "coreStatus": core_status,
                "sessionStartedAt": session_started,
                "sysProxy": proxy_status
            })))
        }
        "app:open-folder" => {
            let target = payload.first().and_then(|v| v.as_str()).unwrap_or("data");
            let folder_path = match target {
                "profiles" => state.data_dir.join("profiles"),
                "logs" | "appLogs" | "connectionLogs" => state.data_dir.join("logs"),
                _ => state.data_dir.clone(),
            };
            let _ = std::fs::create_dir_all(&folder_path);
            let _ = open::that(&folder_path);
            Ok(Some(Value::Null))
        }
        "app:copy-to-clipboard" => {
            let ok = if let Some(text) = payload.first().and_then(|v| v.as_str()) {
                crate::sys::write_clipboard_text(text)
            } else {
                false
            };
            Ok(Some(serde_json::json!(ok)))
        }
        "app:set-shortcut-recording" => {
            let recording = payload.first().and_then(|v| v.as_bool()).unwrap_or(false);
            state.shortcut_mgr.set_recording_with_app(app, recording).await?;
            Ok(Some(Value::Null))
        }
        "app:export-backup" => {
            let override_path = payload.first().and_then(|v| v.as_str()).map(std::path::PathBuf::from);
            let saved = state.maintenance_mgr.export_backup(app, state, override_path).await.map_err(|e| e.to_string())?;
            Ok(Some(serde_json::json!(saved)))
        }
        "app:import-backup" => {
            let override_path = payload.first().and_then(|v| v.as_str()).map(std::path::PathBuf::from);
            let restored = state.maintenance_mgr.import_backup(app, state, override_path).await.map_err(|e| e.to_string())?;
            Ok(Some(serde_json::json!(restored)))
        }
        "app:export-diagnostics" => {
            let override_path = payload.first().and_then(|v| v.as_str()).map(std::path::PathBuf::from);
            let saved = state.maintenance_mgr.export_diagnostics(app, state, override_path).await.map_err(|e| e.to_string())?;
            Ok(Some(serde_json::json!(saved)))
        }
        #[cfg(all(windows, debug_assertions))]
        "app:test-power-event" if std::env::var_os("QZYRIUM_TEST_DATA_DIR").is_some() => {
            let suspend = payload.first().and_then(Value::as_bool).ok_or("Power event must be a boolean")?;
            crate::sys::power_events::inject_test_event(suspend)?;
            Ok(Some(Value::Null))
        }
        "app:set-window-release-blocked" => {
            let blocked = payload.first().and_then(Value::as_bool).ok_or("Release guard must be a boolean")?;
            state.window_mgr.release_blocked.store(blocked, std::sync::atomic::Ordering::SeqCst);
            Ok(Some(Value::Null))
        }
        "app:enter-core-only" => {
            let release_app = app.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                if let Err(error) = crate::runtime::windows::release(&release_app).await { tracing::warn!("Cannot enter core-only mode: {error}"); let _ = release_app.emit("event:warning", error); }
            });
            if let Some(tray) = app.try_state::<tauri::tray::TrayIcon>() {
                crate::tray::refresh_tray_menu(app, &tray, state).await;
            }
            Ok(Some(Value::Null))
        }
        "app:get-process-icon" => {
            if let Some(path) = payload.first().and_then(|v| v.as_str()) {
                let icon = crate::sys::get_process_icon(&state.icon_cache, path);
                Ok(Some(serde_json::to_value(icon).unwrap_or(Value::Null)))
            } else {
                Ok(Some(Value::Null))
            }
        }
        "app:import-renderer-ready" => {
            crate::runtime::imports::ready(app, state).await;
            Ok(Some(Value::Null))
        }
        "app:complete-profile-import" => {
            let id = payload.first().and_then(Value::as_str).ok_or("Import ID is required")?;
            crate::runtime::imports::complete(app, state, id).await;
            Ok(Some(Value::Null))
        }
        "app:read-clipboard" => {
            let text = crate::sys::read_clipboard_text();
            Ok(Some(serde_json::json!(text)))
        },
        "window:set-titlebar-overlay" => Ok(Some(Value::Null)),
        _ => Ok(None),
    }
}
