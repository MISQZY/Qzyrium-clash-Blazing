use crate::commands::AppState;
use serde_json::Value;
use tauri::{AppHandle, Manager};

pub async fn handle(
    channel: &str,
    payload: &[Value],
    state: &AppState,
    app: &AppHandle,
) -> Result<Option<Value>, String> {
    match channel {
        "sysproxy:get-status" => {
            let sp = state.sys_proxy.lock().await;
            let enabled = sp.get_status().unwrap_or(false);
            let (mixed, _, _, _) = state.settings_service.get_core_ports().await;
            Ok(Some(serde_json::json!({
                "enabled": enabled,
                "mode": "manual",
                "port": mixed,
                "host": "127.0.0.1"
            })))
        }
        "sysproxy:set" => {
            let enable = payload.first().and_then(|v| v.as_bool()).unwrap_or(false);
            let sp = state.sys_proxy.lock().await;
            sp.set_proxy(enable).map_err(|e| e.to_string())?;
            drop(sp);
            if let Some(tray) = app.try_state::<tauri::tray::TrayIcon>() {
                crate::tray::refresh_tray_menu(app, &tray, state).await;
            }
            Ok(Some(Value::Null))
        }
        _ => Ok(None),
    }
}
