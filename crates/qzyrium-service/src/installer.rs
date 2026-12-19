#[cfg(windows)]
mod imp {
    use crate::protocol::{
        ServiceManifest, PROTOCOL_VERSION, SERVICE_DESCRIPTION, SERVICE_DISPLAY_NAME, SERVICE_NAME,
    };
    use crate::security::{
        current_user_sid_string, is_elevated, is_valid_sid_string, lock_admin_only_dir,
        service_exe_path, service_manifest_path, service_mihomo_path, service_root_dir,
        service_run_dir, sha256_file,
    };
    use anyhow::{bail, Context, Result};
    use qzyrium_core::atomic::write_atomic;
    use qzyrium_core::process::{hidden_std_command, system32_binary};
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::path::Path;
    use std::time::{Duration, Instant};
    use windows::core::{w, HSTRING, PCWSTR, PWSTR};
    use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
    use windows::Win32::System::Services::*;
    use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
    use windows::Win32::UI::Shell::{
        ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
    };
    use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

    const LEGACY_TASKS: &[&str] = &[
        "Qzyrium - Clash (Blaze) Elevate",
        "Qzyrium-clash-blazing-elevate",
    ];

    /// Clean up legacy unsafe on-demand elevation scheduled tasks.
    pub fn cleanup_legacy_elevation_tasks() {
        let schtasks = system32_binary("schtasks.exe");
        for task in LEGACY_TASKS {
            let _ = hidden_std_command(&schtasks)
                .args(["/Delete", "/TN", task, "/F"])
                .output();
        }
    }

    fn query_service_state() -> Option<SERVICE_STATUS_CURRENT_STATE> {
        unsafe {
            let scm = OpenSCManagerW(None, None, SC_MANAGER_CONNECT).ok()?;
            let name = HSTRING::from(SERVICE_NAME);
            let state = match OpenServiceW(scm, &name, SERVICE_QUERY_STATUS) {
                Ok(svc) => {
                    let mut status = SERVICE_STATUS::default();
                    let res = QueryServiceStatus(svc, &mut status)
                        .ok()
                        .map(|_| status.dwCurrentState);
                    let _ = CloseServiceHandle(svc);
                    res
                }
                Err(_) => None,
            };
            let _ = CloseServiceHandle(scm);
            state
        }
    }

    pub fn is_service_installed() -> bool {
        query_service_state().is_some()
    }

    pub fn is_service_running() -> bool {
        query_service_state() == Some(SERVICE_RUNNING)
    }

    fn write_service_manifest(mihomo_path: &Path, owner_sid: Option<String>) -> Result<()> {
        let mihomo_sha256 = sha256_file(mihomo_path)?;
        let manifest = ServiceManifest {
            protocol_version: PROTOCOL_VERSION,
            service_version: env!("CARGO_PKG_VERSION").to_string(),
            mihomo_sha256,
            owner_sid,
        };
        let manifest_bytes = serde_json::to_vec_pretty(&manifest)?;
        write_atomic(&service_manifest_path(), &manifest_bytes, false)
    }

    fn wait_for_state(
        svc: SC_HANDLE,
        target: SERVICE_STATUS_CURRENT_STATE,
        timeout: Duration,
    ) -> bool {
        let start = Instant::now();
        while start.elapsed() < timeout {
            let mut st = SERVICE_STATUS::default();
            if unsafe { QueryServiceStatus(svc, &mut st) }.is_ok() && st.dwCurrentState == target {
                return true;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        false
    }

    fn stop_existing_service(scm: SC_HANDLE) -> Result<()> {
        let name = HSTRING::from(SERVICE_NAME);
        let Ok(svc) = (unsafe { OpenServiceW(scm, &name, SERVICE_STOP | SERVICE_QUERY_STATUS) })
        else {
            return Ok(());
        };
        let mut st = SERVICE_STATUS::default();
        if unsafe { QueryServiceStatus(svc, &mut st) }.is_ok()
            && st.dwCurrentState == SERVICE_STOPPED
        {
            let _ = unsafe { CloseServiceHandle(svc) };
            return Ok(());
        }
        let _ = unsafe { ControlService(svc, SERVICE_CONTROL_STOP, &mut st) };
        let stopped = wait_for_state(svc, SERVICE_STOPPED, Duration::from_secs(10));
        let _ = unsafe { CloseServiceHandle(svc) };
        if !stopped {
            bail!("Timed out waiting for existing Qzyrium TUN Service to stop");
        }
        Ok(())
    }

    fn copy_with_retry(src: &Path, dst: &Path) -> Result<()> {
        let data = std::fs::read(src)
            .with_context(|| format!("Failed to read source binary {}", src.display()))?;
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match write_atomic(dst, &data, false) {
                Ok(()) => return Ok(()),
                Err(err) if Instant::now() < deadline => {
                    let is_transient_lock = err.chain().any(|cause| {
                        cause.downcast_ref::<std::io::Error>().is_some_and(|io_err| {
                            io_err.kind() == std::io::ErrorKind::PermissionDenied
                                || matches!(io_err.raw_os_error(), Some(5 | 32 | 33))
                        })
                    });
                    if !is_transient_lock {
                        return Err(err).with_context(|| {
                            format!("Failed to install binary to {}", dst.display())
                        });
                    }
                    std::thread::sleep(Duration::from_millis(200));
                }
                Err(err) => {
                    return Err(err)
                        .with_context(|| format!("Failed to install binary to {}", dst.display()));
                }
            }
        }
    }

    fn sync_geo_files(geo_dir: Option<&Path>, run_dir: &Path) {
        let Some(src_dir) = geo_dir else {
            return;
        };
        for (src_name, dst_name) in [
            ("country.mmdb", "Country.mmdb"),
            ("Country.mmdb", "Country.mmdb"),
            ("geoip.dat", "geoip.dat"),
            ("geosite.dat", "geosite.dat"),
        ] {
            let src = src_dir.join(src_name);
            if src.is_file() {
                if let Ok(bytes) = std::fs::read(&src) {
                    let _ = write_atomic(&run_dir.join(dst_name), &bytes, false);
                }
            }
        }
    }

    /// Install or upgrade `QzyriumTunService` into admin-only `C:\ProgramData\Qzyrium\service\`.
    /// Must be called from an elevated process (typically via one-time UAC `request_install_via_uac`).
    pub fn install_service(
        source_mihomo: &Path,
        geo_dir: Option<&Path>,
        owner_sid: Option<&str>,
    ) -> Result<()> {
        if !is_elevated() {
            bail!("Administrator privileges are required to install Qzyrium TUN Service");
        }
        if !source_mihomo.is_file() {
            bail!("Source mihomo.exe not found at {}", source_mihomo.display());
        }
        let validated_sid = owner_sid
            .filter(|s| is_valid_sid_string(s))
            .map(String::from)
            .or_else(|| current_user_sid_string().ok());

        let root = service_root_dir();
        let run_dir = service_run_dir();
        let dst_service = service_exe_path();
        let dst_mihomo = service_mihomo_path();
        let self_exe = std::env::current_exe().context("Cannot resolve current_exe")?;

        let scm = unsafe { OpenSCManagerW(None, None, SC_MANAGER_ALL_ACCESS) }
            .context("OpenSCManagerW failed")?;

        // 1. Stop running service so binaries unlock cleanly
        stop_existing_service(scm)?;

        // 2. Create & lock admin-only directories (including parent C:\ProgramData\Qzyrium so
        // a standard user who pre-created it cannot rename/replace the service directory).
        if let Some(parent) = root.parent() {
            lock_admin_only_dir(parent)?;
        }
        lock_admin_only_dir(&root)?;
        lock_admin_only_dir(&run_dir)?;

        // 3. Copy service binary and mihomo.exe into admin-only root (skip self-copy if already running from dst)
        let same_exe = std::fs::canonicalize(&self_exe)
            .ok()
            .zip(std::fs::canonicalize(&dst_service).ok())
            .is_some_and(|(a, b)| a == b);
        if !same_exe {
            copy_with_retry(&self_exe, &dst_service)?;
        }
        copy_with_retry(source_mihomo, &dst_mihomo)?;
        sync_geo_files(geo_dir, &run_dir);

        // 4. Write pinned SHA-256 manifest
        write_service_manifest(&dst_mihomo, validated_sid)?;

        // 5. Register or update Windows SCM service
        let svc_name = HSTRING::from(SERVICE_NAME);
        let display_name = HSTRING::from(SERVICE_DISPLAY_NAME);
        let bin_cmd = HSTRING::from(format!("\"{}\" --run-service", dst_service.display()));

        let svc = match unsafe { OpenServiceW(scm, &svc_name, SERVICE_ALL_ACCESS) } {
            Ok(existing) => {
                unsafe {
                    ChangeServiceConfigW(
                        existing,
                        SERVICE_WIN32_OWN_PROCESS,
                        SERVICE_AUTO_START,
                        SERVICE_ERROR_NORMAL,
                        &bin_cmd,
                        None,
                        None,
                        None,
                        None,
                        None,
                        &display_name,
                    )
                }
                .context("ChangeServiceConfigW failed")?;
                existing
            }
            Err(_) => unsafe {
                CreateServiceW(
                    scm,
                    &svc_name,
                    &display_name,
                    SERVICE_ALL_ACCESS,
                    SERVICE_WIN32_OWN_PROCESS,
                    SERVICE_AUTO_START,
                    SERVICE_ERROR_NORMAL,
                    &bin_cmd,
                    None,
                    None,
                    None,
                    None,
                    None,
                )
            }
            .context("CreateServiceW failed")?,
        };

        // Set human-readable service description
        let mut desc_wide: Vec<u16> = SERVICE_DESCRIPTION
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let desc = SERVICE_DESCRIPTIONW {
            lpDescription: PWSTR(desc_wide.as_mut_ptr()),
        };
        let _ = unsafe {
            ChangeServiceConfig2W(
                svc,
                SERVICE_CONFIG_DESCRIPTION,
                Some(&desc as *const _ as *const _),
            )
        };

        // Start service
        let start_res = unsafe { StartServiceW(svc, None) };
        if start_res.is_ok() {
            wait_for_state(svc, SERVICE_RUNNING, Duration::from_secs(10));
        }

        let _ = unsafe { CloseServiceHandle(svc) };
        let _ = unsafe { CloseServiceHandle(scm) };

        // Remove legacy unsafe Task Scheduler elevation tasks
        cleanup_legacy_elevation_tasks();

        if let Err(err) = start_res {
            bail!("Qzyrium TUN Service installed but failed to start: {}", err);
        }
        Ok(())
    }

    /// Update only the pinned `mihomo.exe` inside the admin-only service root and restart the service.
    pub fn update_mihomo(source_mihomo: &Path) -> Result<()> {
        if !is_elevated() {
            bail!("Administrator privileges are required to update service mihomo.exe");
        }
        if !source_mihomo.is_file() {
            bail!("Source mihomo.exe not found at {}", source_mihomo.display());
        }
        let root = service_root_dir();
        let existing_manifest = crate::security::load_manifest(&root).ok();
        let scm = unsafe { OpenSCManagerW(None, None, SC_MANAGER_ALL_ACCESS) }
            .context("OpenSCManagerW failed")?;

        stop_existing_service(scm)?;
        if let Some(parent) = root.parent() {
            lock_admin_only_dir(parent)?;
        }
        lock_admin_only_dir(&root)?;
        lock_admin_only_dir(&service_run_dir())?;
        let dst_mihomo = service_mihomo_path();
        copy_with_retry(source_mihomo, &dst_mihomo)?;
        write_service_manifest(&dst_mihomo, existing_manifest.and_then(|m| m.owner_sid))?;

        let svc_name = HSTRING::from(SERVICE_NAME);
        let svc = unsafe { OpenServiceW(scm, &svc_name, SERVICE_START | SERVICE_QUERY_STATUS) }
            .context("Failed to open Qzyrium TUN Service for restart")?;
        let start_res = unsafe { StartServiceW(svc, None) };
        let running = if start_res.is_ok() {
            wait_for_state(svc, SERVICE_RUNNING, Duration::from_secs(10))
        } else {
            false
        };
        let _ = unsafe { CloseServiceHandle(svc) };
        let _ = unsafe { CloseServiceHandle(scm) };
        if let Err(err) = start_res {
            bail!(
                "Updated service mihomo.exe but failed to restart Qzyrium TUN Service: {}",
                err
            );
        }
        if !running {
            bail!("Updated service mihomo.exe but Qzyrium TUN Service did not reach RUNNING state");
        }
        Ok(())
    }

    /// Stop and remove `QzyriumTunService`, delete `C:\ProgramData\Qzyrium\service\`,
    /// and clean up legacy elevation tasks.
    pub fn uninstall_service() -> Result<()> {
        if !is_elevated() {
            bail!("Administrator privileges are required to uninstall Qzyrium TUN Service");
        }
        if let Ok(scm) = unsafe { OpenSCManagerW(None, None, SC_MANAGER_ALL_ACCESS) } {
            let _ = stop_existing_service(scm);
            let svc_name = HSTRING::from(SERVICE_NAME);
            const DELETE: u32 = 0x0001_0000;
            if let Ok(svc) = unsafe { OpenServiceW(scm, &svc_name, DELETE | SERVICE_STOP) } {
                let _ = unsafe { DeleteService(svc) };
                let _ = unsafe { CloseServiceHandle(svc) };
            }
            let _ = unsafe { CloseServiceHandle(scm) };
        }
        cleanup_legacy_elevation_tasks();

        // Give SCM a moment to release the service executable handle before removing directory
        let root = service_root_dir();
        for _ in 0..10 {
            if !root.exists() || std::fs::remove_dir_all(&root).is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        Ok(())
    }

    pub(crate) fn quote_arg(arg: &str) -> String {
        let mut out = String::with_capacity(arg.len() + 2);
        out.push('"');
        let mut backslashes = 0usize;
        for ch in arg.chars() {
            match ch {
                '\\' => backslashes += 1,
                '"' => {
                    for _ in 0..(backslashes * 2 + 1) {
                        out.push('\\');
                    }
                    out.push('"');
                    backslashes = 0;
                }
                _ => {
                    for _ in 0..backslashes {
                        out.push('\\');
                    }
                    backslashes = 0;
                    out.push(ch);
                }
            }
        }
        for _ in 0..(backslashes * 2) {
            out.push('\\');
        }
        out.push('"');
        out
    }

    fn run_elevated_helper(service_exe: &Path, args: &str) -> Result<()> {
        if !service_exe.is_file() {
            bail!("qzyrium-service.exe not found at {}", service_exe.display());
        }
        let file = HSTRING::from(service_exe.as_os_str());
        let params = HSTRING::from(args);
        let mut info = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
            lpVerb: w!("runas"),
            lpFile: PCWSTR(file.as_ptr()),
            lpParameters: PCWSTR(params.as_ptr()),
            nShow: SW_HIDE.0,
            ..Default::default()
        };
        unsafe {
            ShellExecuteExW(&mut info)
                .context("User cancelled UAC or failed to launch qzyrium-service installer")?;
            if info.hProcess.is_invalid() {
                bail!("Windows did not return an installer process handle");
            }
            let child = OwnedHandle::from_raw_handle(info.hProcess.0);
            let status = WaitForSingleObject(HANDLE(child.as_raw_handle()), 30_000);
            if status != WAIT_OBJECT_0 {
                bail!("Timed out waiting for qzyrium-service installer");
            }
            let mut exit_code = 1u32;
            let _ = GetExitCodeProcess(HANDLE(child.as_raw_handle()), &mut exit_code);
            if exit_code != 0 {
                bail!("qzyrium-service setup failed with exit code {}", exit_code);
            }
        }
        Ok(())
    }

    /// Trigger a single UAC prompt to install/upgrade `QzyriumTunService` from an unprivileged UI.
    pub fn request_install_via_uac(
        service_exe: &Path,
        mihomo_exe: &Path,
        geo_dir: Option<&Path>,
    ) -> Result<()> {
        let sid = current_user_sid_string()?;
        let mut args = format!(
            "--install --source-mihomo {} --owner-sid {}",
            quote_arg(&mihomo_exe.to_string_lossy()),
            quote_arg(&sid)
        );
        if let Some(gdir) = geo_dir {
            args.push_str(&format!(" --geo-dir {}", quote_arg(&gdir.to_string_lossy())));
        }
        run_elevated_helper(service_exe, &args)
    }

    pub fn request_update_mihomo_via_uac(service_exe: &Path, mihomo_exe: &Path) -> Result<()> {
        let args = format!(
            "--update-mihomo {}",
            quote_arg(&mihomo_exe.to_string_lossy())
        );
        run_elevated_helper(service_exe, &args)
    }

    pub fn request_uninstall_via_uac(service_exe: &Path) -> Result<()> {
        run_elevated_helper(service_exe, "--uninstall")
    }
}

#[cfg(windows)]
pub use imp::*;

#[cfg(not(windows))]
mod stub {
    use anyhow::{bail, Result};
    use std::path::Path;

    pub fn cleanup_legacy_elevation_tasks() {}
    pub fn is_service_installed() -> bool {
        false
    }
    pub fn is_service_running() -> bool {
        false
    }
    pub fn install_service(_: &Path, _: Option<&Path>, _: Option<&str>) -> Result<()> {
        bail!("Windows TUN Service is not supported on this OS")
    }
    pub fn update_mihomo(_: &Path) -> Result<()> {
        bail!("Windows TUN Service is not supported on this OS")
    }
    pub fn uninstall_service() -> Result<()> {
        bail!("Windows TUN Service is not supported on this OS")
    }
    pub fn request_install_via_uac(_: &Path, _: &Path, _: Option<&Path>) -> Result<()> {
        bail!("Windows TUN Service is not supported on this OS")
    }
    pub fn request_update_mihomo_via_uac(_: &Path, _: &Path) -> Result<()> {
        bail!("Windows TUN Service is not supported on this OS")
    }
    pub fn request_uninstall_via_uac(_: &Path) -> Result<()> {
        bail!("Windows TUN Service is not supported on this OS")
    }
}

#[cfg(not(windows))]
pub use stub::*;

#[cfg(all(test, windows))]
mod tests {
    use super::quote_arg;

    #[test]
    fn quote_arg_escapes_trailing_backslashes_and_quotes() {
        assert_eq!(quote_arg(r"C:\Program Files\Qzyrium\"), r#""C:\Program Files\Qzyrium\\""#);
        assert_eq!(quote_arg(r#"a"b"#), r#""a\"b""#);
        assert_eq!(quote_arg(r#"a\"b"#), r#""a\\\"b""#);
        assert_eq!(quote_arg(r"C:\plain\path.exe"), r#""C:\plain\path.exe""#);
    }
}
