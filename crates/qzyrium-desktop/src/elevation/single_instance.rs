#[cfg(windows)]
mod ipc {
    use qzyrium_service::security::OwnedSecurityDescriptor;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use windows::core::HSTRING;
    use windows::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_PIPE_CONNECTED, GENERIC_WRITE, HANDLE,
    };
    use windows::Win32::Security::SECURITY_ATTRIBUTES;
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, ReadFile, WriteFile, FILE_FLAGS_AND_ATTRIBUTES, FILE_FLAG_FIRST_PIPE_INSTANCE,
        FILE_SHARE_NONE, OPEN_EXISTING, PIPE_ACCESS_INBOUND,
    };

    struct ServerControl {
        stop: Arc<AtomicBool>,
        finished: Arc<AtomicBool>,
        handle: Option<std::thread::JoinHandle<()>>,
    }

    static SERVER_CONTROL: Mutex<Option<ServerControl>> = Mutex::new(None);

    struct FinishGuard(Arc<AtomicBool>);
    impl Drop for FinishGuard {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }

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

    pub fn stop_server() {
        let Some(mut ctrl) = SERVER_CONTROL
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        else {
            return;
        };
        ctrl.stop.store(true, Ordering::SeqCst);
        let name = pipe_name();
        // Wake ConnectNamedPipe by opening & immediately closing a dummy client handle
        // until the listener thread observes `stop == true`, closes the pipe, and exits.
        for _ in 0..25 {
            if ctrl.finished.load(Ordering::SeqCst) {
                break;
            }
            unsafe {
                if let Ok(h) = CreateFileW(
                    &name,
                    GENERIC_WRITE.0,
                    FILE_SHARE_NONE,
                    None,
                    OPEN_EXISTING,
                    FILE_FLAGS_AND_ATTRIBUTES(0),
                    None,
                ) {
                    let _ = CloseHandle(h);
                }
            }
            if ctrl.finished.load(Ordering::SeqCst) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        if ctrl.finished.load(Ordering::SeqCst) {
            if let Some(handle) = ctrl.handle.take() {
                let _ = handle.join();
            }
        }
    }

    pub fn spawn_server() -> tokio::sync::mpsc::UnboundedReceiver<Option<String>> {
        stop_server();
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let stop = Arc::new(AtomicBool::new(false));
        let finished = Arc::new(AtomicBool::new(false));
        let stop_t = stop.clone();
        let finished_t = finished.clone();
        let handle = std::thread::spawn(move || {
            let _finish_guard = FinishGuard(finished_t);
            let name = pipe_name();
            let sd = pipe_security_descriptor_for_current_user();
            let sa = sd.as_ref().map(OwnedSecurityDescriptor::security_attributes);
            let mut first = true;
            loop {
                if tx.is_closed() || stop_t.load(Ordering::SeqCst) {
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
                    for _ in 0..10 {
                        if tx.is_closed() || stop_t.load(Ordering::SeqCst) {
                            return;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(25));
                    }
                    continue;
                }
                first = false;
                let connected = unsafe {
                    ConnectNamedPipe(h, core::ptr::null_mut()) != 0
                        || GetLastError() == ERROR_PIPE_CONNECTED
                };
                if tx.is_closed() || stop_t.load(Ordering::SeqCst) {
                    unsafe {
                        DisconnectNamedPipe(h);
                        let _ = CloseHandle(h);
                    }
                    break;
                }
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
        *SERVER_CONTROL.lock().unwrap_or_else(|e| e.into_inner()) = Some(ServerControl {
            stop,
            finished,
            handle: Some(handle),
        });
        rx
    }
}

#[cfg(not(windows))]
fn user_runtime_dir() -> std::path::PathBuf {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
        .map(|p| p.join("qzyrium-clash-blazing"))
        .or_else(|| {
            std::env::var_os("HOME")
                .map(std::path::PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|h| h.join(".cache").join("qzyrium-clash-blazing"))
        })
        .unwrap_or_else(|| {
            std::env::temp_dir().join(format!("qzyrium-clash-blazing-{}", unsafe {
                libc::geteuid()
            }))
        });
    let _ = std::fs::create_dir_all(&dir);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    }
    dir
}

#[cfg(not(windows))]
mod ipc {
    use std::io::{Read, Write};
    use std::os::unix::net::{UnixListener, UnixStream};

    fn sock_path() -> std::path::PathBuf {
        super::user_runtime_dir().join("ipc.sock")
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

    pub fn stop_server() {}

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

/// Stop the background single-instance IPC listener and release its OS pipe handle so an
/// elevated child process can immediately bind the single-instance pipe.
pub fn stop_single_instance_ipc_server() {
    ipc::stop_server();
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
        let lock_dir = user_runtime_dir();
        #[cfg(not(test))]
        let lock_path = lock_dir.join("instance.lock");
        #[cfg(test)]
        let lock_path = lock_dir.join(format!("instance-test-{}.lock", std::process::id()));
        let file = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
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

/// Elevated UAC children and post-update relaunches may wait briefly for the previous
/// process to finish releasing the single-instance lock.
pub fn acquire_startup_lock() -> Option<SingleInstanceGuard> {
    let args: Vec<String> = std::env::args().collect();
    let restart_pos = args.iter().position(|a| a == "--elevated-restart");
    let elevated_restarting = restart_pos.is_some() && super::is_elevated();
    let update_relaunching = args.iter().any(|a| a == "--update-relaunch");
    #[cfg(windows)]
    if elevated_restarting {
        if let Some(pid) = restart_pos
            .and_then(|idx| args.get(idx + 1))
            .and_then(|s| s.parse::<u32>().ok())
        {
            // Best-effort signal; parent may have already closed the handle after exiting
            let _ = super::handoff::signal(pid);
        }
    }
    wait_for_lock(elevated_restarting || update_relaunching)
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
    // Stopping must release the pipe handle immediately so a replacement can rebind.
    stop_single_instance_ipc_server();
    let mut rx2 = spawn_single_instance_ipc_server();
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert!(notify_running_instance(None));
    assert_eq!(rx2.blocking_recv(), Some(None));
    stop_single_instance_ipc_server();
}
