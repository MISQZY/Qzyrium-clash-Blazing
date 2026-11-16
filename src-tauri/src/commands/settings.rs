use crate::commands::AppState;
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager};

pub async fn handle(
    channel: &str,
    payload: &[Value],
    state: &AppState,
    app: &AppHandle,
) -> Result<Option<Value>, String> {
    match channel {
        "app:get-settings" => {
            let cfg = state.settings_service.get_value().await;
            Ok(Some(cfg))
        }
        "app:update-settings" => {
            let patch = payload.first().cloned().unwrap_or(Value::Null);
            let updated = state
                .settings_service
                .update_value(patch)
                .await
                .map_err(|e| e.to_string())?;
            let (mixed, controller, secret, _) = state.settings_service.get_core_ports().await;
            state.sys_proxy.lock().await.set_port(mixed);
            state.api_client.lock().await.update_target(controller, secret);

            let _ = app.emit("settings:changed", ());
            let _ = app.emit("event:settings-changed", ());

            if let Some(tray) = app.try_state::<tauri::tray::TrayIcon>() {
                crate::tray::refresh_tray_menu(app, &tray, state).await;
            }
            Ok(Some(updated))
        }
        _ => Ok(None),
    }
}
