use crate::runtime::AppState;
use serde_json::Value;

pub async fn effective_proxy_port(state: &AppState) -> Result<u16, String> {
    if state.process_mgr.get_state().await == crate::core::CoreState::Running {
        let client = state.api_client.lock().await.clone();
        return client.get_mixed_port().await.map_err(|e| e.to_string());
    }
    let settings = state.settings_service.get_value().await;
    let profile = match state.profile_repo.get_active().await {
        Some(profile) => state
            .profile_repo
            .get_raw_config(&profile.id)
            .await
            .map_err(|e| e.to_string())?
            .ok_or("Profile file is missing")?,
        None => String::new(),
    };
    let effective = crate::core::ActiveConfigBuilder::from_settings(settings)
        .effective_values(&profile)
        .map_err(|e| e.to_string())?;
    Ok(effective["ports"]["mixed-port"]["value"]
        .as_u64()
        .ok_or("Invalid proxy port")? as u16)
}

/// Caller serializes this operation with core starts and stops.
pub async fn apply_current_proxy(state: &AppState) -> Result<(), String> {
    let settings = state.settings_service.get_value().await;
    let enabled = settings["sysProxy"]["enable"] == true
        && settings["kernel"]["tun"]["enable"] != true
        && state.process_mgr.get_state().await == crate::core::CoreState::Running;
    let port = if enabled {
        effective_proxy_port(state).await?
    } else {
        0
    };
    state
        .sys_proxy
        .lock()
        .await
        .apply_proxy(enabled, &settings, port)
        .await
        .map_err(|e| e.to_string())
}

pub async fn status(state: &AppState) -> Result<Value, String> {
    let enabled = state
        .sys_proxy
        .lock()
        .await
        .get_status()
        .map_err(|e| e.to_string())?;
    let settings = state.settings_service.get_value().await;
    let port = effective_proxy_port(state).await?;
    Ok(serde_json::json!({"enabled": enabled, "port": port,
        "mode": settings.pointer("/sysProxy/mode").and_then(Value::as_str).unwrap_or("manual"),
        "host": settings.pointer("/sysProxy/host").and_then(Value::as_str).unwrap_or("127.0.0.1")}))
}
