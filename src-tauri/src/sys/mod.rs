pub mod clipboard;
pub mod deeplink;
pub mod elevation;
pub mod linux_proxy;
pub mod macos_proxy;
pub mod pac;
pub mod power;
pub mod process_icon;
pub mod proxy;
pub mod shortcuts;
pub mod startup;
#[cfg(windows)]
pub mod process_job;

pub use clipboard::{read_clipboard_text, write_clipboard_text};
pub use deeplink::{extract_protocol_url, parse_subscription_import_url, PendingProfileImport};
pub use elevation::*;
pub use linux_proxy::{
    apply_linux_startup, flush_system_dns, grant_linux_core_capabilities, LinuxBackend,
    LinuxProxySettings, LinuxProxySnapshot, LinuxSnapshotEntry,
};
pub use pac::{generate_pac_script, PacServer};
pub use power::PowerManager;
pub use process_icon::{get_process_icon, ProcessIconCache};
pub use proxy::SysProxyService;
pub use shortcuts::ShortcutManager;
pub use startup::apply_startup_settings;

pub mod power_events;

pub mod desktop_command;
