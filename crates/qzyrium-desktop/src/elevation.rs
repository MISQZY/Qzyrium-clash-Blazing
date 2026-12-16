use anyhow::{bail, Result};

/// Returns true if the current process is running with Administrator / elevated privileges.
pub fn is_elevated() -> bool {
    #[cfg(windows)]
    unsafe {
        use std::mem::size_of;
        use windows::Win32::Foundation::{CloseHandle, HANDLE};
        use windows::Win32::Security::{
            GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
        };
        use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION::default();
        let mut ret_len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut elevation as *mut _ as *mut _),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        )
        .is_ok();
        let _ = CloseHandle(token);
        ok && elevation.TokenIsElevated != 0
    }
    #[cfg(not(windows))]
    {
        unsafe { libc::geteuid() == 0 }
    }
}

#[cfg(windows)]
mod handoff {
    use super::*;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::sync::Mutex;
    use windows::core::{w, HSTRING, PCWSTR};
    use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
    use windows::Win32::System::Threading::*;
    use windows::Win32::UI::Shell::{
        ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
    };
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    static PORTABLE_CHILD: Mutex<Option<OwnedHandle>> = Mutex::new(None);

    fn event_name(pid: u32) -> HSTRING {
        HSTRING::from(format!("Local\\QzyriumElevatedReady-{pid}"))
    }

    fn task_event_name() -> HSTRING {
        HSTRING::from("Local\\QzyriumElevatedReady-Task")
    }

    const ELEVATE_TASK_NAME: &str = "Qzyrium-clash-blazing-elevate";

    fn system32_schtasks() -> std::path::PathBuf {
        let root = std::env::var_os("SystemRoot")
            .or_else(|| std::env::var_os("WINDIR"))
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Windows"));
        root.join("System32").join("schtasks.exe")
    }

    fn xml_escape(input: &str) -> String {
        input
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
            .replace('\'', "&apos;")
    }

    /// When running elevated (non-portable), register an on-demand elevated Task Scheduler
    /// helper so subsequent admin restarts can elevate without a UAC prompt.
    pub fn ensure_elevation_task() {
        if !is_elevated() || std::env::args_os().skip(1).any(|a| a == "--portable") {
            return;
        }
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        let exe_str = exe.to_string_lossy().to_string();
        let task_xml = format!(
            r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <Principals>
    <Principal id="Author">
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>Parallel</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>true</AllowHardTerminate>
    <StartWhenAvailable>false</StartWhenAvailable>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <Hidden>true</Hidden>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>7</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{}</Command>
      <Arguments>--elevated-restart 0</Arguments>
    </Exec>
  </Actions>
</Task>"#,
            xml_escape(&exe_str)
        );
        let Ok(mut tmp) = tempfile::Builder::new().suffix(".xml").tempfile() else {
            return;
        };
        use std::io::Write;
        let mut utf16 = Vec::with_capacity(2 + task_xml.len() * 2);
        utf16.extend_from_slice(&[0xFF, 0xFE]);
        for unit in task_xml.encode_utf16() {
            utf16.extend_from_slice(&unit.to_le_bytes());
        }
        if tmp.write_all(&utf16).is_err() || tmp.flush().is_err() {
            return;
        }
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        let _ = std::process::Command::new(system32_schtasks())
            .args([
                "/Create",
                "/TN",
                ELEVATE_TASK_NAME,
                "/XML",
                &tmp.path().to_string_lossy(),
                "/F",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
    }

    fn try_launch_via_task() -> bool {
        if std::env::args_os().skip(1).any(|a| a == "--portable") {
            return false;
        }
        unsafe {
            let Ok(ev) = CreateEventW(None, true, false, &task_event_name()) else {
                return false;
            };
            let ready = OwnedHandle::from_raw_handle(ev.0);
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x08000000;
            let Ok(out) = std::process::Command::new(system32_schtasks())
                .args(["/Run", "/TN", ELEVATE_TASK_NAME])
                .creation_flags(CREATE_NO_WINDOW)
                .output()
            else {
                return false;
            };
            if !out.status.success() {
                return false;
            }
            WaitForSingleObject(HANDLE(ready.as_raw_handle()), 5000) == WAIT_OBJECT_0
        }
    }

    pub fn launch() -> Result<()> {
        if try_launch_via_task() {
            return Ok(());
        }
        let exe = std::env::current_exe()?;
        let file = HSTRING::from(exe.as_os_str());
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
        let args = HSTRING::from(param_parts.join(" "));
        let mut info = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
            lpVerb: w!("runas"),
            lpFile: PCWSTR(file.as_ptr()),
            lpParameters: PCWSTR(args.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        unsafe {
            let ready =
                OwnedHandle::from_raw_handle(CreateEventW(None, true, false, &event_name(pid))?.0);
            ShellExecuteExW(&mut info)?;
            if info.hProcess.is_invalid() {
                bail!("Windows did not return a replacement process");
            }
            let child = OwnedHandle::from_raw_handle(info.hProcess.0);
            // Do not quit on cancellation, a failed launch, or an early child exit.
            let status = WaitForMultipleObjects(
                &[HANDLE(ready.as_raw_handle()), info.hProcess],
                false,
                15000,
            );
            if status != WAIT_OBJECT_0 {
                bail!(
                    "Elevated application did not confirm startup ({})",
                    status.0
                );
            }
            if is_portable {
                *PORTABLE_CHILD.lock().unwrap_or_else(|e| e.into_inner()) = Some(child);
            }
        }
        Ok(())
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
/// so browser deep links open Qzyrium directly.
pub fn register_uri_schemes() {
    #[cfg(windows)]
    {
        use winreg::enums::*;
        use winreg::RegKey;

        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        let exe_str = exe.to_string_lossy().to_string();
        let command = format!("\"{}\" \"%1\"", exe_str);
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        for scheme in ["clash", "clash-meta", "clashmeta", "qzyrium", "mihomo"] {
            let base = format!(r"Software\Classes\{}", scheme);
            let Ok((scheme_key, _)) = hkcu.create_subkey(&base) else {
                continue;
            };
            let _ = scheme_key.set_value("", &format!("URL:Qzyrium {} Protocol", scheme));
            let _ = scheme_key.set_value("URL Protocol", &"");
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
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;

    const PIPE_NAME: &str = r"\\.\pipe\QzyriumVPNRustIPC";
    const PIPE_ACCESS_INBOUND: u32 = 0x0000_0001;
    const PIPE_TYPE_BYTE: u32 = 0x0000_0000;
    const PIPE_READMODE_BYTE: u32 = 0x0000_0000;
    const PIPE_WAIT: u32 = 0x0000_0000;
    const PIPE_UNLIMITED_INSTANCES: u32 = 255;
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const OPEN_EXISTING: u32 = 3;
    const INVALID_HANDLE_VALUE: isize = -1;
    const ERROR_PIPE_CONNECTED: u32 = 535;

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
            lp_security_attributes: *mut core::ffi::c_void,
        ) -> isize;
        fn ConnectNamedPipe(h_named_pipe: isize, lp_overlapped: *mut core::ffi::c_void) -> i32;
        fn DisconnectNamedPipe(h_named_pipe: isize) -> i32;
        fn CreateFileW(
            lp_file_name: *const u16,
            dw_desired_access: u32,
            dw_share_mode: u32,
            lp_security_attributes: *mut core::ffi::c_void,
            dw_creation_disposition: u32,
            dw_flags_and_attributes: u32,
            h_template_file: isize,
        ) -> isize;
        fn ReadFile(
            h_file: isize,
            lp_buffer: *mut u8,
            n_number_of_bytes_to_read: u32,
            lp_number_of_bytes_read: *mut u32,
            lp_overlapped: *mut core::ffi::c_void,
        ) -> i32;
        fn WriteFile(
            h_file: isize,
            lp_buffer: *const u8,
            n_number_of_bytes_to_write: u32,
            lp_number_of_bytes_written: *mut u32,
            lp_overlapped: *mut core::ffi::c_void,
        ) -> i32;
        fn CloseHandle(h_object: isize) -> i32;
        fn GetLastError() -> u32;
    }

    fn wide_pipe_name() -> Vec<u16> {
        OsStr::new(PIPE_NAME).encode_wide().chain(Some(0)).collect()
    }

    pub fn notify(deep_link: Option<&str>) -> bool {
        let name = wide_pipe_name();
        let payload = match deep_link {
            Some(url) => format!("URL:{}\n", url),
            None => "ACTIVATE\n".to_string(),
        };
        let bytes = payload.as_bytes();
        unsafe {
            let h = CreateFileW(
                name.as_ptr(),
                GENERIC_WRITE,
                0,
                core::ptr::null_mut(),
                OPEN_EXISTING,
                0,
                0,
            );
            if h == INVALID_HANDLE_VALUE || h == 0 {
                return false;
            }
            let mut written = 0u32;
            let ok = WriteFile(
                h,
                bytes.as_ptr(),
                bytes.len() as u32,
                &mut written,
                core::ptr::null_mut(),
            ) != 0;
            CloseHandle(h);
            ok
        }
    }

    pub fn spawn_server() -> tokio::sync::mpsc::UnboundedReceiver<Option<String>> {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        std::thread::spawn(move || {
            let name = wide_pipe_name();
            loop {
                let h = unsafe {
                    CreateNamedPipeW(
                        name.as_ptr(),
                        PIPE_ACCESS_INBOUND,
                        PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                        PIPE_UNLIMITED_INSTANCES,
                        0,
                        4096,
                        0,
                        core::ptr::null_mut(),
                    )
                };
                if h == INVALID_HANDLE_VALUE || h == 0 {
                    std::thread::sleep(std::time::Duration::from_millis(250));
                    continue;
                }
                let connected = unsafe {
                    ConnectNamedPipe(h, core::ptr::null_mut()) != 0
                        || GetLastError() == ERROR_PIPE_CONNECTED
                };
                if connected {
                    let mut buf = [0u8; 4096];
                    let mut read = 0u32;
                    let ok = unsafe {
                        ReadFile(
                            h,
                            buf.as_mut_ptr(),
                            buf.len() as u32,
                            &mut read,
                            core::ptr::null_mut(),
                        ) != 0
                    };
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
                                CloseHandle(h);
                            }
                            break;
                        }
                    }
                }
                unsafe {
                    DisconnectNamedPipe(h);
                    CloseHandle(h);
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
        std::env::temp_dir().join("qzyrium-clash-blazing.ipc.sock")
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
            for stream in listener.incoming().flatten() {
                let mut stream = stream;
                let mut buf = String::new();
                if stream.read_to_string(&mut buf).is_ok() {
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
