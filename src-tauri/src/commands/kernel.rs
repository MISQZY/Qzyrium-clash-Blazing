use crate::commands::{resolve_mihomo_path, AppState};
use crate::core::service::CoreService;
use serde_json::Value;
use tauri::{AppHandle, Manager};

pub async fn handle(
    channel: &str,
    _payload: &[Value],
    state: &AppState,
    app: &AppHandle,
) -> Result<Option<Value>, String> {
    match channel {
        "kernel:get-status" => {
            let status = state.process_mgr.get_state().await;
            Ok(Some(serde_json::to_value(status).unwrap_or(Value::Null)))
        }
        "kernel:get-failure" => {
            let failure = state.process_mgr.get_failure().await;
            Ok(Some(serde_json::to_value(failure).unwrap_or(Value::Null)))
        }
        "kernel:get-session-started-at" => {
            let started = state.process_mgr.get_session_started_at().await;
            Ok(Some(serde_json::to_value(started).unwrap_or(Value::Null)))
        }
        "kernel:get-rule-warning" => Ok(Some(Value::Null)),
        "kernel:start" => {
            crate::tray::start_core_internal(app, state).await?;
            if let Some(tray) = app.try_state::<tauri::tray::TrayIcon>() {
                crate::tray::refresh_tray_menu(app, &tray, state).await;
            }
            Ok(Some(Value::Null))
        }
        "kernel:stop" => {
            crate::tray::stop_core_internal(state).await?;
            if let Some(tray) = app.try_state::<tauri::tray::TrayIcon>() {
                crate::tray::refresh_tray_menu(app, &tray, state).await;
            }
            Ok(Some(Value::Null))
        }
        "kernel:restart" => {
            let _ = crate::tray::stop_core_internal(state).await;
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            crate::tray::start_core_internal(app, state).await?;
            if let Some(tray) = app.try_state::<tauri::tray::TrayIcon>() {
                crate::tray::refresh_tray_menu(app, &tray, state).await;
            }
            Ok(Some(Value::Null))
        }
        "kernel:get-version" => {
            let is_running = state.process_mgr.get_state().await == crate::core::CoreState::Running;
            let binary_path = resolve_mihomo_path(app, &state.data_dir);
            let client = state.api_client.lock().await;
            let ver = CoreService::get_version(&client, is_running, &binary_path).await;
            Ok(Some(ver))
        }
        "kernel:get-core-info" => {
            let binary_path = resolve_mihomo_path(app, &state.data_dir);
            let info = CoreService::get_core_info(&binary_path);
            Ok(Some(info))
        }
        "kernel:check-core-update" => {
            let status = CoreService::check_core_update().await;
            Ok(Some(status))
        }
        "kernel:install-core-update" | "kernel:switch-channel" => {
            let binary_path = resolve_mihomo_path(app, &state.data_dir);
            let info = CoreService::get_core_info(&binary_path);
            Ok(Some(info))
        }
        _ => Ok(None),
    }
}
