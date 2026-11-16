use crate::commands::{resolve_mihomo_path, AppState};
use crate::core::service::CoreService;
use serde_json::Value;
use tauri::{AppHandle, Manager};

pub async fn handle(
    channel: &str,
    payload: &[Value],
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
            crate::core::lifecycle::start_core_internal(app, state).await?;
            if let Some(tray) = app.try_state::<tauri::tray::TrayIcon>() {
                crate::tray::refresh_tray_menu(app, &tray, state).await;
            }
            Ok(Some(Value::Null))
        }
        "kernel:stop" => {
            crate::core::lifecycle::stop_core_internal(state).await?;
            if let Some(tray) = app.try_state::<tauri::tray::TrayIcon>() {
                crate::tray::refresh_tray_menu(app, &tray, state).await;
            }
            Ok(Some(Value::Null))
        }
        "kernel:restart" => {
            let _ = crate::core::lifecycle::stop_core_internal(state).await;
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            crate::core::lifecycle::start_core_internal(app, state).await?;
            if let Some(tray) = app.try_state::<tauri::tray::TrayIcon>() {
                crate::tray::refresh_tray_menu(app, &tray, state).await;
            }
            Ok(Some(Value::Null))
        }
        "kernel:get-version" => {
            let is_running = state.process_mgr.get_state().await == crate::core::CoreState::Running;
            let binary_path = resolve_mihomo_path(app, &state.data_dir);
            let client = state.api_client.lock().await.clone();
            let ver = CoreService::get_version(&client, is_running, &binary_path).await;
            Ok(Some(ver))
        }
        "kernel:get-core-info" => {
            let settings = state.settings_service.get_value().await;
            let current_channel = settings["kernel"]["channel"].as_str().unwrap_or("stable");
            let info = crate::core::updater::get_core_info(app, &state.data_dir, current_channel).await;
            Ok(Some(serde_json::to_value(info).unwrap_or(Value::Null)))
        }
        "kernel:check-core-update" => {
            let settings = state.settings_service.get_value().await;
            let current_channel = settings["kernel"]["channel"].as_str().unwrap_or("stable");
            let target_channel = payload.first().and_then(|v| v.as_str()).unwrap_or(current_channel);
            let status = crate::core::updater::check_core_update(app, &state.data_dir, target_channel)
                .await
                .map_err(|e| e.to_string())?;
            Ok(Some(serde_json::to_value(status).unwrap_or(Value::Null)))
        }
        "kernel:install-core-update" => {
            let settings = state.settings_service.get_value().await;
            let current_channel = settings["kernel"]["channel"].as_str().unwrap_or("stable");
            let target_channel = payload.first().and_then(|v| v.as_str()).unwrap_or(current_channel);
            let info = crate::core::updater::switch_or_install_core(app, state, target_channel, true).await?;
            Ok(Some(serde_json::to_value(info).unwrap_or(Value::Null)))
        }
        "kernel:switch-channel" => {
            let settings = state.settings_service.get_value().await;
            let current_channel = settings["kernel"]["channel"].as_str().unwrap_or("stable");
            let target_channel = payload.first().and_then(|v| v.as_str()).unwrap_or(current_channel);
            let info = crate::core::updater::switch_or_install_core(app, state, target_channel, false).await?;
            Ok(Some(serde_json::to_value(info).unwrap_or(Value::Null)))
        }
        _ => Ok(None),
    }
}
