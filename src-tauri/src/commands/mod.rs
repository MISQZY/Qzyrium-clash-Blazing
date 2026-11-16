pub mod app;
pub mod kernel;
pub mod mihomo;
pub mod profile;
pub mod settings;
pub mod sysproxy;
pub mod theme;

use serde_json::Value;
use tauri::{AppHandle, Manager, State};
use tracing::warn;

pub use crate::runtime::AppState;

pub use crate::core::resources::{resolve_bundled_core_path, resolve_mihomo_path, install_geo_resources};

#[tauri::command]
pub async fn ipc_invoke(
    channel: String,
    payload: Vec<Value>,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<Value, String> {
    // 1. Kernel commands
    if let Some(res) = kernel::handle(&channel, &payload, &state, &app).await? {
        return Ok(res);
    }

    // 2. Mihomo commands
    if let Some(res) = mihomo::handle(&channel, &payload, &state).await? {
        return Ok(res);
    }

    // 3. Profile commands
    if let Some(res) = profile::handle(&channel, &payload, &state, &app).await? {
        return Ok(res);
    }

    // 4. System Proxy commands
    if let Some(res) = sysproxy::handle(&channel, &payload, &state, &app).await? {
        return Ok(res);
    }

    // 5. Settings commands
    if let Some(res) = settings::handle(&channel, &payload, &state, &app).await? {
        return Ok(res);
    }

    // 6. Theme commands
    if let Some(res) = theme::handle(&channel, &payload, &state, &app).await? {
        return Ok(res);
    }

    // 7. App and Window commands
    if let Some(res) = app::handle(&channel, &payload, &state, &app).await? {
        return Ok(res);
    }

    warn!("Unhandled IPC channel requested: {}", channel);
    Err(format!("Unsupported IPC channel: {}", channel))
}
