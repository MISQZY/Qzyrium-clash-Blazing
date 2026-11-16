use crate::commands::AppState;
use serde_json::Value;

pub async fn handle(
    channel: &str,
    payload: &[Value],
    state: &AppState,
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
        "config:open-json-file" => Ok(Some(Value::Null)),
        "config:save-text-file" => Ok(Some(serde_json::json!(false))),
        _ => Ok(None),
    }
}
