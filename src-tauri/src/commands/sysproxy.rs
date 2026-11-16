use crate::commands::AppState;
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager};

pub(crate) async fn effective_proxy_port(state: &AppState) -> Result<u16, String> {
    if state.process_mgr.get_state().await == crate::core::CoreState::Running {
        let client = state.api_client.lock().await.clone();
        return client.get_mixed_port().await.map_err(|e| e.to_string());
    }
    let settings = state.settings_service.get_value().await;
    let profile = match state.profile_repo.get_active().await {
        Some(profile) => state.profile_repo.get_raw_config(&profile.id).await
            .map_err(|e| e.to_string())?.ok_or("Profile file is missing")?,
        None => String::new(),
    };
    let effective = crate::core::ActiveConfigBuilder::from_settings(settings)
        .effective_values(&profile).map_err(|e| e.to_string())?;
    Ok(effective["ports"]["mixed-port"]["value"].as_u64().ok_or("Invalid proxy port")? as u16)
}

/// Caller serializes this operation with core starts and stops.
pub(crate) async fn apply_current_proxy(state: &AppState) -> Result<(), String> {
    let settings = state.settings_service.get_value().await;
    let enabled = settings["sysProxy"]["enable"] == true
        && settings["kernel"]["tun"]["enable"] != true
        && state.process_mgr.get_state().await == crate::core::CoreState::Running;
    let port = if enabled { effective_proxy_port(state).await? } else { 0 };
    state.sys_proxy.lock().await.apply_proxy(enabled, &settings, port)
        .await.map_err(|e| e.to_string())
}

pub async fn handle(
    channel: &str,
    payload: &[Value],
    state: &AppState,
    app: &AppHandle,
) -> Result<Option<Value>, String> {
    match channel {
        "sysproxy:get-status" => {
            let enabled = state.sys_proxy.lock().await.get_status().map_err(|e| e.to_string())?;
            let settings = state.settings_service.get_value().await;
            let mixed = effective_proxy_port(state).await?;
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

            if let Err(error) = apply_current_proxy(state).await {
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
            let mihomo_path = crate::commands::resolve_mihomo_path(app, &state.data_dir);
            crate::sys::linux_proxy::grant_linux_core_capabilities(&mihomo_path)
                .map_err(|e| e.to_string())?;
            Ok(Some(Value::Bool(true)))
        }
        _ => Ok(None),
    }
}
