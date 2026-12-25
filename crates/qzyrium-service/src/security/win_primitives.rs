#[cfg(windows)]
use anyhow::Context;
use anyhow::{bail, Result};
#[cfg(windows)]
use std::path::Path;
use std::sync::OnceLock;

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
        ShellExecuteExW(&mut info).with_context(|| {
            format!("UAC prompt cancelled or failed to launch {}", exe.display())
        })?;
        if info.hProcess.is_invalid() {
            bail!("Windows did not return an elevated process handle");
        }
        Ok(OwnedHandle::from_raw_handle(info.hProcess.0))
    }
}

/// Convert a Windows `PSID` to its string form (e.g. `S-1-5-18`), freeing the Win32 buffer unconditionally.
#[cfg(windows)]
pub(crate) fn sid_to_string(sid: windows::Win32::Security::PSID) -> Option<String> {
    use windows::core::PWSTR;
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Authorization::ConvertSidToStringSidW;

    if sid.0.is_null() {
        return None;
    }
    let mut pwstr = PWSTR::null();
    if unsafe { ConvertSidToStringSidW(sid, &mut pwstr) }.is_err() || pwstr.is_null() {
        return None;
    }
    let out = unsafe { pwstr.to_string() }.ok();
    unsafe {
        let _ = LocalFree(HLOCAL(pwstr.0 as *mut _));
    }
    out
}

/// Return the current process token's user SID string (e.g. `S-1-5-21-...`).
#[cfg(windows)]
pub fn current_user_sid_string() -> Result<String> {
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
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
        let sid = sid_to_string(token_user.User.Sid)
            .context("ConvertSidToStringSidW or UTF-16 SID conversion failed")?;
        if !super::is_valid_sid_string(&sid) {
            bail!("Unexpected SID format: {}", sid);
        }
        Ok(sid)
    }
}

#[cfg(not(windows))]
pub fn current_user_sid_string() -> Result<String> {
    bail!("Windows SID is unavailable on this platform")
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
