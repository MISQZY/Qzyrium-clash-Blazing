use crate::commands::AppState;
use serde_json::Value;
use tauri::AppHandle;

pub async fn handle(
    channel: &str,
    payload: &[Value],
    state: &AppState,
    app: &AppHandle,
) -> Result<Option<Value>, String> {
    match channel {
        "theme:get-custom-themes" => {
            let (themes, skipped_files) = state.theme_store.list_themes();
            Ok(Some(serde_json::json!({
                "themes": themes,
                "skippedFiles": skipped_files
            })))
        }
        "theme:save-custom-theme" => {
            let pack = payload.first().cloned().unwrap_or(Value::Null);
            let themes = state.theme_store.save_theme(pack).map_err(|e| e.to_string())?;
            Ok(Some(serde_json::to_value(themes).unwrap_or(Value::Array(vec![]))))
        }
        "theme:delete-custom-theme" => {
            let id = payload.get(0).and_then(|v| v.as_str()).unwrap_or_default();
            let themes = state.theme_store.delete_theme(id).map_err(|e| e.to_string())?;
            Ok(Some(serde_json::to_value(themes).unwrap_or(Value::Array(vec![]))))
        }
        "config:open-json-file" => {
            let override_path = payload.first().and_then(|v| v.as_str()).map(std::path::PathBuf::from);
            let res = state.maintenance_mgr.open_config_file(app, override_path).await.map_err(|e| e.to_string())?;
            if let Some((file_name, content)) = res {
                Ok(Some(serde_json::json!({
                    "fileName": file_name,
                    "content": content
                })))
            } else {
                Ok(Some(Value::Null))
            }
        }
        "config:save-text-file" => {
            let default_name = payload.first().and_then(|v| v.as_str()).unwrap_or("config.json");
            let content = payload.get(1).and_then(|v| v.as_str()).unwrap_or("");
            let saved = state.maintenance_mgr.save_config_file(app, default_name, content).await.map_err(|e| e.to_string())?;
            Ok(Some(serde_json::json!(saved)))
        }
        _ => Ok(None),
    }
}
