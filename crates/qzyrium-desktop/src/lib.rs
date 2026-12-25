pub const PRODUCT_NAME: &str = "Qzyrium - Clash (Blaze)";
pub const APP_ID: &str = "com.misqzy.qzyrium.clash.blaze";
pub const DATA_DIR_SLUG: &str = "qzyrium-clash-blazing";
pub mod elevation;
pub mod file_logger;
pub mod pac;
pub mod portable_update;
pub mod process_job;
pub mod process_manager;
pub mod startup;
pub mod sys_proxy;
pub mod tray;

pub use elevation::{
    acquire_single_instance_lock, is_elevated, restart_as_admin, SingleInstanceGuard,
};
pub use file_logger::FileLogger;
pub use pac::{generate_default_pac_script, render_custom_pac_script, PacServer};
pub use process_job::ensure_child_job;
pub use process_manager::{
    classify_kernel_failure, install_geo_resources, resolve_resource_file, MihomoSupervisor,
};
pub use startup::set_auto_start;
pub use sys_proxy::DesktopSysProxy;
pub use tray::{TrayAction, TrayController, TrayLabels};
