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

    const ELEVATE_TASK_NAME: &str = "Qzyrium - Clash (Blaze) Elevate";
    const LEGACY_ELEVATE_TASK_NAME: &str = "Qzyrium-clash-blazing-elevate";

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

    fn is_sandbox_or_portable() -> bool {
        std::env::args_os().skip(1).any(|a| a == "--portable")
            || std::env::var_os("QZYRIUM_USER_DATA")
                .is_some_and(|v| !v.is_empty())
    }

    /// Normalize a Windows executable path for case-insensitive comparison.
    fn normalized_exe_path(path: &str) -> String {
        path.trim()
            .trim_matches('"')
            .trim_start_matches(r"\\?\")
            .replace('/', "\\")
            .to_ascii_lowercase()
    }

    fn xml_unescape(input: &str) -> String {
        input
            .replace("&quot;", "\"")
            .replace("&apos;", "'")
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&amp;", "&")
    }

    /// Verify that the registered elevation scheduled task points to the exact `current_exe()`.
    fn elevation_task_matches_exe(exe: &std::path::Path) -> bool {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        let Ok(out) = std::process::Command::new(system32_schtasks())
            .args(["/Query", "/TN", ELEVATE_TASK_NAME, "/XML"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        else {
            return false;
        };
        if !out.status.success() {
            return false;
        }
        // schtasks /XML outputs UTF-16LE (with BOM) or UTF-8 depending on locale/codepage.
        let xml = if out.stdout.starts_with(&[0xFF, 0xFE]) && out.stdout.len() >= 2 {
            let units: Vec<u16> = out.stdout[2..]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes(*c))
                .collect();
            String::from_utf16_lossy(&units)
        } else {
            String::from_utf8_lossy(&out.stdout).into_owned()
        };
        let Some(start) = xml.find("<Command>") else {
            return false;
        };
        let rest = &xml[start + "<Command>".len()..];
        let Some(end) = rest.find("</Command>") else {
            return false;
        };
        let task_cmd = xml_unescape(&rest[..end]);
        normalized_exe_path(&task_cmd) == normalized_exe_path(&exe.to_string_lossy())
    }

    struct ComStaGuard(bool);
    impl ComStaGuard {
        fn init() -> Self {
            #[link(name = "ole32")]
            extern "system" {
                fn CoInitializeEx(pv_reserved: *mut core::ffi::c_void, dw_coinit: u32) -> i32;
            }
            const COINIT_APARTMENTTHREADED: u32 = 0x2;
            const COINIT_DISABLE_OLE1DDE: u32 = 0x4;
            let hr = unsafe {
                CoInitializeEx(
                    core::ptr::null_mut(),
                    COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE,
                )
            };
            // S_OK (0) or S_FALSE (1) both require a matching CoUninitialize.
            Self(hr == 0 || hr == 1)
        }
    }
    impl Drop for ComStaGuard {
        fn drop(&mut self) {
            if self.0 {
                #[link(name = "ole32")]
                extern "system" {
                    fn CoUninitialize();
                }
                unsafe {
                    CoUninitialize();
                }
            }
        }
    }

    /// When running elevated (non-portable, non-sandbox), register an on-demand elevated
    /// Task Scheduler helper so subsequent admin restarts can elevate without a UAC prompt.
    pub fn ensure_elevation_task() {
        if !is_elevated() || is_sandbox_or_portable() {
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
        let schtasks = system32_schtasks();
        let _ = std::process::Command::new(&schtasks)
            .args(["/Delete", "/TN", LEGACY_ELEVATE_TASK_NAME, "/F"])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        let _ = std::process::Command::new(schtasks)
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

    fn try_launch_via_task(exe: &std::path::Path) -> bool {
        if is_sandbox_or_portable()
            || std::env::args_os()
                .skip(1)
                .any(|a| a == "--silent" || a == "-s")
        {
            return false;
        }
        if !elevation_task_matches_exe(exe) {
            return false;
        }
        unsafe {
            let Ok(ev) = CreateEventW(None, true, false, &task_event_name()) else {
                return false;
            };
            let ready = OwnedHandle::from_raw_handle(ev.0);
            let _ = ResetEvent(HANDLE(ready.as_raw_handle()));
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
            WaitForSingleObject(HANDLE(ready.as_raw_handle()), 8000) == WAIT_OBJECT_0
        }
    }

    pub fn launch() -> Result<()> {
        let exe = std::env::current_exe()?;
        if try_launch_via_task(&exe) {
            return Ok(());
        }
        let _com = ComStaGuard::init();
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
            let _ = ResetEvent(HANDLE(ready.as_raw_handle()));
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
            if status == WAIT_OBJECT_0 {
                if is_portable {
                    *PORTABLE_CHILD.lock().unwrap_or_else(|e| e.into_inner()) = Some(child);
                }
                return Ok(());
            }
            if status.0 == WAIT_OBJECT_0.0 + 1 {
                let mut exit_code = 0u32;
                let _ = GetExitCodeProcess(info.hProcess, &mut exit_code);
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
        for scheme in ["clash", "clash-meta", "clashmeta", "qzyrium", "mihomo"] {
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
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;

    #[cfg(not(test))]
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
        fn LocalFree(h_mem: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
    }

    #[link(name = "advapi32")]
    extern "system" {
        fn ConvertSidToStringSidW(
            sid: *mut core::ffi::c_void,
            string_sid: *mut *mut u16,
        ) -> i32;
        fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
            string_sd: *const u16,
            string_sd_revision: u32,
            security_descriptor: *mut *mut core::ffi::c_void,
            security_descriptor_size: *mut u32,
        ) -> i32;
    }

    #[repr(C)]
    struct SecurityAttributes {
        n_length: u32,
        lp_security_descriptor: *mut core::ffi::c_void,
        b_inherit_handle: i32,
    }

    /// Returns the current process token user SID string (e.g. `S-1-5-21-...`).
    fn current_user_sid_string() -> Option<String> {
        use windows::Win32::Foundation::{CloseHandle as WinCloseHandle, HANDLE};
        use windows::Win32::Security::{
            GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER,
        };
        use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
        unsafe {
            let mut token = HANDLE::default();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
                return None;
            }
            let mut len = 0u32;
            let _ = GetTokenInformation(token, TokenUser, None, 0, &mut len);
            if len == 0 {
                let _ = WinCloseHandle(token);
                return None;
            }
            let mut buf = vec![0u8; len as usize];
            let ok = GetTokenInformation(
                token,
                TokenUser,
                Some(buf.as_mut_ptr() as *mut _),
                len,
                &mut len,
            )
            .is_ok();
            let _ = WinCloseHandle(token);
            if !ok {
                return None;
            }
            let user = &*(buf.as_ptr() as *const TOKEN_USER);
            let mut wide_ptr: *mut u16 = core::ptr::null_mut();
            if ConvertSidToStringSidW(user.User.Sid.0, &mut wide_ptr) == 0 || wide_ptr.is_null() {
                return None;
            }
            let mut n = 0usize;
            while *wide_ptr.add(n) != 0 {
                n += 1;
            }
            let sid = String::from_utf16_lossy(core::slice::from_raw_parts(wide_ptr, n));
            LocalFree(wide_ptr as *mut core::ffi::c_void);
            Some(sid)
        }
    }

    struct PipeSecurityDescriptor(*mut core::ffi::c_void);
    impl PipeSecurityDescriptor {
        /// Build a security descriptor granting the current user's medium-integrity processes
        /// write access to an elevated instance's IPC pipe (so shortcuts & `clash://` links
        /// still reach the app while running as Administrator for TUN mode).
        fn for_current_user() -> Option<Self> {
            let sid = current_user_sid_string()?;
            // SYSTEM + Built-in Admins full access; current user read/write; Medium integrity label
            let sddl = format!("D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGW;;;{sid})S:(ML;;NW;;;ME)");
            let wide: Vec<u16> = OsStr::new(&sddl).encode_wide().chain(Some(0)).collect();
            let mut sd: *mut core::ffi::c_void = core::ptr::null_mut();
            const SDDL_REVISION_1: u32 = 1;
            let ok = unsafe {
                ConvertStringSecurityDescriptorToSecurityDescriptorW(
                    wide.as_ptr(),
                    SDDL_REVISION_1,
                    &mut sd,
                    core::ptr::null_mut(),
                ) != 0
            };
            if ok && !sd.is_null() {
                Some(Self(sd))
            } else {
                None
            }
        }
    }
    impl Drop for PipeSecurityDescriptor {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    LocalFree(self.0);
                }
            }
        }
    }

    fn wide_pipe_name() -> Vec<u16> {
        #[cfg(not(test))]
        let name = PIPE_NAME;
        #[cfg(test)]
        let test_name = format!(r"\\.\pipe\QzyriumVPNRustIPCTest{}", std::process::id());
        #[cfg(test)]
        let name = test_name.as_str();
        OsStr::new(name).encode_wide().chain(Some(0)).collect()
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
            let sd = PipeSecurityDescriptor::for_current_user();
            let mut sa = sd.as_ref().map(|d| SecurityAttributes {
                n_length: core::mem::size_of::<SecurityAttributes>() as u32,
                lp_security_descriptor: d.0,
                b_inherit_handle: 0,
            });
            loop {
                let sa_ptr = sa
                    .as_mut()
                    .map(|s| s as *mut SecurityAttributes as *mut core::ffi::c_void)
                    .unwrap_or(core::ptr::null_mut());
                let h = unsafe {
                    CreateNamedPipeW(
                        name.as_ptr(),
                        PIPE_ACCESS_INBOUND,
                        PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                        PIPE_UNLIMITED_INSTANCES,
                        0,
                        4096,
                        0,
                        sa_ptr,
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

#[cfg(all(test, windows))]
#[test]
fn ipc_pipe_security_descriptor_builds_and_roundtrips() {
    let mut rx = spawn_single_instance_ipc_server();
    // Give listener thread a moment to call CreateNamedPipeW
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert!(notify_running_instance(Some("clash://install-config?url=https://example.com")));
    let msg = rx.blocking_recv().expect("IPC server must receive message");
    assert_eq!(msg.as_deref(), Some("clash://install-config?url=https://example.com"));
}
