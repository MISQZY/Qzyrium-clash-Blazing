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
            let enable = payload.first().and_then(|v| v.as_bool()).ok_or("Proxy enable must be a boolean")?;
            let previous = state.settings_service.get_value().await["sysProxy"]["enable"] == true;
            state.settings_service.update_value(serde_json::json!({"sysProxy": {"enable": enable}})).await.map_err(|e| e.to_string())?;
            let sp = state.sys_proxy.lock().await;
            let running = state.process_mgr.get_state().await == crate::core::CoreState::Running;
            if let Err(error) = sp.set_proxy(enable && running) {
                let _ = state.settings_service.update_value(serde_json::json!({"sysProxy": {"enable": previous}})).await;
                return Err(error.to_string());
            }
            drop(sp);
            let _ = app.emit("event:settings-changed", ());
            if let Some(tray) = app.try_state::<tauri::tray::TrayIcon>() {
                crate::tray::refresh_tray_menu(app, &tray, state).await;
            }
            Ok(Some(Value::Null))
        }
        _ => Ok(None),
    }
}
