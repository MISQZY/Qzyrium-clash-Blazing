use crate::core::{MihomoApiClient, MihomoProcessManager};
use crate::profile::ProfileRepository;
use crate::settings::SettingService;
use crate::sys::SysProxyService;
use crate::theme::ThemeStore;
use std::{path::PathBuf, sync::Arc};
use tokio::sync::Mutex;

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

