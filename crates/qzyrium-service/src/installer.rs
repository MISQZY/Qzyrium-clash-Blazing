#[cfg(windows)]
mod imp {
    use crate::protocol::{
        ServiceManifest, PROTOCOL_VERSION, SERVICE_DESCRIPTION, SERVICE_DISPLAY_NAME, SERVICE_NAME,
    };
    use crate::security::{
        current_user_sid_string, is_elevated, is_valid_sid_string, lock_admin_only_dir,
        reject_reparse_point, service_exe_path, service_manifest_path, service_mihomo_path,
        service_root_dir, service_run_dir, spawn_elevated_process,
    };
    use anyhow::{bail, Context, Result};
    use qzyrium_core::atomic::{
        is_transient_windows_lock, is_valid_sha256_hex, sha256_file, write_atomic,
    };
    use qzyrium_core::geo::{sync_geo_file, GEO_FILES};
    use qzyrium_core::process::{hidden_std_command, quote_windows_arg, system32_binary};
    use std::os::windows::io::AsRawHandle;
    use std::path::Path;
    use std::time::{Duration, Instant};
    use windows::core::{HSTRING, PWSTR};
    use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
    use windows::Win32::System::Services::*;
    use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
    use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

    const LEGACY_TASKS: &[&str] = &[
        "Qzyrium - Clash (Blaze) Elevate",
        "Qzyrium-clash-blazing-elevate",
    ];

    /// RAII guard for a Windows Service Control Manager / Service `SC_HANDLE`.
    struct ScHandle(SC_HANDLE);

    impl ScHandle {
        fn open_manager(access: u32) -> Result<Self> {
            let raw = unsafe { OpenSCManagerW(None, None, access) }
                .context("OpenSCManagerW failed")?;
            Ok(Self(raw))
        }

        fn open_service(&self, name: &str, access: u32) -> Result<Self> {
            let svc_name = HSTRING::from(name);
            let raw = unsafe { OpenServiceW(self.0, &svc_name, access) }
                .with_context(|| format!("OpenServiceW({}) failed", name))?;
            Ok(Self(raw))
        }

        fn raw(&self) -> SC_HANDLE {
            self.0
        }
    }

    impl Drop for ScHandle {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseServiceHandle(self.0);
            }
        }
    }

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
        let scm = ScHandle::open_manager(SC_MANAGER_CONNECT).ok()?;
        let svc = scm.open_service(SERVICE_NAME, SERVICE_QUERY_STATUS).ok()?;
        let mut status = SERVICE_STATUS::default();
        unsafe { QueryServiceStatus(svc.raw(), &mut status) }
            .ok()
            .map(|_| status.dwCurrentState)
    }

    pub fn is_service_installed() -> bool {
        query_service_state().is_some()
    }

    pub fn is_service_running() -> bool {
        query_service_state() == Some(SERVICE_RUNNING)
    }

    /// Returns true if `QzyriumTunService` is installed and either running or starting up
    /// (e.g. `SERVICE_START_PENDING` during a cold Windows boot).
    pub fn is_service_starting_or_running() -> bool {
        matches!(
            query_service_state(),
            Some(SERVICE_RUNNING | SERVICE_START_PENDING)
        )
    }

    fn write_service_manifest(mihomo_path: &Path, owner_sid: String) -> Result<()> {
        if !is_valid_sid_string(&owner_sid) {
            bail!("Refusing to write service manifest with invalid owner_sid");
        }
        let mihomo_sha256 = sha256_file(mihomo_path)?;
        let manifest = ServiceManifest {
            protocol_version: PROTOCOL_VERSION,
            service_version: env!("CARGO_PKG_VERSION").to_string(),
            mihomo_sha256,
            owner_sid: Some(owner_sid),
        };
        let manifest_bytes = serde_json::to_vec_pretty(&manifest)?;
        write_atomic(&service_manifest_path(), &manifest_bytes, false)
    }

    fn wait_for_state(
        svc: &ScHandle,
        target: SERVICE_STATUS_CURRENT_STATE,
        timeout: Duration,
    ) -> bool {
        let start = Instant::now();
        while start.elapsed() < timeout {
            let mut st = SERVICE_STATUS::default();
            if unsafe { QueryServiceStatus(svc.raw(), &mut st) }.is_ok()
                && st.dwCurrentState == target
            {
                return true;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        false
    }

    fn stop_existing_service(scm: &ScHandle) -> Result<()> {
        let Ok(svc) = scm.open_service(SERVICE_NAME, SERVICE_STOP | SERVICE_QUERY_STATUS) else {
            return Ok(());
        };
        let mut st = SERVICE_STATUS::default();
        if unsafe { QueryServiceStatus(svc.raw(), &mut st) }.is_ok()
            && st.dwCurrentState == SERVICE_STOPPED
        {
            return Ok(());
        }
        let _ = unsafe { ControlService(svc.raw(), SERVICE_CONTROL_STOP, &mut st) };
        if !wait_for_state(&svc, SERVICE_STOPPED, Duration::from_secs(10)) {
            bail!("Timed out waiting for existing Qzyrium TUN Service to stop");
        }
        Ok(())
    }

    /// Create and lock the admin-only service root, parent (`C:\ProgramData\Qzyrium`), and run dir
    /// top-down so a pre-created junction on `parent` or `root` cannot be traversed before locking.
    fn lock_service_dirs() -> Result<()> {
        let root = service_root_dir();
        if let Some(parent) = root.parent() {
            lock_admin_only_dir(parent)?;
        }
        lock_admin_only_dir(&root)?;
        lock_admin_only_dir(&service_run_dir())?;
        Ok(())
    }

    fn start_and_wait_service(svc: &ScHandle, context_prefix: &str) -> Result<()> {
        unsafe { StartServiceW(svc.raw(), None) }
            .with_context(|| format!("{context_prefix} but failed to start Qzyrium TUN Service"))?;
        if !wait_for_state(svc, SERVICE_RUNNING, Duration::from_secs(10)) {
            bail!("{context_prefix} but Qzyrium TUN Service did not reach RUNNING state");
        }
        Ok(())
    }

    const MAX_INSTALL_BINARY_BYTES: u64 = 256 * 1024 * 1024;

    pub(crate) fn install_binary_with_limit(
        src: &Path,
        dst: &Path,
        max_bytes: u64,
        expected_sha256: Option<&str>,
    ) -> Result<()> {
        reject_reparse_point(src)?;
        reject_reparse_point(dst)?;
        let meta = std::fs::symlink_metadata(src)
            .with_context(|| format!("Failed to stat source binary {}", src.display()))?;
        if !meta.is_file() {
            bail!("Source binary {} is not a regular file", src.display());
        }
        if meta.len() > max_bytes {
            bail!(
                "Source binary {} exceeds maximum size limit ({} bytes)",
                src.display(),
                max_bytes
            );
        }
        qzyrium_core::atomic::copy_file_atomic_with_limit(
            src,
            dst,
            max_bytes,
            expected_sha256,
            false,
        )?;
        Ok(())
    }

    fn install_binary(src: &Path, dst: &Path, expected_sha256: Option<&str>) -> Result<()> {
        install_binary_with_limit(src, dst, MAX_INSTALL_BINARY_BYTES, expected_sha256)
    }

    pub(crate) fn resolve_owner_sid_from(
        existing_sid: Option<String>,
        fallback_sid: Option<String>,
        missing_context: &'static str,
    ) -> Result<String> {
        existing_sid
            .filter(|s| is_valid_sid_string(s))
            .or_else(|| fallback_sid.filter(|s| is_valid_sid_string(s)))
            .context(missing_context)
    }

    pub(crate) fn resolve_install_owner_sid(owner_sid: Option<&str>) -> Result<String> {
        resolve_owner_sid_from(
            owner_sid.map(String::from),
            current_user_sid_string().ok(),
            "Unable to determine a valid owner SID for Qzyrium TUN Service",
        )
    }

    pub(crate) fn resolve_owner_sid_for_update(root: &Path) -> Result<Option<String>> {
        let manifest_path = root.join("service-manifest.json");
        if manifest_path.try_exists()? {
            let existing = crate::security::load_manifest(root)
                .context("Existing service-manifest.json is unreadable or corrupt")?;
            let sid = resolve_owner_sid_from(
                existing.owner_sid,
                current_user_sid_string().ok(),
                "Existing service manifest has no valid owner_sid and unable to determine current user SID",
            )?;
            return Ok(Some(sid));
        }
        Ok(Some(current_user_sid_string().context(
            "Service manifest missing and unable to determine current user SID",
        )?))
    }

    pub(crate) fn sync_geo_files(geo_dir: Option<&Path>, run_dir: &Path) -> Result<()> {
        let Some(src_dir) = geo_dir else {
            return Ok(());
        };
        reject_reparse_point(src_dir)?;
        for &file in GEO_FILES {
            let (src, dst_name) = if file == "country.mmdb" {
                let cap = src_dir.join("Country.mmdb");
                reject_reparse_point(&cap)?;
                let src = if std::fs::symlink_metadata(&cap).is_ok_and(|m| m.is_file()) {
                    cap
                } else {
                    src_dir.join(file)
                };
                (src, "Country.mmdb")
            } else {
                (src_dir.join(file), file)
            };
            let dst = run_dir.join(dst_name);
            reject_reparse_point(&src)?;
            reject_reparse_point(&dst)?;
            if std::fs::symlink_metadata(&src).is_ok_and(|m| m.is_file()) {
                if let Err(err) = sync_geo_file(&src, &dst) {
                    if err.kind() == std::io::ErrorKind::InvalidInput {
                        return Err(err).with_context(|| {
                            format!(
                                "Refused to sync geo file {} -> {}",
                                src.display(),
                                dst.display()
                            )
                        });
                    }
                    tracing::warn!(
                        "Failed to sync geo file {} -> {}: {}",
                        src.display(),
                        dst.display(),
                        err
                    );
                }
            }
        }
        Ok(())
    }

    /// Install or upgrade `QzyriumTunService` into admin-only `C:\ProgramData\Qzyrium\service\`.
    /// Must be called from an elevated process (typically via one-time UAC `request_install_via_uac`).
    pub fn install_service(
        source_mihomo: &Path,
        geo_dir: Option<&Path>,
        owner_sid: Option<&str>,
        expected_sha256: Option<&str>,
    ) -> Result<()> {
        if !is_elevated() {
            bail!("Administrator privileges are required to install Qzyrium TUN Service");
        }
        if !source_mihomo.is_file() {
            bail!("Source mihomo.exe not found at {}", source_mihomo.display());
        }
        if let Some(exp) = expected_sha256 {
            if !is_valid_sha256_hex(exp.trim()) {
                bail!("Invalid expected SHA-256 checksum for source mihomo.exe");
            }
        }
        let validated_sid = resolve_install_owner_sid(owner_sid)?;

        let run_dir = service_run_dir();
        let dst_service = service_exe_path();
        let dst_mihomo = service_mihomo_path();
        let self_exe = std::env::current_exe().context("Cannot resolve current_exe")?;

        let scm = ScHandle::open_manager(SC_MANAGER_ALL_ACCESS)?;

        // 1. Stop running service so binaries unlock cleanly
        stop_existing_service(&scm)?;

        // 2. Create & lock admin-only directories (including parent C:\ProgramData\Qzyrium so
        // a standard user who pre-created it cannot rename/replace the service directory).
        lock_service_dirs()?;

        // 3. Copy service binary and mihomo.exe into admin-only root (skip self-copy if already running from dst)
        let same_exe = std::fs::canonicalize(&self_exe)
            .ok()
            .zip(std::fs::canonicalize(&dst_service).ok())
            .is_some_and(|(a, b)| a == b);
        if !same_exe {
            install_binary(&self_exe, &dst_service, None)?;
        }
        install_binary(source_mihomo, &dst_mihomo, expected_sha256)?;
        sync_geo_files(geo_dir, &run_dir)?;

        // 4. Write pinned SHA-256 manifest
        write_service_manifest(&dst_mihomo, validated_sid)?;

        // 5. Register or update Windows SCM service
        let svc_name = HSTRING::from(SERVICE_NAME);
        let display_name = HSTRING::from(SERVICE_DISPLAY_NAME);
        let bin_cmd = HSTRING::from(format!("\"{}\" --run-service", dst_service.display()));

        let svc = match scm.open_service(SERVICE_NAME, SERVICE_ALL_ACCESS) {
            Ok(existing) => {
                unsafe {
                    ChangeServiceConfigW(
                        existing.raw(),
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
            Err(_) => {
                let created = unsafe {
                    CreateServiceW(
                        scm.raw(),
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
                .context("CreateServiceW failed")?;
                ScHandle(created)
            }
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
                svc.raw(),
                SERVICE_CONFIG_DESCRIPTION,
                Some(&desc as *const _ as *const _),
            )
        };

        // Start service, then remove legacy unsafe Task Scheduler elevation tasks regardless of start outcome
        let start_res = start_and_wait_service(&svc, "Qzyrium TUN Service installed");
        drop(svc);
        drop(scm);
        cleanup_legacy_elevation_tasks();
        start_res
    }

    /// Update only the pinned `mihomo.exe` inside the admin-only service root and restart the service.
    pub fn update_mihomo(source_mihomo: &Path, expected_sha256: Option<&str>) -> Result<()> {
        if !is_elevated() {
            bail!("Administrator privileges are required to update service mihomo.exe");
        }
        if !source_mihomo.is_file() {
            bail!("Source mihomo.exe not found at {}", source_mihomo.display());
        }
        if let Some(exp) = expected_sha256 {
            if !is_valid_sha256_hex(exp.trim()) {
                bail!("Invalid expected SHA-256 checksum for source mihomo.exe");
            }
        }
        let root = service_root_dir();
        let owner_sid = resolve_owner_sid_for_update(&root)?
            .context("Unable to determine a valid owner SID for service update")?;
        let scm = ScHandle::open_manager(SC_MANAGER_ALL_ACCESS)?;

        stop_existing_service(&scm)?;
        lock_service_dirs()?;
        let dst_mihomo = service_mihomo_path();
        install_binary(source_mihomo, &dst_mihomo, expected_sha256)?;
        write_service_manifest(&dst_mihomo, owner_sid)?;

        let svc = scm
            .open_service(SERVICE_NAME, SERVICE_START | SERVICE_QUERY_STATUS)
            .context("Failed to open Qzyrium TUN Service for restart")?;
        start_and_wait_service(&svc, "Updated service mihomo.exe")
    }

    /// Stop and remove `QzyriumTunService`, delete `C:\ProgramData\Qzyrium\service\`,
    /// and clean up legacy elevation tasks.
    pub fn uninstall_service() -> Result<()> {
        if !is_elevated() {
            bail!("Administrator privileges are required to uninstall Qzyrium TUN Service");
        }
        let mut first_err: Option<anyhow::Error> = None;
        match ScHandle::open_manager(SC_MANAGER_ALL_ACCESS) {
            Ok(scm) => {
                if let Err(e) = stop_existing_service(&scm) {
                    first_err.get_or_insert(e);
                }
                const DELETE: u32 = 0x0001_0000;
                match scm.open_service(SERVICE_NAME, DELETE | SERVICE_STOP) {
                    Ok(svc) => {
                        if let Err(e) = unsafe { DeleteService(svc.raw()) } {
                            first_err.get_or_insert_with(|| {
                                anyhow::anyhow!("DeleteService failed: {e}")
                            });
                        }
                    }
                    Err(e) => {
                        let is_not_found = e.chain().any(|cause| {
                            cause
                                .downcast_ref::<windows::core::Error>()
                                .is_some_and(|we| {
                                    we.code()
                                        == windows::Win32::Foundation::ERROR_SERVICE_DOES_NOT_EXIST
                                            .to_hresult()
                                })
                        }) || {
                            let full = format!("{e:#}");
                            full.contains("0x80070424") || full.contains("1060")
                        };
                        if !is_not_found {
                            // 1060 / 0x80070424 = ERROR_SERVICE_DOES_NOT_EXIST
                            first_err.get_or_insert(e);
                        }
                    }
                }
            }
            Err(e) => {
                first_err.get_or_insert(e);
            }
        }
        cleanup_legacy_elevation_tasks();

        // Give SCM a moment to release the service executable handle before removing directory.
        // Reject NTFS junctions/symlinks on both parent (`C:\ProgramData\Qzyrium`) and target
        // so elevated uninstall cannot be redirected to delete arbitrary directories.
        let root = service_root_dir();
        if let Some(parent) = root.parent() {
            if parent.exists() {
                crate::security::reject_reparse_point(parent)?;
            }
        }
        if root.exists() {
            crate::security::reject_reparse_point(&root)?;
        }
        for attempt in 0..10 {
            if !root.exists() {
                break;
            }
            match std::fs::remove_dir_all(&root) {
                Ok(()) => break,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
                Err(e) if is_transient_windows_lock(&e) && attempt < 9 => {
                    std::thread::sleep(Duration::from_millis(200));
                }
                Err(e) => {
                    first_err.get_or_insert_with(|| {
                        anyhow::anyhow!("Failed to remove {}: {e}", root.display())
                    });
                    break;
                }
            }
        }
        if let Some(err) = first_err {
            return Err(err);
        }
        Ok(())
    }

    fn run_elevated_helper(service_exe: &Path, args: &str) -> Result<()> {
        if !service_exe.is_file() {
            bail!("qzyrium-service.exe not found at {}", service_exe.display());
        }
        let child = spawn_elevated_process(service_exe, args, SW_HIDE.0)
            .context("User cancelled UAC or failed to launch qzyrium-service installer")?;
        unsafe {
            let status = WaitForSingleObject(HANDLE(child.as_raw_handle()), 30_000);
            if status != WAIT_OBJECT_0 {
                bail!("Timed out waiting for qzyrium-service installer");
            }
            let mut exit_code = 1u32;
            GetExitCodeProcess(HANDLE(child.as_raw_handle()), &mut exit_code)
                .context("Failed to read qzyrium-service installer exit code")?;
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
        let expected_sha256 = sha256_file(mihomo_exe)?;
        let mut args = format!(
            "--install --source-mihomo {} --owner-sid {} --expected-sha256 {}",
            quote_windows_arg(&mihomo_exe.to_string_lossy()),
            quote_windows_arg(&sid),
            quote_windows_arg(&expected_sha256)
        );
        if let Some(gdir) = geo_dir {
            args.push_str(&format!(
                " --geo-dir {}",
                quote_windows_arg(&gdir.to_string_lossy())
            ));
        }
        run_elevated_helper(service_exe, &args)
    }

    pub fn request_update_mihomo_via_uac(service_exe: &Path, mihomo_exe: &Path) -> Result<()> {
        let expected_sha256 = sha256_file(mihomo_exe)?;
        let args = format!(
            "--update-mihomo {} --expected-sha256 {}",
            quote_windows_arg(&mihomo_exe.to_string_lossy()),
            quote_windows_arg(&expected_sha256)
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
    pub fn is_service_starting_or_running() -> bool {
        false
    }
    pub fn install_service(
        _: &Path,
        _: Option<&Path>,
        _: Option<&str>,
        _: Option<&str>,
    ) -> Result<()> {
        bail!("Windows TUN Service is not supported on this OS")
    }
    pub fn update_mihomo(_: &Path, _: Option<&str>) -> Result<()> {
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
    use super::{
        install_binary_with_limit, resolve_owner_sid_for_update, resolve_owner_sid_from,
        sync_geo_files,
    };
    use crate::protocol::{ServiceManifest, PROTOCOL_VERSION};

    #[test]
    fn resolve_owner_sid_for_update_fails_closed_on_corrupt_manifest_and_preserves_valid_sid() {
        let dir = std::env::temp_dir().join(format!(
            "qzyrium-installer-manifest-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        // 1. Corrupt existing manifest must fail closed instead of dropping owner_sid to None
        std::fs::write(dir.join("service-manifest.json"), b"{corrupt json").unwrap();
        assert!(resolve_owner_sid_for_update(&dir).is_err());

        // 2. Valid manifest preserves owner_sid
        let expected_sid = "S-1-5-21-3623811015-3361044348-30300820-1013".to_string();
        let manifest = ServiceManifest {
            protocol_version: PROTOCOL_VERSION,
            service_version: env!("CARGO_PKG_VERSION").to_string(),
            mihomo_sha256: "a".repeat(64),
            owner_sid: Some(expected_sid.clone()),
        };
        std::fs::write(
            dir.join("service-manifest.json"),
            serde_json::to_vec_pretty(&manifest).unwrap(),
        )
        .unwrap();
        assert_eq!(
            resolve_owner_sid_for_update(&dir).unwrap(),
            Some(expected_sid)
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn install_binary_rejects_oversized_files() {
        let dir = std::env::temp_dir().join(format!(
            "qzyrium-installer-bin-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let src = dir.join("src.exe");
        let dst = dir.join("dst.exe");
        std::fs::write(&src, b"0123456789abcdef0").unwrap();
        assert!(install_binary_with_limit(&src, &dst, 16, None).is_err());
        assert!(!dst.exists());

        install_binary_with_limit(&src, &dst, 32, None).unwrap();
        assert_eq!(std::fs::read(&dst).unwrap(), b"0123456789abcdef0");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn install_binary_verifies_expected_sha256_before_writing() {
        let dir = std::env::temp_dir().join(format!(
            "qzyrium-installer-sha-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let src = dir.join("src.exe");
        let dst = dir.join("dst.exe");
        let payload = b"fake-mihomo-binary-payload";
        std::fs::write(&src, payload).unwrap();
        let actual_sha = qzyrium_core::atomic::sha256_hex(payload);
        let wrong_sha = "0".repeat(64);

        // Mismatched digest must fail closed without creating dst
        let err = install_binary_with_limit(&src, &dst, 1024, Some(&wrong_sha)).unwrap_err();
        assert!(
            err.to_string().contains("SHA-256 mismatch"),
            "unexpected error: {err:#}"
        );
        assert!(!dst.exists());

        // Invalid hex must fail closed without creating dst
        assert!(install_binary_with_limit(&src, &dst, 1024, Some("not-valid-hex")).is_err());
        assert!(!dst.exists());

        // Matching digest (case-insensitive) succeeds and writes exact bytes
        install_binary_with_limit(&src, &dst, 1024, Some(&actual_sha.to_ascii_uppercase())).unwrap();
        assert_eq!(std::fs::read(&dst).unwrap(), payload);

        // Matching lowercase digest also succeeds
        install_binary_with_limit(&src, &dst, 1024, Some(&actual_sha)).unwrap();
        assert_eq!(std::fs::read(&dst).unwrap(), payload);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_owner_sid_from_fails_closed_without_valid_sid() {
        assert!(resolve_owner_sid_from(None, None, "missing").is_err());
        assert!(resolve_owner_sid_from(
            Some("S-1-1-0".to_string()),
            Some("S-1-5-18".to_string()),
            "missing"
        )
        .is_err());
        let valid = "S-1-5-21-3623811015-3361044348-30300820-1013".to_string();
        assert_eq!(
            resolve_owner_sid_from(None, Some(valid.clone()), "missing").unwrap(),
            valid
        );
    }

    #[test]
    fn sync_geo_files_rejects_reparse_point_src_and_dst() {
        let base = std::env::temp_dir().join(format!(
            "qzyrium-installer-geo-reparse-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        let target = base.join("target");
        let geo_junction = base.join("geo-junction");
        let geo_dir = base.join("geo-dir");
        let run_dir = base.join("run-dir");
        let dst_junction = run_dir.join("geoip.dat");
        std::fs::create_dir_all(&target).unwrap();
        std::fs::create_dir_all(&geo_dir).unwrap();
        std::fs::create_dir_all(&run_dir).unwrap();
        std::fs::write(target.join("geoip.dat"), b"dummy").unwrap();
        std::fs::write(geo_dir.join("geoip.dat"), b"dummy").unwrap();

        let make_junction = |link: &std::path::Path, tgt: &std::path::Path| {
            let status = qzyrium_core::process::hidden_std_command(
                qzyrium_core::process::system32_binary("cmd.exe"),
            )
            .args([
                "/C",
                "mklink",
                "/J",
                &link.to_string_lossy(),
                &tgt.to_string_lossy(),
            ])
            .status()
            .expect("invoke mklink /J");
            assert!(status.success(), "mklink /J failed: {status}");
        };

        make_junction(&geo_junction, &target);
        assert!(sync_geo_files(Some(&geo_junction), &run_dir)
            .unwrap_err()
            .to_string()
            .contains("reparse point / junction"));

        make_junction(&dst_junction, &target);
        assert!(sync_geo_files(Some(&geo_dir), &run_dir)
            .unwrap_err()
            .to_string()
            .contains("reparse point / junction"));

        std::fs::remove_dir(&dst_junction).unwrap();
        std::fs::remove_dir(&geo_junction).unwrap();
        let _ = std::fs::remove_dir_all(&base);
    }
}
