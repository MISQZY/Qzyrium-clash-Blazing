use crate::runtime::AppState;
use serde_json::Value;
use tauri::{AppHandle, Emitter};

pub async fn update(app: &AppHandle, state: &AppState, patch: Value) -> Result<Value, String> {
    let _operation = state.core_operation.lock().await;
    let previous = state.settings_service.get_value().await;
    let updated = state
        .settings_service
        .update_value(patch)
        .await
        .map_err(|e| e.to_string())?;
    let core_changed = previous["kernel"] != updated["kernel"];
    let mut comparable_kernel = previous["kernel"].clone();
    comparable_kernel["mode"] = updated["kernel"]["mode"].clone();
    let mode_only = core_changed && comparable_kernel == updated["kernel"];
    let restart_required = core_changed && !mode_only;
    let desktop_changed = previous["general"]["shortcuts"] != updated["general"]["shortcuts"]
        || previous["general"]["autoStart"] != updated["general"]["autoStart"];
    let running = state.process_mgr.get_state().await == crate::core::CoreState::Running;
    let result = async {
        if running && mode_only {
            let client = state.api_client.lock().await.clone();
            client.patch_configs(serde_json::json!({"mode": updated["kernel"]["mode"]})).await.map_err(|e| e.to_string())?;
        }
        if desktop_changed {
            crate::runtime::desktop::apply_preferences(app, state, &updated).await?;
        }
        if let Some(logging) = crate::maintenance::logging::get_global_logging() {
            logging.configure(&updated["general"]);
        }
        if running && restart_required {
            crate::core::lifecycle::stop_core_locked(state).await?;
        }
        if !running || restart_required {
            let (mixed, controller, secret, _) = state.settings_service.get_core_ports().await;
            state.sys_proxy.lock().await.set_port(mixed);
            state
                .api_client
                .lock()
                .await
                .update_target(controller, secret);
        }
        if running && restart_required {
            crate::core::lifecycle::start_core_locked(app, state).await?;
        }
        if !restart_required && previous["sysProxy"] != updated["sysProxy"] {
            crate::core::system_proxy::apply_current_proxy(state).await?;
        }
        Ok::<(), String>(())
    }
    .await;
    if let Err(error) = result {
        let restore = async {
            if running && mode_only {
                let client = state.api_client.lock().await.clone();
                client.patch_configs(serde_json::json!({"mode": previous["kernel"]["mode"]})).await.map_err(|e| e.to_string())?;
            }
            state
                .settings_service
                .replace_value(previous.clone())
                .await
                .map_err(|e| e.to_string())?;
            if desktop_changed {
                crate::runtime::desktop::apply_preferences(app, state, &previous).await?;
            }
            if running && restart_required {
                crate::core::lifecycle::stop_core_locked(state).await?;
                crate::core::lifecycle::start_core_locked(app, state).await?;
            } else {
                crate::core::system_proxy::apply_current_proxy(state).await?;
            }
            Ok::<(), String>(())
        }
        .await;
        let _ = app.emit("event:settings-changed", ());
        return Err(match restore {
            Ok(()) => error,
            Err(restore) => format!("{error}; restoring settings failed: {restore}"),
        });
    }
    let _ = app.emit("settings:changed", ());
    let _ = app.emit("event:settings-changed", ());
    Ok(updated)
}
