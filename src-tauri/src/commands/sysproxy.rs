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
            let settings = state.settings_service.get_value().await;
            let (mixed, _, _, _) = state.settings_service.get_core_ports().await;
            let mode = settings
                .pointer("/sysProxy/mode")
                .and_then(|m| m.as_str())
                .unwrap_or("manual");
            let host = settings
                .pointer("/sysProxy/host")
                .and_then(|h| h.as_str())
                .unwrap_or("127.0.0.1");

            Ok(Some(serde_json::json!({
                "enabled": enabled,
                "mode": mode,
                "port": mixed,
                "host": host
            })))
        }
        "sysproxy:set" => {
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

            let sp = state.sys_proxy.lock().await;
            let running = state.process_mgr.get_state().await == crate::core::CoreState::Running;
            let current_settings = state.settings_service.get_value().await;
            let (mixed, _, _, _) = state.settings_service.get_core_ports().await;

            if let Err(error) = sp
                .apply_proxy(enable && running, &current_settings, mixed)
                .await
            {
                let _ = state
                    .settings_service
                    .update_value(serde_json::json!({"sysProxy": {"enable": previous}}))
                    .await;
                return Err(error.to_string());
            }
            drop(sp);
            let _ = app.emit("event:settings-changed", ());
            if let Some(tray) = app.try_state::<tauri::tray::TrayIcon>() {
                crate::tray::refresh_tray_menu(app, &tray, state).await;
            }
            Ok(Some(Value::Null))
        }
        "sysproxy:grant-linux-caps" => {
            let mihomo_path = crate::commands::resolve_mihomo_path(app, &state.data_dir);
            crate::sys::linux_proxy::grant_linux_core_capabilities(&mihomo_path)
                .map_err(|e| e.to_string())?;
            Ok(Some(Value::Bool(true)))
        }
        _ => Ok(None),
    }
}
