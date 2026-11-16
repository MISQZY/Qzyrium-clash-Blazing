use crate::runtime::AppState;
use crate::profile::models::{AddProfileDto, CustomRuleItem, ProfileInfoPatch};
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager};

pub async fn handle(
    channel: &str,
    payload: &[Value],
    state: &AppState,
    app: &AppHandle,
) -> Result<Option<Value>, String> {
    match channel {
        "profile:get-list" => {
            let list = state.profile_repo.get_list().await;
            Ok(Some(serde_json::to_value(list).unwrap_or(Value::Array(vec![]))))
        }
        "profile:get-active" => {
            let active = state.profile_repo.get_active().await;
            Ok(Some(serde_json::to_value(active).unwrap_or(Value::Null)))
        }
        "profile:set-active" => {
            let id = payload.get(0).and_then(|v| v.as_str()).unwrap_or_default();
            state.profile_repo.set_active(id).await.map_err(|e| e.to_string())?;
            apply_active_profile(id, state, app).await?;
            Ok(Some(Value::Null))
        }
        "profile:add" => {
            let dto_val = payload.first().cloned().unwrap_or(Value::Null);
            let dto: AddProfileDto = serde_json::from_value(dto_val).map_err(|e| e.to_string())?;
            let created = state.profile_repo.add(dto).await.map_err(|e| e.to_string())?;
            if let Some(tray) = app.try_state::<tauri::tray::TrayIcon>() {
                crate::tray::refresh_tray_menu(app, &tray, state).await;
            }
            Ok(Some(serde_json::to_value(created).unwrap_or(Value::Null)))
        }
        "profile:delete" => {
            let id = payload.get(0).and_then(|v| v.as_str()).unwrap_or_default();
            let active = state.profile_repo.get_active().await;
            state.profile_repo.delete(id).await.map_err(|e| e.to_string())?;
            if active.is_some_and(|profile| profile.id == id) && state.process_mgr.get_state().await == crate::core::CoreState::Running {
                crate::core::lifecycle::stop_core_internal(state).await?;
                crate::core::lifecycle::start_core_internal(app, state).await?;
            }
            let _ = app.emit("event:settings-changed", ());
            if let Some(tray) = app.try_state::<tauri::tray::TrayIcon>() {
                crate::tray::refresh_tray_menu(app, &tray, state).await;
            }
            Ok(Some(Value::Null))
        }
        "profile:update" => {
            let id = payload.get(0).and_then(|v| v.as_str()).unwrap_or_default();
            let changed = match state.profile_repo.update(id).await {
                Ok(changed) => changed,
                Err(error) => {
                    let _ = app.emit("event:settings-changed", ());
                    return Err(error.to_string());
                }
            };
            if changed { apply_active_profile(id, state, app).await?; }
            else { let _ = app.emit("event:settings-changed", ()); }
            Ok(Some(Value::Null))
        }
        "profile:get-raw-config" => {
            let id = payload.get(0).and_then(|v| v.as_str()).unwrap_or_default();
            let config = state.profile_repo.get_raw_config(id).await.map_err(|e| e.to_string())?;
            Ok(Some(serde_json::to_value(config).unwrap_or(Value::Null)))
        }
        "profile:save-raw-config" => {
            let id = payload.get(0).and_then(|v| v.as_str()).unwrap_or_default();
            let _operation = state.profile_repo.profile_guard(id).await.map_err(|e| e.to_string())?;
            let content = payload.get(1).and_then(|v| v.as_str()).unwrap_or_default();
            if !state.profile_repo.get_list().await.iter().any(|profile| profile.id == id) {
                return Err("Profile not found".into());
            }
            let rules = state.profile_repo.get_custom_rules(id).await.map_err(|e| e.to_string())?;
            let builder = crate::core::ActiveConfigBuilder::from_settings(state.settings_service.get_value().await);
            crate::core::resources::install_geo_resources_async(app, &state.data_dir).await;
            let binary = crate::core::resources::resolve_mihomo_path(app, &state.data_dir);
            let checked = crate::core::rule_validation::validate_rules(&builder, content, rules, &binary, &state.data_dir).await.map_err(|e| e.to_string())?;
            state.profile_repo.save_profile_content(id, content, &checked).await.map_err(|e| e.to_string())?;
            drop(_operation);
            apply_active_profile(id, state, app).await?;
            Ok(Some(Value::Null))
        }
        "profile:update-info" => {
            let id = payload.get(0).and_then(|v| v.as_str()).unwrap_or_default();
            let patch_val = payload.get(1).cloned().unwrap_or(Value::Null);
            let patch: ProfileInfoPatch = serde_json::from_value(patch_val).map_err(|e| e.to_string())?;
            let updated = state.profile_repo.update_info(id, patch).await.map_err(|e| e.to_string())?;
            Ok(Some(serde_json::to_value(updated).unwrap_or(Value::Null)))
        }
        "profile:get-custom-rules" => {
            let id = payload.get(0).and_then(|v| v.as_str()).unwrap_or_default();
            let rules = state.profile_repo.get_custom_rules(id).await.map_err(|e| e.to_string())?;
            Ok(Some(serde_json::to_value(rules).unwrap_or(Value::Array(vec![]))))
        }
        "profile:save-custom-rules" | "profile:validate-custom-rules" => {
            let id = payload.first().and_then(|v| v.as_str()).ok_or("Profile ID is required")?;
            if !state.profile_repo.get_list().await.iter().any(|profile| profile.id == id) {
                return Err("Profile not found".into());
            }
            let _operation = state.profile_repo.profile_guard(id).await.map_err(|e| e.to_string())?;
            let rules: Vec<CustomRuleItem> = serde_json::from_value(payload.get(1).cloned().ok_or("Rules are required")?).map_err(|e| e.to_string())?;
            let profile = state.profile_repo.get_raw_config(id).await.map_err(|e| e.to_string())?.ok_or("Profile file is missing")?;
            let settings = state.settings_service.get_value().await;
            let builder = crate::core::ActiveConfigBuilder::from_settings(settings);
            crate::core::resources::install_geo_resources_async(app, &state.data_dir).await;
            let binary = crate::core::resources::resolve_mihomo_path(app, &state.data_dir);
            let checked = crate::core::rule_validation::validate_rules(&builder, &profile, rules, &binary, &state.data_dir).await.map_err(|e| e.to_string())?;
            if channel == "profile:validate-custom-rules" {
                return Ok(Some(serde_json::to_value(checked).map_err(|e| e.to_string())?));
            }
            state.profile_repo.save_custom_rules(id, checked).await.map_err(|e| e.to_string())?;
            drop(_operation);
            apply_active_profile(id, state, app).await?;
            Ok(Some(Value::Null))
        }
        _ => Ok(None),
    }
}

async fn apply_active_profile(id: &str, state: &AppState, app: &AppHandle) -> Result<(), String> {
    let active = state.profile_repo.get_active().await;
    if active.as_ref().is_some_and(|profile| profile.id == id) && state.process_mgr.get_state().await == crate::core::CoreState::Running {
        crate::core::lifecycle::stop_core_internal(state).await?;
        crate::core::lifecycle::start_core_internal(app, state).await?;
    }
    let _ = app.emit("event:settings-changed", ());
    if let Some(tray) = app.try_state::<tauri::tray::TrayIcon>() {
        crate::tray::refresh_tray_menu(app, &tray, state).await;
    }
    Ok(())
}
