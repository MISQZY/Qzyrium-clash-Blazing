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

    fn system32_schtasks() -> std::path::PathBuf {
        let root = std::env::var_os("SystemRoot")
            .or_else(|| std::env::var_os("WINDIR"))
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Windows"));
        root.join("System32").join("schtasks.exe")
    }

    /// Clean up legacy unsafe on-demand elevation scheduled tasks.
    pub fn cleanup_legacy_elevation_tasks() {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        let schtasks = system32_schtasks();
        for task in LEGACY_TASKS {
            let _ = std::process::Command::new(&schtasks)
                .args(["/Delete", "/TN", task, "/F"])
                .creation_flags(CREATE_NO_WINDOW)
                .output();
        }
    }

    pub fn is_service_installed() -> bool {
        unsafe {
            let Ok(scm) = OpenSCManagerW(None, None, SC_MANAGER_CONNECT) else {
                return false;
            };
            let name = HSTRING::from(SERVICE_NAME);
            let exists = match OpenServiceW(scm, &name, SERVICE_QUERY_STATUS) {
                Ok(svc) => {
                    let _ = CloseServiceHandle(svc);
                    true
                }
                Err(_) => false,
            };
            let _ = CloseServiceHandle(scm);
            exists
        }
    }

    pub fn is_service_running() -> bool {
        unsafe {
            let Ok(scm) = OpenSCManagerW(None, None, SC_MANAGER_CONNECT) else {
                return false;
            };
            let name = HSTRING::from(SERVICE_NAME);
            let running = match OpenServiceW(scm, &name, SERVICE_QUERY_STATUS) {
                Ok(svc) => {
                    let mut status = SERVICE_STATUS::default();
                    let ok = QueryServiceStatus(svc, &mut status).is_ok()
                        && status.dwCurrentState == SERVICE_RUNNING;
                    let _ = CloseServiceHandle(svc);
                    ok
                }
                Err(_) => false,
            };
            let _ = CloseServiceHandle(scm);
            running
        }
    }

    fn wait_for_state(svc: SC_HANDLE, target: SERVICE_STATUS_CURRENT_STATE, timeout: Duration) {
        let start = Instant::now();
        while start.elapsed() < timeout {
            let mut st = SERVICE_STATUS::default();
            if unsafe { QueryServiceStatus(svc, &mut st) }.is_ok() && st.dwCurrentState == target {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn stop_existing_service(scm: SC_HANDLE) {
        let name = HSTRING::from(SERVICE_NAME);
        if let Ok(svc) = unsafe { OpenServiceW(scm, &name, SERVICE_STOP | SERVICE_QUERY_STATUS) } {
            let mut st = SERVICE_STATUS::default();
            let _ = unsafe { ControlService(svc, SERVICE_CONTROL_STOP, &mut st) };
            wait_for_state(svc, SERVICE_STOPPED, Duration::from_secs(10));
            let _ = unsafe { CloseServiceHandle(svc) };
        }
    }

    fn copy_with_retry(src: &Path, dst: &Path) -> Result<()> {
        let data = std::fs::read(src)
            .with_context(|| format!("Failed to read source binary {}", src.display()))?;
        write_atomic(dst, &data, false)
            .with_context(|| format!("Failed to install binary to {}", dst.display()))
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
        stop_existing_service(scm);

        // 2. Create & lock admin-only directories (prevents non-admin tampering)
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
        let mihomo_sha256 = sha256_file(&dst_mihomo)?;
        let manifest = ServiceManifest {
            protocol_version: PROTOCOL_VERSION,
            service_version: env!("CARGO_PKG_VERSION").to_string(),
            mihomo_sha256,
            owner_sid: validated_sid,
        };
        let manifest_bytes = serde_json::to_vec_pretty(&manifest)?;
        write_atomic(&service_manifest_path(), &manifest_bytes, false)?;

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

        stop_existing_service(scm);
        lock_admin_only_dir(&root)?;
        let dst_mihomo = service_mihomo_path();
        copy_with_retry(source_mihomo, &dst_mihomo)?;
        let mihomo_sha256 = sha256_file(&dst_mihomo)?;
        let manifest = ServiceManifest {
            protocol_version: PROTOCOL_VERSION,
            service_version: env!("CARGO_PKG_VERSION").to_string(),
            mihomo_sha256,
            owner_sid: existing_manifest.and_then(|m| m.owner_sid),
        };
        write_atomic(
            &service_manifest_path(),
            &serde_json::to_vec_pretty(&manifest)?,
            false,
        )?;

        let svc_name = HSTRING::from(SERVICE_NAME);
        if let Ok(svc) = unsafe { OpenServiceW(scm, &svc_name, SERVICE_START | SERVICE_QUERY_STATUS) }
        {
            let _ = unsafe { StartServiceW(svc, None) };
            wait_for_state(svc, SERVICE_RUNNING, Duration::from_secs(10));
            let _ = unsafe { CloseServiceHandle(svc) };
        }
        let _ = unsafe { CloseServiceHandle(scm) };
        Ok(())
    }

    /// Stop and remove `QzyriumTunService`, delete `C:\ProgramData\Qzyrium\service\`,
    /// and clean up legacy elevation tasks.
    pub fn uninstall_service() -> Result<()> {
        if !is_elevated() {
            bail!("Administrator privileges are required to uninstall Qzyrium TUN Service");
        }
        if let Ok(scm) = unsafe { OpenSCManagerW(None, None, SC_MANAGER_ALL_ACCESS) } {
            stop_existing_service(scm);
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

    fn quote_arg(arg: &str) -> String {
        format!("\"{}\"", arg.replace('"', "\\\""))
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
