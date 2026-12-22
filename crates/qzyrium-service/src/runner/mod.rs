#[cfg(windows)]
mod core_manager;
#[cfg(windows)]
mod ipc_server;

#[cfg(windows)]
mod imp {
    use super::ipc_server::run_ipc_server_with_ready;
    use crate::protocol::{SERVICE_NAME, SERVICE_PIPE_NAME};
    use crate::security::service_root_dir;
    use anyhow::{Context, Result};
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::sync::{Arc, Mutex, OnceLock};
    use tokio::sync::watch;
    use tracing::error;
    use windows::core::{HSTRING, PWSTR};
    use windows::Win32::System::Services::*;

    pub use super::ipc_server::run_ipc_server;

    async fn run_ipc_loop(
        shutdown_rx: watch::Receiver<bool>,
        on_ready: Option<Box<dyn FnOnce() + Send>>,
    ) -> Result<()> {
        run_ipc_server_with_ready(service_root_dir(), SERVICE_PIPE_NAME, shutdown_rx, on_ready)
            .await
    }

    pub fn run_console() -> Result<()> {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()?;
        let (tx, rx) = watch::channel(false);
        rt.spawn(async move {
            let _ = tokio::signal::ctrl_c().await;
            let _ = tx.send(true);
        });
        rt.block_on(run_ipc_loop(rx, None))
    }

    static SCM_SHUTDOWN: OnceLock<Mutex<Option<watch::Sender<bool>>>> = OnceLock::new();
    static SCM_STATUS_HANDLE: OnceLock<usize> = OnceLock::new();
    static SCM_STOP_CHECKPOINT: AtomicU32 = AtomicU32::new(1);

    fn set_scm_state_with_checkpoint(
        state: SERVICE_STATUS_CURRENT_STATE,
        controls: u32,
        exit_code: u32,
        checkpoint: u32,
    ) {
        if let Some(&raw) = SCM_STATUS_HANDLE.get() {
            let status = SERVICE_STATUS {
                dwServiceType: SERVICE_WIN32_OWN_PROCESS,
                dwCurrentState: state,
                dwControlsAccepted: controls,
                dwWin32ExitCode: exit_code,
                dwServiceSpecificExitCode: 0,
                dwCheckPoint: checkpoint,
                dwWaitHint: 5000,
            };
            unsafe {
                let _ = SetServiceStatus(SERVICE_STATUS_HANDLE(raw as *mut _), &status);
            }
        }
    }

    fn set_scm_state(state: SERVICE_STATUS_CURRENT_STATE, controls: u32, exit_code: u32) {
        set_scm_state_with_checkpoint(state, controls, exit_code, 0);
    }

    fn report_stop_pending() {
        let next = SCM_STOP_CHECKPOINT.fetch_add(1, Ordering::Relaxed);
        let checkpoint = if next == 0 {
            SCM_STOP_CHECKPOINT.fetch_add(1, Ordering::Relaxed).max(1)
        } else {
            next
        };
        set_scm_state_with_checkpoint(SERVICE_STOP_PENDING, 0, 0, checkpoint);
    }

    unsafe extern "system" fn service_ctrl_handler(
        control: u32,
        _event_type: u32,
        _event_data: *mut core::ffi::c_void,
        _context: *mut core::ffi::c_void,
    ) -> u32 {
        match control {
            SERVICE_CONTROL_STOP | SERVICE_CONTROL_SHUTDOWN => {
                report_stop_pending();
                if let Some(lock) = SCM_SHUTDOWN.get() {
                    let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(ref tx) = *guard {
                        let _ = tx.send(true);
                    }
                }
                0
            }
            SERVICE_CONTROL_INTERROGATE => 0,
            _ => 120, // ERROR_CALL_NOT_IMPLEMENTED
        }
    }

    unsafe extern "system" fn service_main(_argc: u32, _argv: *mut PWSTR) {
        let name = HSTRING::from(SERVICE_NAME);
        let Ok(handle) = RegisterServiceCtrlHandlerExW(&name, Some(service_ctrl_handler), None)
        else {
            return;
        };
        let _ = SCM_STATUS_HANDLE.set(handle.0 as usize);
        SCM_STOP_CHECKPOINT.store(1, Ordering::Relaxed);
        set_scm_state(SERVICE_START_PENDING, 0, 0);

        let (tx, rx) = watch::channel(false);
        let slot = SCM_SHUTDOWN.get_or_init(|| Mutex::new(None));
        *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);

        let rt = match tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
        {
            Ok(rt) => rt,
            Err(_) => {
                set_scm_state(SERVICE_STOPPED, 0, 1);
                return;
            }
        };

        // Keep SCM informed with incrementing SERVICE_STOP_PENDING checkpoints while stop_core() runs.
        let mut heartbeat_rx = rx.clone();
        let heartbeat_done = Arc::new(AtomicBool::new(false));
        let heartbeat_done_bg = heartbeat_done.clone();
        let heartbeat = rt.spawn(async move {
            loop {
                if *heartbeat_rx.borrow() {
                    break;
                }
                if heartbeat_rx.changed().await.is_err() {
                    return;
                }
            }
            let mut interval = tokio::time::interval(std::time::Duration::from_secs(1));
            // Skip immediate tick because service_ctrl_handler already reported STOP_PENDING.
            interval.tick().await;
            while !heartbeat_done_bg.load(Ordering::Acquire) {
                interval.tick().await;
                if heartbeat_done_bg.load(Ordering::Acquire) {
                    break;
                }
                report_stop_pending();
            }
        });

        // Invoke set_scm_state(SERVICE_RUNNING) synchronously right after initial pipe creation
        // so it can never race with set_scm_state(SERVICE_STOPPED) on an immediate stop.
        let on_ready: Box<dyn FnOnce() + Send> = Box::new(|| {
            set_scm_state(
                SERVICE_RUNNING,
                SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN,
                0,
            );
        });
        let exit_code = match rt.block_on(run_ipc_loop(rx, Some(on_ready))) {
            Ok(()) => 0,
            Err(e) => {
                error!("Qzyrium TUN Service exited with error: {:#}", e);
                1
            }
        };
        heartbeat_done.store(true, Ordering::Release);
        heartbeat.abort();
        let _ = rt.block_on(heartbeat);
        set_scm_state(SERVICE_STOPPED, 0, exit_code);
    }

    pub fn run_windows_service() -> Result<()> {
        let mut svc_name: Vec<u16> = SERVICE_NAME
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let table = [
            SERVICE_TABLE_ENTRYW {
                lpServiceName: PWSTR(svc_name.as_mut_ptr()),
                lpServiceProc: Some(service_main),
            },
            SERVICE_TABLE_ENTRYW::default(),
        ];
        unsafe { StartServiceCtrlDispatcherW(table.as_ptr()) }
            .context("StartServiceCtrlDispatcherW failed (must be started by Windows SCM)")
    }
}

#[cfg(windows)]
pub use imp::{run_console, run_ipc_server, run_windows_service};

#[cfg(not(windows))]
pub fn run_console() -> anyhow::Result<()> {
    anyhow::bail!("Qzyrium TUN Service is Windows-only")
}

#[cfg(not(windows))]
pub fn run_windows_service() -> anyhow::Result<()> {
    anyhow::bail!("Qzyrium TUN Service is Windows-only")
}
