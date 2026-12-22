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
        CreateFileW, WriteFile, FILE_FLAGS_AND_ATTRIBUTES, FILE_FLAG_FIRST_PIPE_INSTANCE,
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
    const FILE_FLAG_OVERLAPPED_RAW: u32 = 0x4000_0000;
    const ERROR_IO_PENDING_RAW: u32 = 997;
    const WAIT_OBJECT_0_RAW: u32 = 0;

    #[repr(C)]
    struct RawOverlapped {
        internal: usize,
        internal_high: usize,
        offset: u32,
        offset_high: u32,
        h_event: HANDLE,
    }

    // `Win32_System_Pipes` / `Win32_System_IO` are not enabled in qzyrium-desktop/Cargo.toml (`--locked`).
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
        fn ConnectNamedPipe(h_named_pipe: HANDLE, lp_overlapped: *mut RawOverlapped) -> i32;
        fn DisconnectNamedPipe(h_named_pipe: HANDLE) -> i32;
        fn CreateEventW(
            lp_event_attributes: *const SECURITY_ATTRIBUTES,
            b_manual_reset: i32,
            b_initial_state: i32,
            lp_name: *const u16,
        ) -> HANDLE;
        fn WaitForSingleObject(h_handle: HANDLE, dw_milliseconds: u32) -> u32;
        fn CancelIoEx(h_file: HANDLE, lp_overlapped: *mut RawOverlapped) -> i32;
        fn GetOverlappedResult(
            h_file: HANDLE,
            lp_overlapped: *mut RawOverlapped,
            lp_number_of_bytes_transferred: *mut u32,
            b_wait: i32,
        ) -> i32;
        #[link_name = "ReadFile"]
        fn read_file_overlapped(
            h_file: HANDLE,
            lp_buffer: *mut u8,
            n_number_of_bytes_to_read: u32,
            lp_number_of_bytes_read: *mut u32,
            lp_overlapped: *mut RawOverlapped,
        ) -> i32;
    }

    const ERROR_PIPE_LISTENING_RAW: u32 = 536;
    const WAIT_TIMEOUT_RAW: u32 = 258;

    unsafe fn connect_pipe_overlapped(
        h: HANDLE,
        stop_flag: &AtomicBool,
        tx: &tokio::sync::mpsc::UnboundedSender<Option<String>>,
    ) -> bool {
        let ev = CreateEventW(core::ptr::null(), 1, 0, core::ptr::null());
        if ev.is_invalid() {
            return false;
        }
        let mut ov = RawOverlapped {
            internal: 0,
            internal_high: 0,
            offset: 0,
            offset_high: 0,
            h_event: ev,
        };
        let connected = if ConnectNamedPipe(h, &mut ov) != 0 {
            true
        } else {
            match GetLastError() {
                e if e == ERROR_PIPE_CONNECTED => true,
                e if e.0 == ERROR_IO_PENDING_RAW => loop {
                    if tx.is_closed() || stop_flag.load(Ordering::SeqCst) {
                        CancelIoEx(h, &mut ov);
                        let mut transferred = 0u32;
                        let _ = GetOverlappedResult(h, &mut ov, &mut transferred, 1);
                        break false;
                    }
                    match WaitForSingleObject(ev, 250) {
                        WAIT_OBJECT_0_RAW => {
                            let mut transferred = 0u32;
                            break GetOverlappedResult(h, &mut ov, &mut transferred, 0) != 0;
                        }
                        WAIT_TIMEOUT_RAW => continue,
                        _ => {
                            CancelIoEx(h, &mut ov);
                            let mut transferred = 0u32;
                            let _ = GetOverlappedResult(h, &mut ov, &mut transferred, 1);
                            break false;
                        }
                    }
                },
                e if e.0 == ERROR_PIPE_LISTENING_RAW => false,
                _ => false,
            }
        };
        let _ = CloseHandle(ev);
        connected
    }

    /// Perform an overlapped read with a bounded timeout so a silent local client
    /// holding the pipe handle open cannot permanently wedge the single-instance thread.
    unsafe fn read_pipe_with_timeout(h: HANDLE, buf: &mut [u8], timeout_ms: u32) -> Option<usize> {
        let ev = CreateEventW(core::ptr::null(), 1, 0, core::ptr::null());
        if ev.is_invalid() {
            return None;
        }
        let mut ov = RawOverlapped {
            internal: 0,
            internal_high: 0,
            offset: 0,
            offset_high: 0,
            h_event: ev,
        };
        let mut read = 0u32;
        let ok = read_file_overlapped(
            h,
            buf.as_mut_ptr(),
            buf.len() as u32,
            &mut read,
            &mut ov,
        );
        let result = if ok != 0 {
            Some(read as usize)
        } else if GetLastError().0 == ERROR_IO_PENDING_RAW {
            if WaitForSingleObject(ev, timeout_ms) == WAIT_OBJECT_0_RAW {
                let mut transferred = 0u32;
                if GetOverlappedResult(h, &mut ov, &mut transferred, 0) != 0 {
                    Some(transferred as usize)
                } else {
                    None
                }
            } else {
                CancelIoEx(h, &mut ov);
                let mut transferred = 0u32;
                let _ = GetOverlappedResult(h, &mut ov, &mut transferred, 1);
                None
            }
        } else {
            None
        };
        let _ = CloseHandle(ev);
        result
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
        let sddl = format!("D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGW;;;{sid})S:(ML;;NW;;;ME)");
        OwnedSecurityDescriptor::from_sddl(&sddl).ok()
    }

    fn pipe_name() -> Option<HSTRING> {
        #[cfg(not(test))]
        let scoped = {
            let sid = current_user_sid_string()?;
            format!(r"{}-{}", PIPE_NAME, sid)
        };
        #[cfg(test)]
        let scoped = format!(r"\\.\pipe\QzyriumVPNRustIPCTest{}", std::process::id());
        Some(HSTRING::from(scoped))
    }

    pub fn notify(deep_link: Option<&str>) -> bool {
        let Some(name) = pipe_name() else {
            return false;
        };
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
        let Some(name) = pipe_name() else {
            return;
        };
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
            let Some(name) = pipe_name() else {
                tracing::error!(
                    "Failed to resolve user SID for single-instance IPC pipe; refusing unscoped pipe name"
                );
                return;
            };
            let sd = pipe_security_descriptor_for_current_user();
            let Some(ref sd_owned) = sd else {
                tracing::error!(
                    "Failed to build user-scoped security descriptor for single-instance IPC pipe; refusing to start with default ACL"
                );
                return;
            };
            let sa = sd_owned.security_attributes();
            let mut first = true;
            loop {
                if tx.is_closed() || stop_t.load(Ordering::SeqCst) {
                    break;
                }
                let sa_ptr = &sa as *const SECURITY_ATTRIBUTES;
                let open_mode = if first {
                    (PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE).0
                        | FILE_FLAG_OVERLAPPED_RAW
                } else {
                    PIPE_ACCESS_INBOUND.0 | FILE_FLAG_OVERLAPPED_RAW
                };
                let h = unsafe {
                    CreateNamedPipeW(
                        name.as_ptr(),
                        open_mode,
                        PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                        1,
                        0,
                        16384,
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
                let connected = unsafe { connect_pipe_overlapped(h, &stop_t, &tx) };
                if tx.is_closed() || stop_t.load(Ordering::SeqCst) {
                    unsafe {
                        DisconnectNamedPipe(h);
                        let _ = CloseHandle(h);
                    }
                    break;
                }
                if connected {
                    let mut buf = [0u8; 16384];
                    if let Some(read) = unsafe { read_pipe_with_timeout(h, &mut buf, 2000) } {
                        if read > 0 {
                            let msg = String::from_utf8_lossy(&buf[..read])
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
fn verify_private_unix_dir(dir: &std::path::Path, allow_tighten: bool) -> bool {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let meta = match std::fs::symlink_metadata(dir) {
        Ok(m) => m,
        Err(_) => return false,
    };
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return false;
    }
    let euid = unsafe { libc::geteuid() };
    if meta.uid() != euid {
        return false;
    }
    let mode = meta.permissions().mode() & 0o777;
    if mode != 0o700 {
        if !allow_tighten {
            return false;
        }
        if std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).is_err() {
            return false;
        }
        let recheck = match std::fs::symlink_metadata(dir) {
            Ok(m) => m,
            Err(_) => return false,
        };
        if recheck.file_type().is_symlink()
            || !recheck.is_dir()
            || recheck.uid() != euid
            || (recheck.permissions().mode() & 0o777) != 0o700
        {
            return false;
        }
    }
    true
}

#[cfg(not(windows))]
fn user_runtime_dir() -> Option<std::path::PathBuf> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    let (dir, is_tmp_fallback) = match std::env::var_os("XDG_RUNTIME_DIR")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
        .map(|p| p.join(crate::DATA_DIR_SLUG))
        .or_else(|| {
            std::env::var_os("HOME")
                .map(std::path::PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|h| h.join(".cache").join(crate::DATA_DIR_SLUG))
        }) {
        Some(p) => (p, false),
        None => (
            std::env::temp_dir().join(format!("{}-{}", crate::DATA_DIR_SLUG, unsafe {
                libc::geteuid()
            })),
            true,
        ),
    };

    if is_tmp_fallback {
        let existed = std::fs::symlink_metadata(&dir).is_ok();
        if !existed {
            let mut builder = std::fs::DirBuilder::new();
            builder.mode(0o700);
            if builder.create(&dir).is_err() {
                return None;
            }
            let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
        }
        if !verify_private_unix_dir(&dir, false) {
            tracing::error!(
                "Refusing to use insecure single-instance runtime directory: {}",
                dir.display()
            );
            return None;
        }
    } else {
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true).mode(0o700);
        if builder.create(&dir).is_err() {
            return None;
        }
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
        if !verify_private_unix_dir(&dir, true) {
            tracing::error!(
                "Refusing to use insecure single-instance runtime directory: {}",
                dir.display()
            );
            return None;
        }
    }
    Some(dir)
}

#[cfg(not(windows))]
mod ipc {
    use std::io::{Read, Write};
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    struct ServerControl {
        stop: Arc<AtomicBool>,
        finished: Arc<AtomicBool>,
        path: PathBuf,
        handle: Option<std::thread::JoinHandle<()>>,
    }

    static SERVER_CONTROL: Mutex<Option<ServerControl>> = Mutex::new(None);

    struct FinishGuard(Arc<AtomicBool>);
    impl Drop for FinishGuard {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }

    fn sock_path() -> Option<PathBuf> {
        Some(super::user_runtime_dir()?.join("ipc.sock"))
    }

    pub fn notify(deep_link: Option<&str>) -> bool {
        let Some(path) = sock_path() else {
            return false;
        };
        let Ok(mut stream) = UnixStream::connect(path) else {
            return false;
        };
        let payload = match deep_link {
            Some(url) => format!("URL:{}\n", url),
            None => "ACTIVATE\n".to_string(),
        };
        stream.write_all(payload.as_bytes()).is_ok()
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
        for _ in 0..25 {
            if ctrl.finished.load(Ordering::SeqCst) {
                break;
            }
            let _ = UnixStream::connect(&ctrl.path);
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
        let _ = std::fs::remove_file(&ctrl.path);
    }

    pub fn spawn_server() -> tokio::sync::mpsc::UnboundedReceiver<Option<String>> {
        stop_server();
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let Some(path) = sock_path() else {
            return rx;
        };
        let stop = Arc::new(AtomicBool::new(false));
        let finished = Arc::new(AtomicBool::new(false));
        let stop_t = stop.clone();
        let finished_t = finished.clone();
        let path_t = path.clone();
        let handle = std::thread::spawn(move || {
            let _finish_guard = FinishGuard(finished_t);
            let _ = std::fs::remove_file(&path_t);
            let Ok(listener) = UnixListener::bind(&path_t) else {
                return;
            };
            if let Err(e) = std::fs::set_permissions(&path_t, std::fs::Permissions::from_mode(0o600))
            {
                tracing::error!("Failed to set IPC socket permissions to 0o600: {e}");
                let _ = std::fs::remove_file(&path_t);
                return;
            }
            for mut stream in listener.incoming().flatten() {
                if tx.is_closed() || stop_t.load(Ordering::SeqCst) {
                    break;
                }
                let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(2)));
                let mut buf = String::new();
                if Read::by_ref(&mut stream)
                    .take(16 * 1024)
                    .read_to_string(&mut buf)
                    .is_ok()
                {
                    if tx.is_closed() || stop_t.load(Ordering::SeqCst) {
                        break;
                    }
                    let msg = buf.trim();
                    if msg.is_empty() {
                        continue;
                    }
                    let event = msg
                        .strip_prefix("URL:")
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty());
                    if tx.send(event).is_err() {
                        break;
                    }
                }
            }
            let _ = std::fs::remove_file(&path_t);
        });
        *SERVER_CONTROL.lock().unwrap_or_else(|e| e.into_inner()) = Some(ServerControl {
            stop,
            finished,
            path,
            handle: Some(handle),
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
        let scoped_name = match qzyrium_service::security::current_user_sid_string() {
            Ok(sid) => windows::core::HSTRING::from(format!(
                "Local\\QzyriumVPNRustSingleInstance-{sid}"
            )),
            Err(_) => windows::core::HSTRING::from("Local\\QzyriumVPNRustSingleInstance"),
        };
        #[cfg(not(test))]
        let name = windows::core::PCWSTR(scoped_name.as_ptr());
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
        let lock_dir = user_runtime_dir()?;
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
            let token = args
                .iter()
                .position(|a| a == "--elevated-ready-token")
                .and_then(|idx| args.get(idx + 1))
                .map(String::as_str);
            // Best-effort signal; parent may have already closed the handle after exiting
            let _ = super::handoff::signal(pid, token);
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
    fn notify_with_retry(deep_link: Option<&str>) -> bool {
        for _ in 0..50 {
            if notify_running_instance(deep_link) {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        false
    }

    let mut rx = spawn_single_instance_ipc_server();
    assert!(notify_with_retry(Some(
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
    assert!(notify_with_retry(None));
    assert_eq!(rx2.blocking_recv(), Some(None));
    stop_single_instance_ipc_server();
}

#[cfg(all(test, unix))]
#[test]
fn unix_runtime_dir_and_ipc_socket_security() {
    use std::os::unix::fs::PermissionsExt;

    let tmp = tempfile::tempdir().unwrap();
    let secure_dir = tmp.path().join("secure");
    std::fs::create_dir(&secure_dir).unwrap();
    std::fs::set_permissions(&secure_dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(verify_private_unix_dir(&secure_dir, false));

    let loose_dir = tmp.path().join("loose");
    std::fs::create_dir(&loose_dir).unwrap();
    std::fs::set_permissions(&loose_dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(!verify_private_unix_dir(&loose_dir, false));

    let link_path = tmp.path().join("link");
    std::os::unix::fs::symlink(&secure_dir, &link_path).unwrap();
    assert!(!verify_private_unix_dir(&link_path, true));

    let mut rx = spawn_single_instance_ipc_server();
    std::thread::sleep(std::time::Duration::from_millis(100));
    if let Some(dir) = user_runtime_dir() {
        let sock = dir.join("ipc.sock");
        if sock.exists() {
            let mode = std::fs::metadata(&sock).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
            assert!(notify_running_instance(Some("clash://install-config?url=https://example.com")));
            assert_eq!(
                rx.blocking_recv().flatten().as_deref(),
                Some("clash://install-config?url=https://example.com")
            );
            stop_single_instance_ipc_server();
            assert!(!sock.exists());
        }
    }
}
