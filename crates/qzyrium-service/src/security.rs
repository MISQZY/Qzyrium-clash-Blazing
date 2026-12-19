use crate::protocol::ServiceManifest;
use anyhow::{bail, Context, Result};
use sha2::{Digest, Sha256};
use std::io::Read;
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

/// Return the validated Windows system drive prefix (e.g. `"C:"`), defaulting to `"C:"`.
pub fn system_drive() -> String {
    #[cfg(windows)]
    {
        std::env::var_os("SystemDrive")
            .and_then(|v| v.into_string().ok())
            .filter(|s| s.len() == 2 && s.as_bytes()[0].is_ascii_alphabetic() && s.ends_with(':'))
            .unwrap_or_else(|| "C:".to_string())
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

/// Validate a Windows SID string (`S-1-...`) strictly to prevent SDDL injection.
pub fn is_valid_sid_string(sid: &str) -> bool {
    let Some(rest) = sid.strip_prefix("S-1-") else {
        return false;
    };
    !rest.is_empty()
        && rest.len() <= 128
        && rest
            .split('-')
            .all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()))
}

/// Compute lowercase hex SHA-256 of a file using streaming reads.
pub fn sha256_file(path: &Path) -> Result<String> {
    let mut file = std::fs::File::open(path)
        .with_context(|| format!("Failed to open {} for hashing", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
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
    let actual = sha256_file(&mihomo)?;
    if !actual.eq_ignore_ascii_case(&manifest.mihomo_sha256) {
        bail!(
            "Service mihomo.exe SHA-256 mismatch (expected {}, got {})",
            manifest.mihomo_sha256,
            actual
        );
    }
    Ok((mihomo, manifest))
}

/// Return the current process token's user SID string (e.g. `S-1-5-21-...`).
#[cfg(windows)]
pub fn current_user_sid_string() -> Result<String> {
    use windows::core::PWSTR;
    use windows::Win32::Foundation::{CloseHandle, LocalFree, HANDLE, HLOCAL};
    use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
    use windows::Win32::Security::{GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER};
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)
            .context("OpenProcessToken failed")?;
        let mut needed = 0u32;
        let _ = GetTokenInformation(token, TokenUser, None, 0, &mut needed);
        if needed == 0 {
            let _ = CloseHandle(token);
            bail!("GetTokenInformation(TokenUser) returned 0 length");
        }
        // Allocate properly aligned buffer (usize alignment >= TOKEN_USER alignment).
        let words = (needed as usize).div_ceil(std::mem::size_of::<usize>());
        let mut buf = vec![0usize; words];
        let res = GetTokenInformation(
            token,
            TokenUser,
            Some(buf.as_mut_ptr() as *mut _),
            (words * std::mem::size_of::<usize>()) as u32,
            &mut needed,
        );
        let _ = CloseHandle(token);
        res.context("GetTokenInformation(TokenUser) failed")?;
        let token_user = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut sid_ptr = PWSTR::null();
        ConvertSidToStringSidW(token_user.User.Sid, &mut sid_ptr)
            .context("ConvertSidToStringSidW failed")?;
        let sid = sid_ptr.to_string().context("Invalid UTF-16 SID")?;
        let _ = LocalFree(HLOCAL(sid_ptr.0 as *mut _));
        if !is_valid_sid_string(&sid) {
            bail!("Unexpected SID format: {}", sid);
        }
        Ok(sid)
    }
}

#[cfg(not(windows))]
pub fn current_user_sid_string() -> Result<String> {
    bail!("Windows SID is unavailable on this platform")
}

/// Reject NTFS reparse points / junctions on security-critical service directories.
#[cfg(windows)]
pub fn reject_reparse_point(path: &Path) -> Result<()> {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;

    if let Ok(meta) = std::fs::symlink_metadata(path) {
        if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            bail!(
                "Refusing to use reparse point / junction at {}",
                path.display()
            );
        }
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn reject_reparse_point(_path: &Path) -> Result<()> {
    Ok(())
}

/// Create directory (if missing), verify on the open handle that it is NOT an NTFS reparse point
/// (eliminating path-based TOCTOU), transfer NTFS ownership to `Administrators` (`O:BA`) so a
/// pre-creating standard user loses implicit `WRITE_DAC`, and apply a protected admin-only DACL:
/// `SYSTEM: Full`, `Administrators: Full`, inheritance disabled.
#[cfg(windows)]
pub fn lock_admin_only_dir(path: &Path) -> Result<()> {
    use windows::core::HSTRING;
    use windows::Win32::Foundation::{CloseHandle, LocalFree, BOOL, HLOCAL};
    use windows::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SetSecurityInfo, SDDL_REVISION_1,
        SE_FILE_OBJECT,
    };
    use windows::Win32::Security::{
        GetSecurityDescriptorDacl, GetSecurityDescriptorOwner, ACL, DACL_SECURITY_INFORMATION,
        OWNER_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR,
        PSID,
    };
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };

    if let Some(parent) = path.parent() {
        reject_reparse_point(parent)?;
    }
    reject_reparse_point(path)?;
    std::fs::create_dir_all(path)
        .with_context(|| format!("Failed to create directory {}", path.display()))?;

    // Owner: Built-in Administrators (BA); Protected DACL: SYSTEM Full, Built-in Admins Full
    let sddl = HSTRING::from("O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)");
    let mut sd = PSECURITY_DESCRIPTOR::default();
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            &sddl,
            SDDL_REVISION_1,
            &mut sd,
            None,
        )
        .context("ConvertStringSecurityDescriptorToSecurityDescriptorW failed")?;

        let mut owner_sid = PSID::default();
        let mut owner_defaulted = BOOL(0);
        let owner_res = GetSecurityDescriptorOwner(sd, &mut owner_sid, &mut owner_defaulted);
        let mut dacl_present = BOOL(0);
        let mut dacl_defaulted = BOOL(0);
        let mut dacl: *mut ACL = std::ptr::null_mut();
        let dacl_res =
            GetSecurityDescriptorDacl(sd, &mut dacl_present, &mut dacl, &mut dacl_defaulted);
        if owner_res.is_err()
            || owner_sid.0.is_null()
            || dacl_res.is_err()
            || !dacl_present.as_bool()
            || dacl.is_null()
        {
            let _ = LocalFree(HLOCAL(sd.0));
            bail!("Failed to extract owner SID or DACL from SDDL");
        }

        // Open directory handle without following reparse points (READ_CONTROL | WRITE_DAC | WRITE_OWNER)
        const ACCESS_RIGHTS: u32 = 0x0002_0000 | 0x0004_0000 | 0x0008_0000;
        let path_h = HSTRING::from(path.as_os_str());
        let handle = match CreateFileW(
            &path_h,
            ACCESS_RIGHTS,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            None,
        ) {
            Ok(h) => h,
            Err(e) => {
                let _ = LocalFree(HLOCAL(sd.0));
                bail!("CreateFileW failed on {}: {}", path.display(), e);
            }
        };

        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        if let Err(e) = GetFileInformationByHandle(handle, &mut info) {
            let _ = CloseHandle(handle);
            let _ = LocalFree(HLOCAL(sd.0));
            bail!(
                "GetFileInformationByHandle failed on {}: {}",
                path.display(),
                e
            );
        }
        if (info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT.0) != 0 {
            let _ = CloseHandle(handle);
            let _ = LocalFree(HLOCAL(sd.0));
            bail!(
                "Refusing to lock reparse point / junction at {}",
                path.display()
            );
        }

        let err = SetSecurityInfo(
            handle,
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION
                | DACL_SECURITY_INFORMATION
                | PROTECTED_DACL_SECURITY_INFORMATION,
            owner_sid,
            None,
            Some(dacl),
            None,
        );
        let _ = CloseHandle(handle);
        let _ = LocalFree(HLOCAL(sd.0));
        if err.is_err() {
            bail!("SetSecurityInfo failed on {}: {:?}", path.display(), err);
        }
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn lock_admin_only_dir(path: &Path) -> Result<()> {
    std::fs::create_dir_all(path)?;
    Ok(())
}

/// Check if `path` resides on a local NTFS volume under an admin-protected root
/// (`%ProgramFiles%`, `%ProgramFiles(x86)%`, or `%ProgramData%\Qzyrium\service`) with no reparse escapes.
#[cfg(windows)]
pub fn is_path_admin_protected(path: &Path) -> bool {
    let Ok(canonical) = std::fs::canonicalize(path) else {
        return false;
    };
    let clean = canonical
        .to_string_lossy()
        .trim_start_matches(r"\\?\")
        .to_ascii_lowercase();
    if clean.starts_with(r"\\") || clean.starts_with("unc\\") {
        return false;
    }
    let system_drive = system_drive().to_ascii_lowercase();

    let allowed_roots = [
        format!(r"{}\program files\", system_drive),
        format!(r"{}\program files (x86)\", system_drive),
        format!(r"{}\programdata\qzyrium\service\", system_drive),
    ];
    allowed_roots.iter().any(|root| clean.starts_with(root))
}

#[cfg(not(windows))]
pub fn is_path_admin_protected(_path: &Path) -> bool {
    false
}

/// Reusable Win32 Job Object configured with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`,
/// ensuring assigned child processes terminate automatically if the parent crashes or exits.
pub struct KillOnCloseJob {
    #[cfg(windows)]
    handle: std::os::windows::io::OwnedHandle,
}

impl KillOnCloseJob {
    pub fn new() -> Result<Self> {
        #[cfg(windows)]
        unsafe {
            use std::os::windows::io::{FromRawHandle, OwnedHandle};
            use windows::core::PCWSTR;
            use windows::Win32::System::JobObjects::{
                CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
                JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            };

            let raw = CreateJobObjectW(None, PCWSTR::null())
                .context("Failed to create Windows Job Object")?;
            let handle = OwnedHandle::from_raw_handle(raw.0);
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(
                raw,
                JobObjectExtendedLimitInformation,
                &limits as *const _ as *const _,
                std::mem::size_of_val(&limits) as u32,
            )
            .context("Failed to configure Windows Job Object")?;
            Ok(Self { handle })
        }
        #[cfg(not(windows))]
        {
            Ok(Self {})
        }
    }

    pub fn assign_child(&self, child: &tokio::process::Child) -> Result<()> {
        #[cfg(windows)]
        {
            use std::os::windows::io::AsRawHandle;
            use windows::Win32::Foundation::HANDLE;
            use windows::Win32::System::JobObjects::AssignProcessToJobObject;

            let process = child
                .raw_handle()
                .context("Child process handle unavailable")?;
            unsafe {
                AssignProcessToJobObject(HANDLE(self.handle.as_raw_handle()), HANDLE(process))
                    .context("AssignProcessToJobObject failed")?;
            }
            Ok(())
        }
        #[cfg(not(windows))]
        {
            let _ = child;
            Ok(())
        }
    }
}

/// Build SDDL string for the TUN Service Named Pipe:
/// grants Full Access to SYSTEM & Administrators, and Read/Write ONLY to `owner_sid` (or Interactive Users).
pub fn pipe_sddl_for_owner(owner_sid: Option<&str>) -> String {
    match owner_sid.filter(|s| is_valid_sid_string(s)) {
        Some(sid) => format!("D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGW;;;{})", sid),
        None => "D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGW;;;IU)".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sid_validation_blocks_sddl_injection() {
        assert!(is_valid_sid_string("S-1-5-21-3623811015-3361044348-30300820-1013"));
        assert!(!is_valid_sid_string("S-1-5-21-1)(A;;GA;;;WD"));
        assert!(!is_valid_sid_string("WD"));
        assert!(!is_valid_sid_string(""));
        assert_eq!(
            pipe_sddl_for_owner(Some("bad)(inject")),
            "D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGW;;;IU)"
        );
    }
}
