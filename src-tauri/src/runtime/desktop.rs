use tauri::{AppHandle, Emitter, Manager};

pub async fn initialize(app: AppHandle) {
    let Some(state) = app.try_state::<crate::runtime::AppState>() else {
        return;
    };
    if let Err(error) = crate::sys::power_events::start(app.clone()) {
        tracing::error!("Cannot start power observer: {error}");
    }
    {
        let _operation = state.core_operation.lock().await;
        let settings = state.settings_service.get_value().await;
        if let Err(error) = apply_preferences(&app, &state, &settings).await {
            tracing::warn!("Desktop preferences failed: {error}");
            let _ = app.emit("event:warning", error);
        }
    }
    let settings = state.settings_service.get_value().await;
    if settings["general"]["autoConnect"] == true {
        if let Err(error) = crate::core::lifecycle::start_core_internal(&app, &state).await {
            tracing::warn!("Automatic connection failed: {error}");
            let _ = app.emit("event:warning", error);
        }
    }

    if settings["general"]["autoCheckUpdates"] == true {
        if let Err(error) = state.app_updater.check_updates(&app).await {
            tracing::debug!("Automatic update check failed: {error}");
        }
    }
}

pub async fn apply_preferences(
    app: &AppHandle,
    state: &crate::runtime::AppState,
    settings: &serde_json::Value,
) -> Result<(), String> {
    let shortcuts = crate::sys::shortcuts::parse_shortcuts(&settings["general"]["shortcuts"])?;
    state.shortcut_mgr.configure(app, shortcuts).await?;
    if !(cfg!(debug_assertions) && std::env::var_os("QZYRIUM_TEST_DATA_DIR").is_some()) {
        crate::sys::startup::apply_startup_settings(app, settings["general"]["autoStart"] == true)
            .await
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}
