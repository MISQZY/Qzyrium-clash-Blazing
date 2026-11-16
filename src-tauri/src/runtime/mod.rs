pub mod imports;
pub mod desktop;
pub mod rendering;
pub mod windows;
use crate::core::{MihomoApiClient, MihomoProcessManager};
use crate::profile::ProfileRepository;
use crate::settings::SettingService;
use crate::sys::SysProxyService;
use crate::theme::ThemeStore;
use std::{path::PathBuf, sync::Arc};
use tokio::sync::Mutex;

pub struct AppState {
    pub pending_imports: Mutex<std::collections::VecDeque<crate::sys::PendingProfileImport>>,
    pub import_ready: std::sync::atomic::AtomicBool,
    pub shutting_down: std::sync::atomic::AtomicBool,
    pub core_operation: Mutex<()>,
    pub window_mgr: windows::WindowManager,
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
