#[cfg(windows)]
mod imp {
    use super::super::is_elevated;
    use anyhow::{bail, Result};
    use qzyrium_service::security::spawn_elevated_process;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::sync::Mutex;
    use windows::core::HSTRING;
    use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
    use windows::Win32::System::Threading::*;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    static PORTABLE_CHILD: Mutex<Option<OwnedHandle>> = Mutex::new(None);

    fn event_name(pid: u32) -> HSTRING {
        HSTRING::from(format!("Local\\QzyriumElevatedReady-{pid}"))
    }

    fn task_event_name() -> HSTRING {
        HSTRING::from("Local\\QzyriumElevatedReady-Task")
    }

    /// Clean up any legacy unsafe on-demand elevation scheduled tasks.
    /// Silent TUN elevation is now handled safely by the admin-only `QzyriumTunService`
    /// (`qzyrium-service.exe`), so no `HighestAvailable` task ever points at a user-writable path.
    pub fn ensure_elevation_task() {
        if !is_elevated() {
            return;
        }
        qzyrium_service::installer::cleanup_legacy_elevation_tasks();
    }

    fn quote_win_arg(arg: &str) -> String {
        let mut out = String::with_capacity(arg.len() + 2);
        out.push('"');
        let mut backslashes = 0usize;
        for ch in arg.chars() {
            if ch == '\\' {
                backslashes += 1;
            } else if ch == '"' {
                for _ in 0..(backslashes * 2 + 1) {
                    out.push('\\');
                }
                out.push('"');
                backslashes = 0;
            } else {
                for _ in 0..backslashes {
                    out.push('\\');
                }
                out.push(ch);
                backslashes = 0;
            }
        }
        for _ in 0..(backslashes * 2) {
            out.push('\\');
        }
        out.push('"');
        out
    }

    pub fn launch() -> Result<()> {
        let exe = std::env::current_exe()?;
        let pid = std::process::id();
        let mut param_parts = vec![format!("--elevated-restart {pid}")];
        let raw_args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
        let is_portable = raw_args.iter().any(|a| a == "--portable");
        if is_portable {
            param_parts.push("--portable".to_string());
        }
        if let Some(pos) = raw_args.iter().position(|a| a == "--portable-exe") {
            if let Some(path_arg) = raw_args.get(pos + 1) {
                let p = path_arg.to_string_lossy();
                if !p.is_empty() {
                    param_parts.push(format!("--portable-exe {}", quote_win_arg(&p)));
                }
            }
        }
        if raw_args.iter().any(|a| a == "--silent" || a == "-s") {
            param_parts.push("--silent".to_string());
        }
        let args = param_parts.join(" ");
        unsafe {
            let ready =
                OwnedHandle::from_raw_handle(CreateEventW(None, true, false, &event_name(pid))?.0);
            let _ = ResetEvent(HANDLE(ready.as_raw_handle()));
            let child = spawn_elevated_process(&exe, &args, SW_SHOWNORMAL.0)?;
            let child_handle = HANDLE(child.as_raw_handle());
            // Do not quit on cancellation, a failed launch, or an early child exit.
            let status =
                WaitForMultipleObjects(&[HANDLE(ready.as_raw_handle()), child_handle], false, 15000);
            if status == WAIT_OBJECT_0 {
                if is_portable {
                    *PORTABLE_CHILD.lock().unwrap_or_else(|e| e.into_inner()) = Some(child);
                }
                return Ok(());
            }
            if status.0 == WAIT_OBJECT_0.0 + 1 {
                let mut exit_code = 0u32;
                let _ = GetExitCodeProcess(child_handle, &mut exit_code);
                bail!(
                    "Elevated application exited unexpectedly before confirming startup (code 0x{exit_code:X})"
                );
            }
            bail!(
                "Elevated application did not confirm startup within 15s (status {})",
                status.0
            );
        }
    }

    pub fn signal(pid: u32) -> Result<()> {
        unsafe {
            let name = if pid == 0 {
                task_event_name()
            } else {
                event_name(pid)
            };
            let ready =
                OwnedHandle::from_raw_handle(OpenEventW(EVENT_MODIFY_STATE, false, &name)?.0);
            SetEvent(HANDLE(ready.as_raw_handle()))?;
        }
        Ok(())
    }

    #[test]
    fn replacement_signals_readiness_across_processes() {
        const KEY: &str = "QZYRIUM_TEST_PARENT_PID";
        if let Ok(parent) = std::env::var(KEY) {
            signal(parent.parse().unwrap()).unwrap();
            return;
        }
        let pid = std::process::id();
        let ready = unsafe {
            OwnedHandle::from_raw_handle(
                CreateEventW(None, true, false, &event_name(pid)).unwrap().0,
            )
        };
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .env(KEY, pid.to_string())
            .arg("replacement_signals_readiness_across_processes")
            .spawn()
            .unwrap();
        let status = unsafe { WaitForSingleObject(HANDLE(ready.as_raw_handle()), 10000) };
        assert!(child.wait().unwrap().success());
        assert_eq!(status, WAIT_OBJECT_0);
    }

    // NSIS removes the extracted files as soon as its original child exits.
    // Wait only after run_app has dropped the instance guard, tray and runtime.
    pub fn wait_for_portable_child() {
        if let Some(child) = PORTABLE_CHILD
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            unsafe {
                WaitForSingleObject(HANDLE(child.as_raw_handle()), INFINITE);
            }
        }
    }
}

#[cfg(windows)]
pub(super) use imp::signal;
#[cfg(windows)]
pub use imp::{ensure_elevation_task, launch as restart_as_admin, wait_for_portable_child};

#[cfg(not(windows))]
pub fn ensure_elevation_task() {}

#[cfg(not(windows))]
pub fn restart_as_admin() -> anyhow::Result<()> {
    anyhow::bail!("Restart as administrator is only supported on Windows")
}
