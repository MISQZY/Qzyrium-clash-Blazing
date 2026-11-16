use crate::runtime::AppState;
use serde_json::Value;
use tauri::{AppHandle, Manager};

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
            let updated = crate::core::runtime_settings::update(app, state, patch).await?;
            if let Some(tray) = app.try_state::<tauri::tray::TrayIcon>() {
                crate::tray::refresh_tray_menu(app, &tray, state).await;
            }
            Ok(Some(updated))
        }
        _ => Ok(None),
    }
}
