mod handoff;
mod single_instance;
mod uri_schemes;

/// Returns true if the current process is running with Administrator / elevated privileges.
pub fn is_elevated() -> bool {
    #[cfg(windows)]
    {
        qzyrium_service::security::is_elevated()
    }
    #[cfg(not(windows))]
    {
        unsafe { libc::geteuid() == 0 }
    }
}

#[cfg(windows)]
pub use handoff::wait_for_portable_child;
#[cfg(target_os = "linux")]
pub use handoff::{binary_has_tun_caps, grant_linux_tun_caps, has_linux_cap_tools};
pub use handoff::{ensure_elevation_task, output_has_tun_caps, restart_as_admin};
pub use single_instance::{
    acquire_single_instance_lock, acquire_startup_lock, notify_running_instance,
    spawn_single_instance_ipc_server, stop_single_instance_ipc_server, SingleInstanceGuard,
};
pub use uri_schemes::register_uri_schemes;
