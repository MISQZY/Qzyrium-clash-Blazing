use crate::runtime::AppState;
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager};

pub async fn handle(
    channel: &str,
    payload: &[Value],
    state: &AppState,
    app: &AppHandle,
) -> Result<Option<Value>, String> {
    match channel {
        "sysproxy:get-status" => {
            Ok(Some(crate::core::system_proxy::status(state).await?))
        }
        "sysproxy:set" => {
            let _operation = state.core_operation.lock().await;
            let enable = payload
                .first()
                .and_then(|v| v.as_bool())
                .ok_or("Proxy enable must be a boolean")?;
            let settings = state.settings_service.get_value().await;
            let previous = settings
                .pointer("/sysProxy/enable")
                .and_then(|e| e.as_bool())
                .unwrap_or(false);

            state
                .settings_service
                .update_value(serde_json::json!({"sysProxy": {"enable": enable}}))
                .await
                .map_err(|e| e.to_string())?;

            if let Err(error) = crate::core::system_proxy::apply_current_proxy(state).await {
                let _ = state
                    .settings_service
                    .update_value(serde_json::json!({"sysProxy": {"enable": previous}}))
                    .await;
                return Err(error.to_string());
            }
            drop(_operation);
            let _ = app.emit("event:settings-changed", ());
            if let Some(tray) = app.try_state::<tauri::tray::TrayIcon>() {
                crate::tray::refresh_tray_menu(app, &tray, state).await;
            }
            Ok(Some(Value::Null))
        }
        "sysproxy:grant-linux-caps" => {
            let mihomo_path = crate::core::resources::resolve_mihomo_path(app, &state.data_dir);
            crate::sys::linux_proxy::grant_linux_core_capabilities(&mihomo_path)
                .map_err(|e| e.to_string())?;
            Ok(Some(Value::Bool(true)))
        }
        _ => Ok(None),
    }
}
