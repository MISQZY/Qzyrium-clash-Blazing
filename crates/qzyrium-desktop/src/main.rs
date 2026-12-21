#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app_wiring;
mod bootstrap;
mod hooks;
mod ipc;
mod logging;
mod monitors;
mod paths;
mod shortcuts;
mod tray_bridge;
mod tray_popup;
#[cfg(windows)]
mod win_sys;
mod window;
mod ws_client;

pub(crate) use window::UiWindowCmd;

use tracing::error;

fn main() {
    qzyrium_service::security::harden_dll_search_order();
    if bootstrap::handle_early_cli_modes() {
        return;
    }
    logging::init_tracing();
    logging::install_panic_hook();
    if let Err(e) = app_wiring::run_app() {
        error!("Fatal application error: {:?}", e);
        eprintln!("Fatal application error: {:?}", e);
    }
    #[cfg(windows)]
    qzyrium_desktop::elevation::wait_for_portable_child();
}
