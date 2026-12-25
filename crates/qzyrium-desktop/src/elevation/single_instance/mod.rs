#[cfg(windows)]
mod win_ipc;
#[cfg(windows)]
use win_ipc as ipc;

#[cfg(not(windows))]
mod unix_ipc;
#[cfg(not(windows))]
use unix_ipc as ipc;
#[cfg(not(windows))]
use unix_ipc::user_runtime_dir;
#[cfg(all(test, unix))]
use unix_ipc::verify_private_unix_dir;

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
            Ok(sid) => {
                windows::core::HSTRING::from(format!("Local\\QzyriumVPNRustSingleInstance-{sid}"))
            }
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
            assert!(notify_running_instance(Some(
                "clash://install-config?url=https://example.com"
            )));
            assert_eq!(
                rx.blocking_recv().flatten().as_deref(),
                Some("clash://install-config?url=https://example.com")
            );
            stop_single_instance_ipc_server();
            assert!(!sock.exists());
        }
    }
}
