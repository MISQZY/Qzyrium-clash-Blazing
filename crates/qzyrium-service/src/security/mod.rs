mod acl;
mod win_primitives;

#[cfg(all(test, windows))]
use acl::walk_dir_entries_rejecting_reparse;
pub use acl::{is_path_admin_protected, lock_admin_only_dir, reject_reparse_point};
#[cfg(windows)]
pub(crate) use win_primitives::sid_to_string;
pub use win_primitives::{current_user_sid_string, KillOnCloseJob};
#[cfg(windows)]
pub use win_primitives::{spawn_elevated_process, ComStaGuard, OwnedSecurityDescriptor};

use crate::protocol::ServiceManifest;
use anyhow::{bail, Context, Result};
pub use qzyrium_core::atomic::sha256_file;
use std::path::{Path, PathBuf};

/// Restrict Win32 DLL search order to `System32` only (mitigates DLL sideloading).
pub fn harden_dll_search_order() {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::LibraryLoader::{
            SetDefaultDllDirectories, LOAD_LIBRARY_SEARCH_SYSTEM32,
        };
        let _ = SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32);
    }
}

/// Returns true if the current process has Administrator / SYSTEM elevated privileges.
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
        false
    }
}

/// Return the validated Windows system drive prefix (e.g. `"C:"`), queried from the OS
/// via `GetSystemDirectoryW` rather than trusting the user-modifiable `SystemDrive` env var.
pub fn system_drive() -> String {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetSystemDirectoryW(buffer: *mut u16, size: u32) -> u32;
        }
        let mut buf = [0u16; 260];
        let len = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
        if len >= 2 && len < buf.len() {
            let s = String::from_utf16_lossy(&buf[..2]);
            if s.len() == 2 && s.as_bytes()[0].is_ascii_alphabetic() && s.ends_with(':') {
                return s;
            }
        }
        "C:".to_string()
    }
    #[cfg(not(windows))]
    {
        "C:".to_string()
    }
}

/// Canonical admin-only root directory for `qzyrium-service` (`C:\ProgramData\Qzyrium\service`).
/// Never honors user-controlled environment variables like `QZYRIUM_USER_DATA` or `APPDATA`.
pub fn service_root_dir() -> PathBuf {
    #[cfg(windows)]
    {
        PathBuf::from(format!(r"{}\ProgramData\Qzyrium\service", system_drive()))
    }
    #[cfg(not(windows))]
    {
        PathBuf::from("/var/lib/qzyrium-service")
    }
}

pub fn service_exe_path() -> PathBuf {
    service_root_dir().join("qzyrium-service.exe")
}

pub fn service_mihomo_path() -> PathBuf {
    service_root_dir().join("mihomo.exe")
}

pub fn service_run_dir() -> PathBuf {
    service_root_dir().join("run")
}

pub fn service_manifest_path() -> PathBuf {
    service_root_dir().join("service-manifest.json")
}

/// Validate a Windows domain/local user SID string (`S-1-5-21-<d1>-<d2>-<d3>-<rid>`)
/// strictly to prevent SDDL injection and reject broad well-known group SIDs (`S-1-1-0`, `S-1-5-11`, etc.).
pub fn is_valid_sid_string(sid: &str) -> bool {
    let Some(rest) = sid.strip_prefix("S-1-5-21-") else {
        return false;
    };
    if rest.is_empty() || rest.len() > 128 {
        return false;
    }
    let mut sub_authorities = 0usize;
    for part in rest.split('-') {
        if part.is_empty()
            || !part.bytes().all(|b| b.is_ascii_digit())
            || part.parse::<u32>().is_err()
        {
            return false;
        }
        sub_authorities += 1;
    }
    sub_authorities >= 4
}

pub fn load_manifest(root: &Path) -> Result<ServiceManifest> {
    let path = root.join("service-manifest.json");
    let raw = std::fs::read_to_string(&path)
        .with_context(|| format!("Failed to read service manifest at {}", path.display()))?;
    let manifest: ServiceManifest =
        serde_json::from_str(&raw).context("Invalid service-manifest.json")?;
    if !qzyrium_core::atomic::is_valid_sha256_hex(&manifest.mihomo_sha256) {
        bail!("Invalid mihomo_sha256 in service manifest");
    }
    if let Some(ref sid) = manifest.owner_sid {
        if !is_valid_sid_string(sid) {
            bail!("Invalid owner_sid in service manifest");
        }
    }
    Ok(manifest)
}

/// Verify that `mihomo.exe` inside the admin-only service root matches the pinned SHA-256 manifest.
pub fn verify_manifest_and_mihomo(root: &Path) -> Result<(PathBuf, ServiceManifest)> {
    let manifest = load_manifest(root)?;
    let mihomo = root.join("mihomo.exe");
    let actual = qzyrium_core::atomic::sha256_file(&mihomo)?;
    if !actual.eq_ignore_ascii_case(&manifest.mihomo_sha256) {
        bail!(
            "Service mihomo.exe SHA-256 mismatch (expected {}, got {})",
            manifest.mihomo_sha256,
            actual
        );
    }
    Ok((mihomo, manifest))
}

/// Build SDDL string for the TUN Service Named Pipe:
/// protected DACL granting Full Access to SYSTEM & Administrators, and Read/Write ONLY to `owner_sid`.
/// Fails closed if `owner_sid` is missing or invalid.
pub fn pipe_sddl_for_owner(owner_sid: Option<&str>) -> Result<String> {
    let Some(sid) = owner_sid.filter(|s| is_valid_sid_string(s)) else {
        bail!("Missing or invalid owner_sid in service manifest; refusing fail-open pipe ACL");
    };
    Ok(format!("D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGW;;;{})", sid))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sid_validation_blocks_sddl_injection_and_well_known_groups() {
        assert!(is_valid_sid_string(
            "S-1-5-21-3623811015-3361044348-30300820-1013"
        ));
        assert!(!is_valid_sid_string("S-1-1-0"));
        assert!(!is_valid_sid_string("S-1-5-11"));
        assert!(!is_valid_sid_string("S-1-5-18"));
        assert!(!is_valid_sid_string("S-1-5-32-545"));
        assert!(!is_valid_sid_string("S-1-5-21-1-2-3"));
        assert!(!is_valid_sid_string("S-1-5-21-1)(A;;GA;;;WD"));
        assert!(!is_valid_sid_string("WD"));
        assert!(!is_valid_sid_string(""));
        assert!(pipe_sddl_for_owner(None).is_err());
        assert!(pipe_sddl_for_owner(Some("bad)(inject")).is_err());
        assert!(pipe_sddl_for_owner(Some("S-1-1-0")).is_err());
        assert_eq!(
            pipe_sddl_for_owner(Some("S-1-5-21-3623811015-3361044348-30300820-1013")).unwrap(),
            "D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGW;;;S-1-5-21-3623811015-3361044348-30300820-1013)"
        );
    }

    #[cfg(windows)]
    #[test]
    fn lock_admin_only_dir_rejects_reparse_points_and_junctions() {
        let base = std::env::temp_dir().join(format!(
            "qzyrium-security-reparse-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("service-root");
        let target = base.join("outside-target");
        let junction = root.join("junction-child");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(target.join("sentinel.txt"), b"keep-me").unwrap();

        let status = qzyrium_core::process::hidden_std_command(
            qzyrium_core::process::system32_binary("cmd.exe"),
        )
        .args([
            "/C",
            "mklink",
            "/J",
            &junction.to_string_lossy(),
            &target.to_string_lossy(),
        ])
        .status()
        .expect("invoke mklink /J");
        assert!(status.success(), "mklink /J failed: {status}");

        // Direct root junction must be rejected before applying ACLs.
        let root_err = lock_admin_only_dir(&junction).unwrap_err();
        assert!(
            root_err.to_string().contains("reparse point / junction"),
            "unexpected root error: {root_err:#}"
        );

        // Child junction inside directory must fail closed (never skipped).
        let child_err =
            walk_dir_entries_rejecting_reparse(&root, 32, |child| Ok(child.is_dir())).unwrap_err();
        assert!(
            child_err
                .to_string()
                .contains("Refusing to leave reparse point / junction inside service dir"),
            "unexpected child error: {child_err:#}"
        );

        // When elevated, the full lock_admin_only_dir must also fail closed on the child junction.
        if is_elevated() {
            let full_err = lock_admin_only_dir(&root).unwrap_err();
            assert!(
                full_err.to_string().contains("reparse point / junction"),
                "unexpected lock_admin_only_dir error: {full_err:#}"
            );
        }

        // Remove junction without following into outside target.
        std::fs::remove_dir(&junction).unwrap();
        assert!(target.join("sentinel.txt").is_file());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[cfg(windows)]
    #[test]
    fn program_files_has_admin_only_ntfs_acl_ignoring_inherit_only_aces() {
        let pf = Path::new(r"C:\Program Files");
        if pf.exists() {
            assert!(
                acl::has_admin_only_ntfs_acl(pf),
                r"C:\Program Files should pass admin-only NTFS ACL check"
            );
        }
    }
}
