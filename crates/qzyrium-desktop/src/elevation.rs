use anyhow::{bail, Result};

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
mod handoff {
    use super::*;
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

    pub fn launch() -> Result<()> {
        let exe = std::env::current_exe()?;
        let pid = std::process::id();
        let mut param_parts = vec![format!("--elevated-restart {pid}")];
        let is_portable = std::env::args_os().skip(1).any(|a| a == "--portable");
        if is_portable {
            param_parts.push("--portable".to_string());
        }
        if std::env::args_os()
            .skip(1)
            .any(|a| a == "--silent" || a == "-s")
        {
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
pub use handoff::{ensure_elevation_task, launch as restart_as_admin, wait_for_portable_child};

#[cfg(not(windows))]
pub fn ensure_elevation_task() {}

#[cfg(not(windows))]
pub fn restart_as_admin() -> Result<()> {
    bail!("Restart as administrator is only supported on Windows")
}

/// Register per-user URI schemes (`clash://`, `clash-meta://`, `clashmeta://`, `qzyrium://`, `mihomo://`)
/// so browser deep links open Qzyrium directly. Skipped for portable and sandboxed runs.
pub fn register_uri_schemes() {
    #[cfg(windows)]
    {
        if std::env::args_os().skip(1).any(|a| a == "--portable")
            || std::env::var_os("QZYRIUM_USER_DATA").is_some_and(|v| !v.is_empty())
        {
            return;
        }
        use winreg::enums::*;
        use winreg::RegKey;

        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        let exe_str = exe.to_string_lossy().to_string();
        let command = format!("\"{}\" \"%1\"", exe_str);
        let icon_val = format!("\"{}\",0", exe_str);
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        if let Some(exe_name) = exe.file_name().and_then(|n| n.to_str()) {
            let app_key_path = format!(r"Software\Classes\Applications\{}", exe_name);
            if let Ok((app_key, _)) = hkcu.create_subkey(&app_key_path) {
                let _ = app_key.set_value("FriendlyAppName", &crate::PRODUCT_NAME);
            }
        }
        for raw_scheme in qzyrium_core::DEEP_LINK_SCHEMES {
            let scheme = raw_scheme.trim_end_matches("://");
            let base = format!(r"Software\Classes\{}", scheme);
            let Ok((scheme_key, _)) = hkcu.create_subkey(&base) else {
                continue;
            };
            let _ = scheme_key.set_value(
                "",
                &format!("URL:{} ({}) Protocol", crate::PRODUCT_NAME, scheme),
            );
            let _ = scheme_key.set_value("URL Protocol", &"");
            if let Ok((icon_key, _)) = hkcu.create_subkey(format!(r"{}\DefaultIcon", base)) {
                let _ = icon_key.set_value("", &icon_val);
            }
            if let Ok((cmd_key, _)) = hkcu.create_subkey(format!(r"{}\shell\open\command", base)) {
                let current: String = cmd_key.get_value("").unwrap_or_default();
                if current != command {
                    let _ = cmd_key.set_value("", &command);
                }
            }
        }
    }
}

#[cfg(windows)]
mod ipc {
    use qzyrium_service::security::OwnedSecurityDescriptor;
    use windows::core::HSTRING;
    use windows::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_PIPE_CONNECTED, GENERIC_WRITE, HANDLE,
    };
    use windows::Win32::Security::SECURITY_ATTRIBUTES;
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, ReadFile, WriteFile, FILE_FLAGS_AND_ATTRIBUTES, FILE_FLAG_FIRST_PIPE_INSTANCE,
        FILE_SHARE_NONE, OPEN_EXISTING, PIPE_ACCESS_INBOUND,
    };

    #[cfg(not(test))]
    const PIPE_NAME: &str = r"\\.\pipe\QzyriumVPNRustIPC";
    const PIPE_TYPE_BYTE: u32 = 0x0000_0000;
    const PIPE_READMODE_BYTE: u32 = 0x0000_0000;
    const PIPE_WAIT: u32 = 0x0000_0000;
    const PIPE_REJECT_REMOTE_CLIENTS: u32 = 0x0000_0008;

    // `Win32_System_Pipes` is not enabled in qzyrium-desktop/Cargo.toml (`--locked`).
    #[link(name = "kernel32")]
    extern "system" {
        fn CreateNamedPipeW(
            lp_name: *const u16,
            dw_open_mode: u32,
            dw_pipe_mode: u32,
            n_max_instances: u32,
            n_out_buffer_size: u32,
            n_in_buffer_size: u32,
            n_default_time_out: u32,
            lp_security_attributes: *const SECURITY_ATTRIBUTES,
        ) -> HANDLE;
        fn ConnectNamedPipe(h_named_pipe: HANDLE, lp_overlapped: *mut core::ffi::c_void) -> i32;
        fn DisconnectNamedPipe(h_named_pipe: HANDLE) -> i32;
    }

    /// Returns the current process token user SID string (e.g. `S-1-5-21-...`).
    fn current_user_sid_string() -> Option<String> {
        qzyrium_service::security::current_user_sid_string().ok()
    }

    /// Build a security descriptor granting the current user's medium-integrity processes
    /// write access to an elevated instance's IPC pipe (so shortcuts & `clash://` links
    /// still reach the app while running as Administrator for TUN mode).
    fn pipe_security_descriptor_for_current_user() -> Option<OwnedSecurityDescriptor> {
        let sid = current_user_sid_string()?;
        let sddl = format!("D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGW;;;{sid})S:(ML;;NW;;;ME)");
        OwnedSecurityDescriptor::from_sddl(&sddl).ok()
    }

    fn pipe_name() -> HSTRING {
        #[cfg(not(test))]
        let scoped = match current_user_sid_string() {
            Some(sid) => format!(r"{}-{}", PIPE_NAME, sid),
            None => PIPE_NAME.to_string(),
        };
        #[cfg(test)]
        let scoped = format!(r"\\.\pipe\QzyriumVPNRustIPCTest{}", std::process::id());
        HSTRING::from(scoped)
    }

    pub fn notify(deep_link: Option<&str>) -> bool {
        let name = pipe_name();
        let payload = match deep_link {
            Some(url) => format!("URL:{}\n", url),
            None => "ACTIVATE\n".to_string(),
        };
        let bytes = payload.as_bytes();
        unsafe {
            let Ok(h) = CreateFileW(
                &name,
                GENERIC_WRITE.0,
                FILE_SHARE_NONE,
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(0),
                None,
            ) else {
                return false;
            };
            let mut written = 0u32;
            let ok = WriteFile(h, Some(bytes), Some(&mut written), None).is_ok();
            let _ = CloseHandle(h);
            ok
        }
    }

    pub fn spawn_server() -> tokio::sync::mpsc::UnboundedReceiver<Option<String>> {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        std::thread::spawn(move || {
            let name = pipe_name();
            let sd = pipe_security_descriptor_for_current_user();
            let sa = sd.as_ref().map(OwnedSecurityDescriptor::security_attributes);
            let mut first = true;
            loop {
                if tx.is_closed() {
                    break;
                }
                let sa_ptr = sa
                    .as_ref()
                    .map(|s| s as *const SECURITY_ATTRIBUTES)
                    .unwrap_or(core::ptr::null());
                let open_mode = if first {
                    (PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE).0
                } else {
                    PIPE_ACCESS_INBOUND.0
                };
                let h = unsafe {
                    CreateNamedPipeW(
                        name.as_ptr(),
                        open_mode,
                        PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                        1,
                        0,
                        4096,
                        2000,
                        sa_ptr,
                    )
                };
                if h.is_invalid() {
                    first = false;
                    std::thread::sleep(std::time::Duration::from_millis(250));
                    continue;
                }
                first = false;
                let connected = unsafe {
                    ConnectNamedPipe(h, core::ptr::null_mut()) != 0
                        || GetLastError() == ERROR_PIPE_CONNECTED
                };
                if connected {
                    let mut buf = [0u8; 4096];
                    let mut read = 0u32;
                    let ok = unsafe { ReadFile(h, Some(&mut buf), Some(&mut read), None).is_ok() };
                    if ok && read > 0 {
                        let msg = String::from_utf8_lossy(&buf[..read as usize])
                            .trim()
                            .to_string();
                        let event = msg
                            .strip_prefix("URL:")
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty());
                        if tx.send(event).is_err() {
                            unsafe {
                                DisconnectNamedPipe(h);
                                let _ = CloseHandle(h);
                            }
                            break;
                        }
                    }
                }
                unsafe {
                    DisconnectNamedPipe(h);
                    let _ = CloseHandle(h);
                }
            }
        });
        rx
    }
}

#[cfg(not(windows))]
mod ipc {
    use std::io::{Read, Write};
    use std::os::unix::net::{UnixListener, UnixStream};

    fn sock_path() -> std::path::PathBuf {
        let base = std::env::var_os("XDG_RUNTIME_DIR")
            .map(std::path::PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| {
                std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".cache"))
            })
            .unwrap_or_else(std::env::temp_dir);
        let dir = base.join("qzyrium-clash-blazing");
        let _ = std::fs::create_dir_all(&dir);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
        }
        dir.join("ipc.sock")
    }

    pub fn notify(deep_link: Option<&str>) -> bool {
        let Ok(mut stream) = UnixStream::connect(sock_path()) else {
            return false;
        };
        let payload = match deep_link {
            Some(url) => format!("URL:{}\n", url),
            None => "ACTIVATE\n".to_string(),
        };
        stream.write_all(payload.as_bytes()).is_ok()
    }

    pub fn spawn_server() -> tokio::sync::mpsc::UnboundedReceiver<Option<String>> {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        std::thread::spawn(move || {
            let path = sock_path();
            let _ = std::fs::remove_file(&path);
            let Ok(listener) = UnixListener::bind(&path) else {
                return;
            };
            for mut stream in listener.incoming().flatten() {
                let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(2)));
                let mut buf = String::new();
                if Read::by_ref(&mut stream)
                    .take(16 * 1024)
                    .read_to_string(&mut buf)
                    .is_ok()
                {
                    let msg = buf.trim();
                    let event = msg
                        .strip_prefix("URL:")
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty());
                    if tx.send(event).is_err() {
                        break;
                    }
                }
            }
        });
        rx
    }
}

/// Notify an already-running primary instance to focus its window and optionally import a deep link.
pub fn notify_running_instance(deep_link: Option<&str>) -> bool {
    ipc::notify(deep_link)
}

/// Spawn a background IPC listener receiving activation and deep-link messages from secondary launches.
pub fn spawn_single_instance_ipc_server() -> tokio::sync::mpsc::UnboundedReceiver<Option<String>> {
    ipc::spawn_server()
}

/// Holds the OS single-instance lock for the lifetime of the application.
pub struct SingleInstanceGuard {
    #[cfg(windows)]
    handle: windows::Win32::Foundation::HANDLE,
    #[cfg(not(windows))]
    _lock_file: std::fs::File,
}

#[cfg(windows)]
unsafe impl Send for SingleInstanceGuard {}
#[cfg(windows)]
unsafe impl Sync for SingleInstanceGuard {}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        #[cfg(windows)]
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(self.handle);
        }
    }
}

/// Try to acquire single-instance application mutex. Returns `None` if another instance is already running.
pub fn acquire_single_instance_lock() -> Option<SingleInstanceGuard> {
    #[cfg(windows)]
    unsafe {
        #[cfg(not(test))]
        let name = windows::core::w!("Local\\QzyriumVPNRustSingleInstance");
        #[cfg(test)]
        let test_name =
            windows::core::HSTRING::from(format!("Local\\QzyriumLockTest{}", std::process::id()));
        #[cfg(test)]
        let name = windows::core::PCWSTR(test_name.as_ptr());
        use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
        use windows::Win32::System::Threading::CreateMutexW;

        let handle = CreateMutexW(None, false, name).ok()?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = windows::Win32::Foundation::CloseHandle(handle);
            return None;
        }
        Some(SingleInstanceGuard { handle })
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::io::AsRawFd;
        let lock_dir = std::env::temp_dir();
        #[cfg(not(test))]
        let lock_path = lock_dir.join("qzyrium-clash-blazing.lock");
        #[cfg(test)]
        let lock_path = lock_dir.join(format!("qzyrium-lock-test-{}.lock", std::process::id()));
        let file = std::fs::OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .open(lock_path)
            .ok()?;
        let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
        if rc != 0 {
            return None;
        }
        Some(SingleInstanceGuard { _lock_file: file })
    }
}

/// Only the UAC child may wait for the previous process to finish shutdown.
pub fn acquire_startup_lock() -> Option<SingleInstanceGuard> {
    let args: Vec<String> = std::env::args().collect();
    let restart_pos = args.iter().position(|a| a == "--elevated-restart");
    let restarting = restart_pos.is_some() && is_elevated();
    #[cfg(windows)]
    if restarting {
        if let Some(pid) = restart_pos
            .and_then(|idx| args.get(idx + 1))
            .and_then(|s| s.parse::<u32>().ok())
        {
            // Best-effort signal; parent may have already closed the handle after exiting
            let _ = handoff::signal(pid);
        }
    }
    wait_for_lock(restarting)
}

fn wait_for_lock(restarting: bool) -> Option<SingleInstanceGuard> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        let guard = acquire_single_instance_lock();
        if guard.is_some() || !restarting || std::time::Instant::now() >= deadline {
            return guard;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

#[cfg(all(test, windows))]
#[test]
fn restart_waits_for_shutdown_but_regular_launch_exits() {
    let first = acquire_single_instance_lock().unwrap();
    assert!(wait_for_lock(false).is_none());
    let shutdown = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(150));
        drop(first);
    });
    let second = wait_for_lock(true).expect("replacement should acquire the released mutex");
    shutdown.join().unwrap();
    assert!(wait_for_lock(false).is_none());
    drop(second);
}

#[cfg(all(test, windows))]
#[test]
fn ipc_pipe_security_descriptor_builds_and_roundtrips() {
    let mut rx = spawn_single_instance_ipc_server();
    // Give listener thread a moment to call CreateNamedPipeW
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert!(notify_running_instance(Some(
        "clash://install-config?url=https://example.com"
    )));
    let msg = rx.blocking_recv().expect("IPC server must receive message");
    assert_eq!(
        msg.as_deref(),
        Some("clash://install-config?url=https://example.com")
    );
}
