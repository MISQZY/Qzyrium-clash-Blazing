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
            let _operation = state.core_operation.lock().await;
            let previous = state.settings_service.get_value().await;
            let patch = payload.first().cloned().unwrap_or(Value::Null);
            let updated = state
                .settings_service
                .update_value(patch)
                .await
                .map_err(|e| e.to_string())?;
            let _ = app.emit("settings:changed", ());
            let _ = app.emit("event:settings-changed", ());

            let core_changed = previous["kernel"] != updated["kernel"];
            let running = state.process_mgr.get_state().await == crate::core::CoreState::Running;
            if running && core_changed {
                // Stop through the old controller before switching ports or credentials.
                crate::tray::stop_core_locked(state).await?;
            }
            if !running || core_changed {
                let (mixed, controller, secret, _) = state.settings_service.get_core_ports().await;
                state.sys_proxy.lock().await.set_port(mixed);
                state.api_client.lock().await.update_target(controller, secret);
            }
            if running && core_changed {
                crate::tray::start_core_locked(app, state).await?;
            }

            if !core_changed && previous["sysProxy"] != updated["sysProxy"] {
                if let Err(error) = crate::commands::sysproxy::apply_current_proxy(state).await {
                    state.settings_service.update_value(serde_json::json!({"sysProxy": previous["sysProxy"]}))
                        .await.map_err(|e| e.to_string())?;
                    let _ = app.emit("event:settings-changed", ());
                    return Err(error);
                }
            }

            drop(_operation);
            if let Some(tray) = app.try_state::<tauri::tray::TrayIcon>() {
                crate::tray::refresh_tray_menu(app, &tray, state).await;
            }
            Ok(Some(updated))
        }
        _ => Ok(None),
    }
}
