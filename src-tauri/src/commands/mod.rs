pub mod app;
pub mod kernel;
pub mod mihomo;
pub mod profile;
pub mod settings;
pub mod sysproxy;
pub mod theme;

use crate::core::{MihomoApiClient, MihomoProcessManager};
use crate::profile::ProfileRepository;
use crate::settings::SettingService;
use crate::sys::SysProxyService;
use crate::theme::ThemeStore;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{AppHandle, Manager, State};
use tokio::sync::Mutex;
use tracing::warn;

pub struct AppState {
    pub shutting_down: std::sync::atomic::AtomicBool,
    pub core_operation: Mutex<()>,
    pub core_only: std::sync::atomic::AtomicBool,
    pub process_mgr: Arc<MihomoProcessManager>,
    pub api_client: Arc<Mutex<MihomoApiClient>>,
    pub profile_repo: Arc<ProfileRepository>,
    pub sys_proxy: Arc<Mutex<SysProxyService>>,
    pub settings_service: Arc<SettingService>,
    pub theme_store: Arc<ThemeStore>,
    pub maintenance_mgr: Arc<crate::maintenance::MaintenanceManager>,
    pub app_updater: Arc<crate::maintenance::AppUpdateManager>,
    pub power_mgr: Arc<crate::sys::PowerManager>,
    pub shortcut_mgr: Arc<crate::sys::ShortcutManager>,
    pub globe_resolver: Arc<crate::core::GlobeResolver>,
    pub icon_cache: Arc<crate::sys::ProcessIconCache>,
    pub data_dir: PathBuf,
}

pub fn resolve_bundled_core_path(app: &AppHandle, data_dir: &std::path::Path) -> PathBuf {
    // 1. Data dir override
    let p = data_dir.join("resources").join("sidecar").join("mihomo.exe");
    if p.exists() {
        return p;
    }

    // 2. Resource dir from Tauri
    if let Ok(res_dir) = app.path().resource_dir() {
        let p = res_dir.join("resources").join("sidecar").join("mihomo.exe");
        if p.exists() {
            return p;
        }
    }

    // 3. Beside current executable
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            let p = parent.join("resources").join("sidecar").join("mihomo.exe");
            if p.exists() {
                return p;
            }
            let p_up = parent.join("_up_").join("resources").join("sidecar").join("mihomo.exe");
            if p_up.exists() {
                return p_up;
            }
        }
    }

    // 4. Working directory
    let cwd_p = PathBuf::from("resources").join("sidecar").join("mihomo.exe");
    if cwd_p.exists() {
        return cwd_p;
    }

    let parent_cwd_p = PathBuf::from("..").join("resources").join("sidecar").join("mihomo.exe");
    if parent_cwd_p.exists() {
        return parent_cwd_p;
    }

    data_dir.join("resources").join("sidecar").join("mihomo.exe")
}

pub fn resolve_mihomo_path(app: &AppHandle, data_dir: &std::path::Path) -> PathBuf {
    let settings_file = data_dir.join("settings.json");
    let channel = if settings_file.exists() {
        std::fs::read_to_string(&settings_file)
            .ok()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
            .and_then(|v| v.pointer("/kernel/channel").and_then(|c| c.as_str().map(String::from)))
    } else {
        None
    };
    crate::core::updater::resolve_core_binary_path(app, data_dir, channel.as_deref())
}

pub fn resolve_files_dir(app: &AppHandle, data_dir: &std::path::Path) -> Option<PathBuf> {
    let candidates = [
        data_dir.join("resources").join("files"),
        app.path().resource_dir().map(|r| r.join("resources").join("files")).unwrap_or_default(),
        app.path().resource_dir().map(|r| r.join("_up_").join("resources").join("files")).unwrap_or_default(),
        std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.join("resources").join("files"))).unwrap_or_default(),
        std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.join("_up_").join("resources").join("files"))).unwrap_or_default(),
        PathBuf::from("resources").join("files"),
        PathBuf::from("..").join("resources").join("files"),
    ];

    for candidate in candidates {
        if candidate.exists() && candidate.is_dir() {
            return Some(candidate);
        }
    }
    None
}

pub fn install_geo_resources(app: &AppHandle, data_dir: &std::path::Path) {
    if let Some(files_dir) = resolve_files_dir(app, data_dir) {
        for file in &["country.mmdb", "geosite.dat", "geoip.dat"] {
            let src = files_dir.join(file);
            let dst = data_dir.join(file);
            if src.exists() {
                let should_copy = if !dst.exists() {
                    true
                } else if let (Ok(src_meta), Ok(dst_meta)) = (src.metadata(), dst.metadata()) {
                    src_meta.len() != dst_meta.len()
                } else {
                    false
                };

                if should_copy {
                    if let Err(e) = std::fs::copy(&src, &dst) {
                        tracing::warn!("Failed to copy geo database {:?}: {}", file, e);
                    } else {
                        tracing::info!("Synchronized geo database {:?} to {:?}", file, dst);
                    }
                }
            }
        }
    }
}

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
