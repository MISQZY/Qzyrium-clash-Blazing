#[cfg(windows)]
use super::system_drive;
#[cfg(windows)]
use super::OwnedSecurityDescriptor;
#[cfg(windows)]
use anyhow::bail;
#[cfg(windows)]
use anyhow::Context;
use anyhow::Result;
use std::path::Path;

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
        GetFileInformationByHandle(handle, &mut info).with_context(|| {
            format!("GetFileInformationByHandle failed on {}", target.display())
        })?;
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
pub(super) fn walk_dir_entries_rejecting_reparse(
    root: &Path,
    max_depth: usize,
    mut on_entry: impl FnMut(&Path) -> Result<bool>,
) -> Result<()> {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;

    let mut stack = vec![(root.to_path_buf(), 0usize)];
    while let Some((cur_dir, depth)) = stack.pop() {
        if depth >= max_depth {
            bail!(
                "Service directory exceeds maximum safe depth ({max_depth}): {}",
                cur_dir.display()
            );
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
pub(super) fn has_admin_only_ntfs_acl(path: &Path) -> bool {
    use super::win_primitives::sid_to_string;
    use std::ffi::c_void;
    use windows::core::HSTRING;
    use windows::Win32::Security::Authorization::{GetNamedSecurityInfoW, SE_FILE_OBJECT};
    use windows::Win32::Security::{
        AclSizeInformation, GetAce, GetAclInformation, ACCESS_ALLOWED_ACE, ACE_HEADER, ACL,
        ACL_SIZE_INFORMATION, DACL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION,
        PSECURITY_DESCRIPTOR, PSID,
    };
    const ACCESS_ALLOWED_ACE_TYPE: u8 = 0;
    const ACCESS_ALLOWED_OBJECT_ACE_TYPE: u8 = 5;
    const ACCESS_ALLOWED_CALLBACK_ACE_TYPE: u8 = 9;
    const ACCESS_ALLOWED_CALLBACK_OBJECT_ACE_TYPE: u8 = 11;

    #[link(name = "kernel32")]
    extern "system" {
        fn LocalFree(hmem: *mut c_void) -> *mut c_void;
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
        const INHERIT_ONLY_ACE: u8 = 0x08;
        for idx in 0..size_info.AceCount {
            let mut ace_ptr: *mut c_void = std::ptr::null_mut();
            if unsafe { GetAce(dacl, idx, &mut ace_ptr) }.is_err() || ace_ptr.is_null() {
                return false;
            }
            let header = unsafe { &*(ace_ptr as *const ACE_HEADER) };
            // Skip inherit-only ACEs (e.g. CREATOR OWNER on C:\Program Files\) that do not
            // grant access on this object itself.
            if (header.AceFlags & INHERIT_ONLY_ACE) != 0 {
                continue;
            }
            match header.AceType {
                ACCESS_ALLOWED_ACE_TYPE | ACCESS_ALLOWED_CALLBACK_ACE_TYPE => {
                    let ace = unsafe { &*(ace_ptr as *const ACCESS_ALLOWED_ACE) };
                    if (ace.Mask & DANGEROUS_WRITE_MASK) != 0 {
                        let ace_sid = PSID(&ace.SidStart as *const u32 as *mut c_void);
                        let Some(sid_str) = sid_to_string(ace_sid) else {
                            return false;
                        };
                        if !is_trusted_admin_sid(&sid_str) {
                            return false;
                        }
                    }
                }
                ACCESS_ALLOWED_OBJECT_ACE_TYPE | ACCESS_ALLOWED_CALLBACK_OBJECT_ACE_TYPE => {
                    // Fail closed on object/callback-object allow ACEs.
                    return false;
                }
                _ => {}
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
    let Some(matched_root) = allowed_roots
        .iter()
        .find(|root| clean.starts_with(root.as_str()))
    else {
        return false;
    };
    let root_path = Path::new(matched_root.trim_end_matches('\\'));
    if !has_admin_only_ntfs_acl(&canonical) {
        return false;
    }
    // Verify every intermediate ancestor up to the matched allowed root so an attacker-writable
    // parent directory cannot rename/replace the protected subtree.
    let mut cur = canonical.parent();
    while let Some(dir) = cur {
        let dir_clean = dir
            .to_string_lossy()
            .trim_start_matches(r"\\?\")
            .trim_end_matches('\\')
            .to_ascii_lowercase();
        let root_clean = root_path
            .to_string_lossy()
            .trim_end_matches('\\')
            .to_ascii_lowercase();
        if dir_clean.len() < root_clean.len() {
            break;
        }
        if !has_admin_only_ntfs_acl(dir) {
            return false;
        }
        if dir_clean == root_clean {
            break;
        }
        cur = dir.parent();
    }
    let service_root = format!(r"{}\programdata\qzyrium\service\", system_drive);
    if matched_root == &service_root {
        let parent_dir = format!(r"{}\programdata\qzyrium", system_drive);
        if !has_admin_only_ntfs_acl(Path::new(&parent_dir)) {
            return false;
        }
    }
    true
}

#[cfg(not(windows))]
pub fn is_path_admin_protected(_path: &Path) -> bool {
    false
}
