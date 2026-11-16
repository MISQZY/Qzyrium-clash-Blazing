use crate::core::{ActiveConfigBuilder, CoreState};
use crate::runtime::AppState;
use tauri::AppHandle;

pub async fn start_core_internal(app: &AppHandle, state: &AppState) -> Result<(), String> {
    let _operation = state.core_operation.lock().await;
    state.power_mgr.set_desired_running(true);
    let result = start_core_locked(app, state).await;
    if result.is_err() {
        state.power_mgr.set_desired_running(false);
    }
    result
}

pub async fn restart_core_internal(app: &AppHandle, state: &AppState) -> Result<(), String> {
    let _operation = state.core_operation.lock().await;
    state.power_mgr.set_desired_running(true);
    let result = async { stop_core_locked(state).await?; start_core_locked(app, state).await }.await;
    if result.is_err() { state.power_mgr.set_desired_running(false); }
    result
}

pub(crate) async fn recover_core_internal(
    app: &AppHandle,
    state: &AppState,
    sequence: u32,
    after_sleep: bool,
) -> Result<(), String> {
    let _operation = state.core_operation.lock().await;
    if !state.power_mgr.can_recover(sequence)
        || state
            .shutting_down
            .load(std::sync::atomic::Ordering::SeqCst)
    {
        return Ok(());
    }
    let settings = state.settings_service.get_value().await;
    let preference = if after_sleep {
        "reconnectAfterSleep"
    } else {
        "autoRestartCore"
    };
    if settings["general"][preference] != true {
        return Ok(());
    }
    if state.process_mgr.get_state().await == CoreState::Running {
        if !after_sleep {
            return Ok(());
        }
        stop_core_locked(state).await?;
    }
    start_core_locked(app, state).await
}

/// Caller holds core_operation for the entire lifecycle transaction.
pub(crate) async fn start_core_locked(app: &AppHandle, state: &AppState) -> Result<(), String> {
    if state
        .shutting_down
        .load(std::sync::atomic::Ordering::SeqCst)
    {
        return Err("Application is shutting down".into());
    }
    if state.process_mgr.get_state().await == CoreState::Running {
        return Ok(());
    }
    let settings = state.settings_service.get_value().await;
    let (_, controller, secret, _) = crate::settings::SettingService::extract_ports(&settings);
    let active_profile = state.profile_repo.get_active().await;
    let _profile_operation = match &active_profile {
        Some(profile) => Some(
            state
                .profile_repo
                .profile_guard(&profile.id)
                .await
                .map_err(|e| e.to_string())?,
        ),
        None => None,
    };

    let profile_yaml = match &active_profile {
        Some(p) => state
            .profile_repo
            .get_raw_config(&p.id)
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("Profile file is missing: {}", p.name))?,
        None => String::new(),
    };

    let config_path = state.data_dir.join("active-config.yaml");
    let proxy_enabled =
        settings["sysProxy"]["enable"] == true && settings["kernel"]["tun"]["enable"] != true;
    let mut builder = ActiveConfigBuilder::from_settings(settings.clone());
    let binary_path = crate::core::resources::resolve_mihomo_path(app, &state.data_dir);
    crate::core::resources::install_geo_resources_async(app, &state.data_dir).await;
    if let Some(profile) = &active_profile {
        let rules = state
            .profile_repo
            .get_custom_rules(&profile.id)
            .await
            .map_err(|e| e.to_string())?;
        if !rules.is_empty() {
            let checked = crate::core::rule_validation::validate_rules(
                &builder,
                &profile_yaml,
                rules,
                &binary_path,
                &state.data_dir,
            )
            .await
            .map_err(|e| e.to_string())?;
            state
                .profile_repo
                .save_custom_rules(&profile.id, checked.clone())
                .await
                .map_err(|e| e.to_string())?;
            builder = builder.with_rules(checked);
        }
    }
    let effective = builder
        .effective_values_async(&profile_yaml)
        .await
        .map_err(|e| e.to_string())?;
    let proxy_port = effective["ports"]["mixed-port"]["value"].as_u64().unwrap() as u16;
    builder
        .build_and_write_async(&profile_yaml, &config_path)
        .await
        .map_err(|e| e.to_string())?;

    let _ = state
        .process_mgr
        .start(binary_path, config_path, state.data_dir.clone())
        .await?;

    let client = {
        let mut client = state.api_client.lock().await;
        client.update_target(controller, secret);
        client.clone()
    };
    let ready = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            if state.process_mgr.get_state().await != CoreState::Running {
                return Err("Mihomo exited before its API became ready".to_string());
            }
            if client.get_version().await.is_ok() {
                return Ok(());
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap_or_else(|_| Err("Mihomo API did not become ready in 5 seconds".into()));
    if let Err(error) = ready {
        state.process_mgr.stop().await?;
        return Err(error);
    }
    let proxy = state.sys_proxy.lock().await;
    if let Err(error) = proxy
        .apply_proxy(proxy_enabled, &settings, proxy_port)
        .await
    {
        state.process_mgr.stop().await?;
        return Err(error.to_string());
    }
    Ok(())
}

pub async fn stop_core_internal(state: &AppState) -> Result<(), String> {
    let _operation = state.core_operation.lock().await;
    state.power_mgr.set_desired_running(false);
    stop_core_locked(state).await
}

/// Caller holds core_operation for the entire lifecycle transaction.
pub(crate) async fn stop_core_locked(state: &AppState) -> Result<(), String> {
    let settings = state.settings_service.get_value().await;
    let proxy_result = state
        .sys_proxy
        .lock()
        .await
        .apply_proxy(false, &settings, 0)
        .await
        .map_err(|e| e.to_string());
    if state.process_mgr.get_state().await == CoreState::Running {
        let client = state.api_client.lock().await.clone();
        let _ = tokio::time::timeout(
            std::time::Duration::from_millis(600),
            client.patch_configs(serde_json::json!({ "tun": { "enable": false } })),
        )
        .await;
        let _ = tokio::time::timeout(
            std::time::Duration::from_millis(400),
            client.close_all_connections(),
        )
        .await;
    }
    state.process_mgr.stop().await?;
    proxy_result
}
