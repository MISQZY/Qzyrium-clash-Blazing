use crate::commands::AppState;
use crate::profile::models::{AddProfileDto, CustomRuleItem, ProfileInfoPatch};
use serde_json::Value;
use tauri::{AppHandle, Manager};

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
            if let Some(tray) = app.try_state::<tauri::tray::TrayIcon>() {
                crate::tray::refresh_tray_menu(app, &tray, state).await;
            }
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
            state.profile_repo.delete(id).await.map_err(|e| e.to_string())?;
            if let Some(tray) = app.try_state::<tauri::tray::TrayIcon>() {
                crate::tray::refresh_tray_menu(app, &tray, state).await;
            }
            Ok(Some(Value::Null))
        }
        "profile:update" => {
            let id = payload.get(0).and_then(|v| v.as_str()).unwrap_or_default();
            state.profile_repo.update(id).await.map_err(|e| e.to_string())?;
            Ok(Some(Value::Null))
        }
        "profile:get-raw-config" => {
            let id = payload.get(0).and_then(|v| v.as_str()).unwrap_or_default();
            let config = state.profile_repo.get_raw_config(id).await.map_err(|e| e.to_string())?;
            Ok(Some(serde_json::to_value(config).unwrap_or(Value::Null)))
        }
        "profile:save-raw-config" => {
            let id = payload.get(0).and_then(|v| v.as_str()).unwrap_or_default();
            let content = payload.get(1).and_then(|v| v.as_str()).unwrap_or_default();
            state.profile_repo.save_raw_config(id, content).await.map_err(|e| e.to_string())?;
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
        "profile:save-custom-rules" => {
            let id = payload.get(0).and_then(|v| v.as_str()).unwrap_or_default();
            let rules_val = payload.get(1).cloned().unwrap_or(Value::Null);
            let rules: Vec<CustomRuleItem> = serde_json::from_value(rules_val).map_err(|e| e.to_string())?;
            state.profile_repo.save_custom_rules(id, rules).await.map_err(|e| e.to_string())?;
            Ok(Some(Value::Null))
        }
        "profile:validate-custom-rules" => {
            let rules_val = payload.get(1).cloned().unwrap_or(Value::Array(vec![]));
            Ok(Some(rules_val))
        }
        _ => Ok(None),
    }
}
