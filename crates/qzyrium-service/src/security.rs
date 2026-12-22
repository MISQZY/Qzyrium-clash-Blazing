use crate::protocol::ServiceManifest;
use anyhow::{bail, Context, Result};
pub use qzyrium_core::atomic::sha256_file;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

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

/// RAII wrapper around a Win32 self-relative `PSECURITY_DESCRIPTOR` allocated by
/// `ConvertStringSecurityDescriptorToSecurityDescriptorW` and freed via `LocalFree`.
#[cfg(windows)]
pub struct OwnedSecurityDescriptor {
    sd: windows::Win32::Security::PSECURITY_DESCRIPTOR,
}

#[cfg(windows)]
unsafe impl Send for OwnedSecurityDescriptor {}
#[cfg(windows)]
unsafe impl Sync for OwnedSecurityDescriptor {}

#[cfg(windows)]
impl OwnedSecurityDescriptor {
    pub fn from_sddl(sddl: &str) -> Result<Self> {
        use windows::core::HSTRING;
        use windows::Win32::Security::Authorization::{
            ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
        };
        use windows::Win32::Security::PSECURITY_DESCRIPTOR;

        let sddl_h = HSTRING::from(sddl);
        let mut sd = PSECURITY_DESCRIPTOR::default();
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                &sddl_h,
                SDDL_REVISION_1,
                &mut sd,
                None,
            )
            .context("ConvertStringSecurityDescriptorToSecurityDescriptorW failed")?;
        }
        if sd.0.is_null() {
            bail!("ConvertStringSecurityDescriptorToSecurityDescriptorW returned null descriptor");
        }
        Ok(Self { sd })
    }

    pub fn as_raw(&self) -> windows::Win32::Security::PSECURITY_DESCRIPTOR {
        self.sd
    }

    /// Construct a non-inheritable `SECURITY_ATTRIBUTES` pointing into this descriptor.
    /// Caller must keep `&self` alive for as long as the returned `SECURITY_ATTRIBUTES` is used.
    pub fn security_attributes(&self) -> windows::Win32::Security::SECURITY_ATTRIBUTES {
        windows::Win32::Security::SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<windows::Win32::Security::SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.sd.0,
            bInheritHandle: false.into(),
        }
    }
}

#[cfg(windows)]
impl Drop for OwnedSecurityDescriptor {
    fn drop(&mut self) {
        if !self.sd.0.is_null() {
            unsafe {
                let _ = windows::Win32::Foundation::LocalFree(windows::Win32::Foundation::HLOCAL(
                    self.sd.0,
                ));
            }
        }
    }
}

/// RAII guard initializing COM STA (`COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE`)
/// as recommended by Microsoft before calling `ShellExecuteExW`.
#[cfg(windows)]
pub struct ComStaGuard(bool);

#[cfg(windows)]
impl ComStaGuard {
    pub fn init() -> Self {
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

#[cfg(windows)]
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

/// Launch `exe` with UAC elevation (`ShellExecuteExW` `"runas"`) under an initialized COM STA
/// apartment and return the child's owned process handle.
#[cfg(windows)]
pub fn spawn_elevated_process(
    exe: &Path,
    args: &str,
    show: i32,
) -> Result<std::os::windows::io::OwnedHandle> {
    use std::os::windows::io::{FromRawHandle, OwnedHandle};
    use windows::core::{w, HSTRING, PCWSTR};
    use windows::Win32::UI::Shell::{
        ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
    };

    let _com = ComStaGuard::init();
    let file = HSTRING::from(exe.as_os_str());
    let params = HSTRING::from(args);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        nShow: show,
        ..Default::default()
    };
    unsafe {
        ShellExecuteExW(&mut info)
            .with_context(|| format!("UAC prompt cancelled or failed to launch {}", exe.display()))?;
        if info.hProcess.is_invalid() {
            bail!("Windows did not return an elevated process handle");
        }
        Ok(OwnedHandle::from_raw_handle(info.hProcess.0))
    }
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
/// `SYSTEM: Full`, `Administrators: Full`, inheritance disabled. Also recursively locks any
/// pre-existing non-reparse children so attacker-seeded files cannot keep attacker ACLs.
#[cfg(windows)]
pub fn lock_admin_only_dir(path: &Path) -> Result<()> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows::core::HSTRING;
    use windows::Win32::Foundation::{BOOL, HANDLE};
    use windows::Win32::Security::Authorization::{SetSecurityInfo, SE_FILE_OBJECT};
    use windows::Win32::Security::{
        GetSecurityDescriptorDacl, GetSecurityDescriptorOwner, ACL, DACL_SECURITY_INFORMATION,
        OWNER_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION, PSID,
    };
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
        FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
        OPEN_EXISTING,
    };

    unsafe fn extract_owner_and_dacl(sd: &OwnedSecurityDescriptor) -> Result<(PSID, *mut ACL)> {
        let mut owner_sid = PSID::default();
        let mut owner_defaulted = BOOL(0);
        let owner_res =
            GetSecurityDescriptorOwner(sd.as_raw(), &mut owner_sid, &mut owner_defaulted);
        let mut dacl_present = BOOL(0);
        let mut dacl_defaulted = BOOL(0);
        let mut dacl: *mut ACL = std::ptr::null_mut();
        let dacl_res = GetSecurityDescriptorDacl(
            sd.as_raw(),
            &mut dacl_present,
            &mut dacl,
            &mut dacl_defaulted,
        );
        if owner_res.is_err()
            || owner_sid.0.is_null()
            || dacl_res.is_err()
            || !dacl_present.as_bool()
            || dacl.is_null()
        {
            bail!("Failed to extract owner SID or DACL from SDDL");
        }
        Ok((owner_sid, dacl))
    }

    unsafe fn apply_admin_only_security(
        target: &Path,
        owner_sid: PSID,
        dir_dacl: *mut ACL,
        file_dacl: *mut ACL,
        is_root: bool,
    ) -> Result<bool> {
        // Open handle without following reparse points (READ_CONTROL | WRITE_DAC | WRITE_OWNER)
        const ACCESS_RIGHTS: u32 = 0x0002_0000 | 0x0004_0000 | 0x0008_0000;
        let path_h = HSTRING::from(target.as_os_str());
        let raw_handle = CreateFileW(
            &path_h,
            ACCESS_RIGHTS,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            None,
        )
        .with_context(|| format!("CreateFileW failed on {}", target.display()))?;
        let owned = OwnedHandle::from_raw_handle(raw_handle.0);
        let handle = HANDLE(owned.as_raw_handle());

        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        GetFileInformationByHandle(handle, &mut info)
            .with_context(|| format!("GetFileInformationByHandle failed on {}", target.display()))?;
        if (info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT.0) != 0 {
            if is_root {
                bail!(
                    "Refusing to lock reparse point / junction at {}",
                    target.display()
                );
            }
            bail!(
                "Refusing to leave reparse point / junction inside service dir: {}",
                target.display()
            );
        }

        let is_dir = (info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0) != 0;
        let dacl = if is_dir { dir_dacl } else { file_dacl };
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
        if err.is_err() {
            bail!("SetSecurityInfo failed on {}: {:?}", target.display(), err);
        }
        Ok(is_dir)
    }

    if let Some(parent) = path.parent() {
        reject_reparse_point(parent)?;
    }
    reject_reparse_point(path)?;
    std::fs::create_dir_all(path)
        .with_context(|| format!("Failed to create directory {}", path.display()))?;

    // Owner: Built-in Administrators (BA); Protected DACL: SYSTEM Full, Built-in Admins Full
    let dir_sd = OwnedSecurityDescriptor::from_sddl("O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)")?;
    let file_sd = OwnedSecurityDescriptor::from_sddl("O:BAD:P(A;;FA;;;SY)(A;;FA;;;BA)")?;

    unsafe {
        let (owner_sid, dir_dacl) = extract_owner_and_dacl(&dir_sd)?;
        let (_, file_dacl) = extract_owner_and_dacl(&file_sd)?;

        apply_admin_only_security(path, owner_sid, dir_dacl, file_dacl, true)?;

        const MAX_DEPTH: usize = 32;
        walk_dir_entries_rejecting_reparse(path, MAX_DEPTH, |child| {
            apply_admin_only_security(child, owner_sid, dir_dacl, file_dacl, false)
        })?;
    }
    Ok(())
}

#[cfg(windows)]
fn walk_dir_entries_rejecting_reparse(
    root: &Path,
    max_depth: usize,
    mut on_entry: impl FnMut(&Path) -> Result<bool>,
) -> Result<()> {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;

    let mut stack = vec![(root.to_path_buf(), 0usize)];
    while let Some((cur_dir, depth)) = stack.pop() {
        if depth >= max_depth {
            continue;
        }
        let entries = std::fs::read_dir(&cur_dir)
            .with_context(|| format!("Failed to enumerate directory {}", cur_dir.display()))?;
        for entry in entries {
            let entry = entry.with_context(|| {
                format!("Failed to read directory entry in {}", cur_dir.display())
            })?;
            let child = entry.path();
            if let Ok(meta) = std::fs::symlink_metadata(&child) {
                if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
                    bail!(
                        "Refusing to leave reparse point / junction inside service dir: {}",
                        child.display()
                    );
                }
            }
            if on_entry(&child)? {
                stack.push((child, depth + 1));
            }
        }
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn lock_admin_only_dir(path: &Path) -> Result<()> {
    std::fs::create_dir_all(path)?;
    Ok(())
}

/// Check if a path's NTFS security descriptor has an admin owner (SYSTEM, Administrators,
/// or TrustedInstaller) and grants no write/modify/delete/WRITE_DAC/WRITE_OWNER access to
/// non-admin principals.
#[cfg(windows)]
fn has_admin_only_ntfs_acl(path: &Path) -> bool {
    use std::ffi::c_void;
    use windows::core::HSTRING;
    use windows::Win32::Security::Authorization::{
        ConvertSidToStringSidW, GetNamedSecurityInfoW, SE_FILE_OBJECT,
    };
    use windows::Win32::Security::{
        GetAce, GetAclInformation, AclSizeInformation, ACCESS_ALLOWED_ACE,
        ACL, ACL_SIZE_INFORMATION, DACL_SECURITY_INFORMATION,
        OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID,
    };
    const ACCESS_ALLOWED_ACE_TYPE: u8 = 0;

    #[link(name = "kernel32")]
    extern "system" {
        fn LocalFree(hmem: *mut c_void) -> *mut c_void;
    }

    fn sid_to_string(sid: PSID) -> Option<String> {
        if sid.0.is_null() {
            return None;
        }
        let mut pwstr = windows::core::PWSTR::null();
        if unsafe { ConvertSidToStringSidW(sid, &mut pwstr) }.is_err() || pwstr.is_null() {
            return None;
        }
        let out = unsafe { pwstr.to_string() }.ok();
        unsafe {
            LocalFree(pwstr.0 as *mut c_void);
        }
        out
    }

    fn is_trusted_admin_sid(sid: &str) -> bool {
        sid == "S-1-5-18"
            || sid == "S-1-5-32-544"
            || sid == "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464"
    }

    // Write/modify/delete/DAC/owner bits that allow tampering with an executable or directory.
    const DANGEROUS_WRITE_MASK: u32 = 0x0002 // FILE_WRITE_DATA / FILE_ADD_FILE
        | 0x0004 // FILE_APPEND_DATA / FILE_ADD_SUBDIRECTORY
        | 0x0040 // FILE_DELETE_CHILD
        | 0x0001_0000 // DELETE
        | 0x0004_0000 // WRITE_DAC
        | 0x0008_0000 // WRITE_OWNER
        | 0x4000_0000 // GENERIC_WRITE
        | 0x1000_0000; // GENERIC_ALL

    let path_h = HSTRING::from(path.as_os_str());
    let mut owner_sid = PSID::default();
    let mut dacl: *mut ACL = std::ptr::null_mut();
    let mut sd = PSECURITY_DESCRIPTOR::default();
    let res = unsafe {
        GetNamedSecurityInfoW(
            &path_h,
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            Some(&mut owner_sid),
            None,
            Some(&mut dacl),
            None,
            &mut sd,
        )
    };
    if res.is_err() || sd.0.is_null() {
        return false;
    }

    let ok = (|| {
        let Some(owner_str) = sid_to_string(owner_sid) else {
            return false;
        };
        if !is_trusted_admin_sid(&owner_str) {
            return false;
        }
        if dacl.is_null() {
            // NULL DACL grants Everyone full control.
            return false;
        }
        let mut size_info = ACL_SIZE_INFORMATION::default();
        if unsafe {
            GetAclInformation(
                dacl,
                &mut size_info as *mut _ as *mut c_void,
                std::mem::size_of::<ACL_SIZE_INFORMATION>() as u32,
                AclSizeInformation,
            )
        }
        .is_err()
        {
            return false;
        }
        for idx in 0..size_info.AceCount {
            let mut ace_ptr: *mut c_void = std::ptr::null_mut();
            if unsafe { GetAce(dacl, idx, &mut ace_ptr) }.is_err() || ace_ptr.is_null() {
                return false;
            }
            let ace = unsafe { &*(ace_ptr as *const ACCESS_ALLOWED_ACE) };
            if ace.Header.AceType == ACCESS_ALLOWED_ACE_TYPE && (ace.Mask & DANGEROUS_WRITE_MASK) != 0 {
                let ace_sid = PSID(&ace.SidStart as *const u32 as *mut c_void);
                let Some(sid_str) = sid_to_string(ace_sid) else {
                    return false;
                };
                if !is_trusted_admin_sid(&sid_str) {
                    return false;
                }
            }
        }
        true
    })();

    unsafe {
        LocalFree(sd.0);
    }
    ok
}

/// Check if `path` resides on a local NTFS volume under an admin-protected root
/// (`%ProgramFiles%`, `%ProgramFiles(x86)%`, or `%ProgramData%\Qzyrium\service`) with no reparse escapes
/// and verified NTFS owner/DACL protections.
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
    if !allowed_roots.iter().any(|root| clean.starts_with(root)) {
        return false;
    }
    if !has_admin_only_ntfs_acl(&canonical) {
        return false;
    }
    if let Some(parent) = canonical.parent() {
        if !has_admin_only_ntfs_acl(parent) {
            return false;
        }
    }
    true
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

static GLOBAL_JOB: OnceLock<Result<KillOnCloseJob, String>> = OnceLock::new();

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

    /// Lazily initialize and return the process-wide `KillOnCloseJob`.
    pub fn global() -> Result<&'static Self> {
        GLOBAL_JOB
            .get_or_init(|| Self::new().map_err(|e| format!("{e:#}")))
            .as_ref()
            .map_err(|e| anyhow::anyhow!("{e}"))
    }

    /// Assign `child` to the process-wide `KillOnCloseJob`.
    pub fn assign_global(child: &tokio::process::Child) -> Result<()> {
        Self::global()?.assign_child(child)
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
        assert!(is_valid_sid_string("S-1-5-21-3623811015-3361044348-30300820-1013"));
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
        let child_err = walk_dir_entries_rejecting_reparse(&root, 32, |child| {
            Ok(child.is_dir())
        })
        .unwrap_err();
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
}
