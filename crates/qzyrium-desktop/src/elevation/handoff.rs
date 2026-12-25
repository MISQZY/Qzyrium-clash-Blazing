#[cfg(windows)]
mod imp {
    use super::super::is_elevated;
    use anyhow::{bail, Result};
    use qzyrium_core::process::quote_windows_arg;
    use qzyrium_service::security::spawn_elevated_process;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::sync::Mutex;
    use windows::core::HSTRING;
    use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
    use windows::Win32::System::Threading::*;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    static PORTABLE_CHILD: Mutex<Option<OwnedHandle>> = Mutex::new(None);

    fn generate_ready_token() -> String {
        #[link(name = "bcrypt")]
        extern "system" {
            fn BCryptGenRandom(
                h_algorithm: *mut core::ffi::c_void,
                pb_buffer: *mut u8,
                cb_buffer: u32,
                dw_flags: u32,
            ) -> i32;
        }
        const BCRYPT_USE_SYSTEM_PREFERRED_RNG: u32 = 0x0000_0002;
        let mut buf = [0u8; 16];
        let status = unsafe {
            BCryptGenRandom(
                core::ptr::null_mut(),
                buf.as_mut_ptr(),
                buf.len() as u32,
                BCRYPT_USE_SYSTEM_PREFERRED_RNG,
            )
        };
        if status != 0 {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            buf.copy_from_slice(&nanos.to_le_bytes());
        }
        let mut hex = String::with_capacity(32);
        for b in buf {
            use std::fmt::Write;
            let _ = write!(&mut hex, "{b:02x}");
        }
        hex
    }

    fn event_name(pid: u32, token: Option<&str>) -> HSTRING {
        match token.filter(|t| !t.is_empty() && t.bytes().all(|b| b.is_ascii_hexdigit())) {
            Some(tok) => HSTRING::from(format!("Local\\QzyriumElevatedReady-{pid}-{tok}")),
            None => HSTRING::from(format!("Local\\QzyriumElevatedReady-{pid}")),
        }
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

    pub fn launch(silent: bool) -> Result<()> {
        let exe = std::env::current_exe()?;
        let pid = std::process::id();
        let token = generate_ready_token();
        let mut param_parts = vec![
            format!("--elevated-restart {pid}"),
            format!("--elevated-ready-token {token}"),
        ];
        let raw_args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
        let is_portable = raw_args.iter().any(|a| a == "--portable");
        if is_portable {
            param_parts.push("--portable".to_string());
        }
        if let Some(pos) = raw_args.iter().position(|a| a == "--portable-exe") {
            if let Some(path_arg) = raw_args.get(pos + 1) {
                let p = path_arg.to_string_lossy();
                if !p.is_empty() {
                    param_parts.push(format!("--portable-exe {}", quote_windows_arg(&p)));
                }
            }
        }
        if silent {
            param_parts.push("--silent".to_string());
        }
        let args = param_parts.join(" ");
        unsafe {
            let ready = OwnedHandle::from_raw_handle(
                CreateEventW(None, true, false, &event_name(pid, Some(&token)))?.0,
            );
            let _ = ResetEvent(HANDLE(ready.as_raw_handle()));
            let child = spawn_elevated_process(&exe, &args, SW_SHOWNORMAL.0)?;
            let child_handle = HANDLE(child.as_raw_handle());
            // Do not quit on cancellation, a failed launch, or an early child exit.
            let status = WaitForMultipleObjects(
                &[HANDLE(ready.as_raw_handle()), child_handle],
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

    pub fn signal(pid: u32, token: Option<&str>) -> Result<()> {
        unsafe {
            let name = if pid == 0 {
                task_event_name()
            } else {
                event_name(pid, token)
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
        const TOK_KEY: &str = "QZYRIUM_TEST_PARENT_TOK";
        if let Ok(parent) = std::env::var(KEY) {
            let tok = std::env::var(TOK_KEY).ok();
            signal(parent.parse().unwrap(), tok.as_deref()).unwrap();
            return;
        }
        let pid = std::process::id();
        let tok = generate_ready_token();
        let ready = unsafe {
            OwnedHandle::from_raw_handle(
                CreateEventW(None, true, false, &event_name(pid, Some(&tok)))
                    .unwrap()
                    .0,
            )
        };
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .env(KEY, pid.to_string())
            .env(TOK_KEY, &tok)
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
pub use imp::{ensure_elevation_task, wait_for_portable_child};
#[cfg(windows)]
pub fn restart_as_admin() -> anyhow::Result<()> {
    imp::launch(false)
}

#[cfg(not(windows))]
pub fn ensure_elevation_task() {}

#[cfg(not(windows))]
pub fn restart_as_admin() -> anyhow::Result<()> {
    anyhow::bail!("Restart as administrator is only supported on Windows")
}

/// Returns `true` when a libcap operator/flags suffix (e.g. `=ep`, `+ep`, `=pe`, `+eip`)
/// results in both effective (`e`) and permitted (`p`) bits set.
fn clause_grants_ep(flags_expr: &str) -> bool {
    let mut effective = false;
    let mut permitted = false;
    let mut op: Option<char> = None;
    let mut saw_flag = false;

    for ch in flags_expr.chars() {
        match ch {
            '=' | '+' | '-' => {
                if ch == '=' {
                    effective = false;
                    permitted = false;
                }
                op = Some(ch);
            }
            'e' | 'E' => {
                saw_flag = true;
                match op {
                    Some('=' | '+') => effective = true,
                    Some('-') => effective = false,
                    _ => return false,
                }
            }
            'p' | 'P' => {
                saw_flag = true;
                match op {
                    Some('=' | '+') => permitted = true,
                    Some('-') => permitted = false,
                    _ => return false,
                }
            }
            'i' | 'I' => {
                saw_flag = true;
                if op.is_none() {
                    return false;
                }
            }
            _ => return false,
        }
    }

    saw_flag && effective && permitted
}

/// Returns `true` when `getcap` output shows both `cap_net_admin` and `cap_net_bind_service`
/// with effective + permitted (`=ep` / `+ep` / `=eip` / `=pe`) on the same file line.
pub fn output_has_tun_caps(getcap_stdout: &str) -> bool {
    for line in getcap_stdout.lines() {
        let mut has_net_admin = false;
        let mut has_net_bind = false;
        for token in line.split_whitespace() {
            let Some(op_idx) = token.find(['=', '+']) else {
                continue;
            };
            let (caps_part, flags_expr) = token.split_at(op_idx);
            if caps_part.is_empty() || !clause_grants_ep(flags_expr) {
                continue;
            }
            for cap in caps_part.split(',') {
                if cap.eq_ignore_ascii_case("cap_net_admin") {
                    has_net_admin = true;
                } else if cap.eq_ignore_ascii_case("cap_net_bind_service") {
                    has_net_bind = true;
                }
            }
        }
        if has_net_admin && has_net_bind {
            return true;
        }
    }
    false
}

#[cfg(target_os = "linux")]
pub fn has_linux_cap_tools() -> bool {
    use qzyrium_core::process::find_unix_bin;
    static CACHED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *CACHED.get_or_init(|| {
        find_unix_bin(&["/usr/bin/pkexec", "pkexec"]).is_some()
            && find_unix_bin(&[
                "/usr/sbin/setcap",
                "/sbin/setcap",
                "/usr/bin/setcap",
                "setcap",
            ])
            .is_some()
    })
}

#[cfg(target_os = "linux")]
pub fn binary_has_tun_caps(binary: &std::path::Path) -> bool {
    if !binary.is_file() {
        return false;
    }
    let Some(getcap) = qzyrium_core::process::find_unix_bin(&[
        "/usr/sbin/getcap",
        "/sbin/getcap",
        "/usr/bin/getcap",
        "getcap",
    ]) else {
        return false;
    };
    std::process::Command::new(getcap)
        .arg(binary)
        .output()
        .is_ok_and(|out| {
            out.status.success() && output_has_tun_caps(&String::from_utf8_lossy(&out.stdout))
        })
}

/// Grant `cap_net_admin,cap_net_bind_service=+ep` to `binary` via polkit (`pkexec setcap`)
/// so unprivileged Linux desktop sessions can run Mihomo TUN without running the GUI as root.
#[cfg(target_os = "linux")]
pub fn grant_linux_tun_caps(binary: &std::path::Path) -> anyhow::Result<()> {
    use anyhow::{bail, Context};
    use qzyrium_core::process::find_unix_bin;

    if !binary.is_file() {
        bail!("Core binary not found at {}", binary.display());
    }
    if binary_has_tun_caps(binary) {
        return Ok(());
    }
    let pkexec = find_unix_bin(&["/usr/bin/pkexec", "pkexec"])
        .ok_or_else(|| anyhow::anyhow!("pkexec is required to grant TUN capabilities on Linux"))?;
    let setcap = find_unix_bin(&[
        "/usr/sbin/setcap",
        "/sbin/setcap",
        "/usr/bin/setcap",
        "setcap",
    ])
    .ok_or_else(|| anyhow::anyhow!("setcap is required to grant TUN capabilities on Linux"))?;
    let canonical = std::fs::canonicalize(binary).unwrap_or_else(|_| binary.to_path_buf());
    {
        use std::os::unix::fs::MetadataExt;
        let meta = std::fs::symlink_metadata(&canonical)
            .context("Failed to stat core binary before pkexec setcap")?;
        let euid = unsafe { libc::geteuid() };
        if meta.file_type().is_symlink() || !meta.file_type().is_file() {
            bail!(
                "Refusing to grant capabilities to symlink or non-file: {}",
                canonical.display()
            );
        }
        if meta.uid() != euid && meta.uid() != 0 {
            bail!(
                "Refusing to grant capabilities to file owned by another user: {}",
                canonical.display()
            );
        }
        if (meta.mode() & 0o022) != 0 {
            bail!(
                "Refusing to grant capabilities to group/world-writable binary: {}",
                canonical.display()
            );
        }
        if let Some(parent) = canonical.parent() {
            let pmeta = std::fs::symlink_metadata(parent)
                .context("Failed to stat core binary parent directory")?;
            if (pmeta.mode() & 0o022) != 0 {
                bail!(
                    "Refusing to grant capabilities in group/world-writable directory: {}",
                    parent.display()
                );
            }
        }
    }
    let status = std::process::Command::new(pkexec)
        .arg(setcap)
        .arg("cap_net_admin,cap_net_bind_service=+ep")
        .arg(&canonical)
        .status()
        .context("Failed to launch pkexec setcap for TUN mode")?;
    if !status.success() {
        bail!("Authorization cancelled or setcap failed (status {status})");
    }
    if !binary_has_tun_caps(&canonical) {
        bail!(
            "TUN capabilities were not applied to {}",
            canonical.display()
        );
    }
    Ok(())
}

#[cfg(test)]
mod caps_tests {
    use super::output_has_tun_caps;

    #[test]
    fn parses_modern_and_legacy_getcap_formats() {
        assert!(output_has_tun_caps(
            "/home/u/.local/share/qzyrium/cores/release/mihomo cap_net_bind_service,cap_net_admin=ep\n"
        ));
        assert!(output_has_tun_caps(
            "/usr/local/bin/mihomo = cap_net_admin,cap_net_bind_service+ep\n"
        ));
        assert!(output_has_tun_caps(
            "/home/my user/Qzyrium - Clash/mihomo cap_net_admin=ep cap_net_bind_service=pe\n"
        ));
        assert!(output_has_tun_caps(
            "/home/u/mihomo cap_net_admin,cap_net_bind_service=eip\n"
        ));
        // Must reject partial/non-effective capability clauses (H-10)
        assert!(!output_has_tun_caps(
            "/home/u/mihomo cap_net_admin=p cap_net_bind_service=ep\n"
        ));
        assert!(!output_has_tun_caps(
            "/home/u/mihomo cap_net_admin=e cap_net_bind_service=ep\n"
        ));
        assert!(!output_has_tun_caps(
            "/home/u/mihomo cap_net_admin=ep-e cap_net_bind_service=ep\n"
        ));
        assert!(!output_has_tun_caps(
            "/home/u/mihomo cap_net_bind_service=ep\n"
        ));
        assert!(!output_has_tun_caps(""));
    }
}
