use crate::protocol::{CoreHandleInfo, ServiceRequest, ServiceResponse, ServiceStatus};
use anyhow::{bail, Result};
use qzyrium_core::models::CustomRuleItem;
use serde_json::Value;
use std::time::Duration;

#[cfg(windows)]
fn verify_pipe_server_is_privileged(
    client: &tokio::net::windows::named_pipe::NamedPipeClient,
) -> Result<()> {
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle;
    use windows::core::HSTRING;
    use windows::Win32::Foundation::{CloseHandle, LocalFree, HANDLE, HLOCAL};
    use windows::Win32::Security::Authorization::{GetSecurityInfo, SE_KERNEL_OBJECT};
    use windows::Win32::Security::{
        CheckTokenMembership, DuplicateToken, GetTokenInformation, SecurityIdentification,
        TokenElevation, TokenUser, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID,
        TOKEN_DUPLICATE, TOKEN_ELEVATION, TOKEN_QUERY, TOKEN_USER,
    };
    use windows::Win32::System::Services::{
        CloseServiceHandle, OpenSCManagerW, OpenServiceW, QueryServiceStatusEx, SC_HANDLE,
        SC_MANAGER_CONNECT, SC_STATUS_PROCESS_INFO, SERVICE_QUERY_STATUS, SERVICE_RUNNING,
        SERVICE_STATUS_PROCESS,
    };
    use windows::Win32::System::Threading::{
        OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    #[link(name = "kernel32")]
    extern "system" {
        fn GetNamedPipeServerProcessId(pipe: HANDLE, server_process_id: *mut u32) -> i32;
    }

    #[link(name = "advapi32")]
    extern "system" {
        fn CreateWellKnownSid(
            well_known_sid_type: u32,
            domain_sid: PSID,
            sid: *mut c_void,
            cb_sid: *mut u32,
        ) -> i32;
    }

    const WIN_BUILTIN_ADMINISTRATORS_SID: u32 = 26;

    struct OwnedHandle(HANDLE);
    impl Drop for OwnedHandle {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }

    struct OwnedScHandle(SC_HANDLE);
    impl Drop for OwnedScHandle {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseServiceHandle(self.0);
            }
        }
    }

    use crate::security::sid_to_string;

    let raw_pipe = HANDLE(client.as_raw_handle());

    // Tier 1: Verify the pipe kernel object's own owner SID (works from non-elevated clients).
    let mut owner_sid = PSID::default();
    let mut sd = PSECURITY_DESCRIPTOR::default();
    let sec_err = unsafe {
        GetSecurityInfo(
            raw_pipe,
            SE_KERNEL_OBJECT,
            OWNER_SECURITY_INFORMATION,
            Some(&mut owner_sid),
            None,
            None,
            None,
            Some(&mut sd),
        )
    };
    if sec_err.is_ok() && !sd.0.is_null() {
        let owner_sid_str = if !owner_sid.0.is_null() {
            sid_to_string(owner_sid)
        } else {
            None
        };
        unsafe {
            let _ = LocalFree(HLOCAL(sd.0));
        }
        if matches!(owner_sid_str.as_deref(), Some("S-1-5-18" | "S-1-5-32-544")) {
            return Ok(());
        }
    }

    let mut server_pid: u32 = 0;
    if unsafe { GetNamedPipeServerProcessId(raw_pipe, &mut server_pid) } == 0 || server_pid == 0 {
        bail!("Failed to determine named pipe server process ID");
    }

    // Tier 2: Match pipe server PID against the running Windows SCM service PID (unprivileged safe).
    if let Ok(scm_raw) = unsafe { OpenSCManagerW(None, None, SC_MANAGER_CONNECT) } {
        let scm = OwnedScHandle(scm_raw);
        let svc_name = HSTRING::from(crate::protocol::SERVICE_NAME);
        if let Ok(svc_raw) = unsafe { OpenServiceW(scm.0, &svc_name, SERVICE_QUERY_STATUS) } {
            let svc = OwnedScHandle(svc_raw);
            let mut ssp = SERVICE_STATUS_PROCESS::default();
            let mut bytes_needed = 0u32;
            let buf = unsafe {
                std::slice::from_raw_parts_mut(
                    (&mut ssp as *mut SERVICE_STATUS_PROCESS).cast::<u8>(),
                    std::mem::size_of::<SERVICE_STATUS_PROCESS>(),
                )
            };
            if unsafe {
                QueryServiceStatusEx(svc.0, SC_STATUS_PROCESS_INFO, Some(buf), &mut bytes_needed)
            }
            .is_ok()
                && ssp.dwCurrentState == SERVICE_RUNNING
                && ssp.dwProcessId != 0
                && ssp.dwProcessId == server_pid
            {
                return Ok(());
            }
        }
    }

    // Tier 3: Elevated token fallback (e.g., dev/test server running elevated outside SCM).
    let proc_handle = match unsafe {
        OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, server_pid)
    } {
        Ok(h) => OwnedHandle(h),
        Err(e) => {
            bail!("Refusing to connect to unverified named pipe server (pid {server_pid}): failed to open process ({e})");
        }
    };

    let mut token_raw = HANDLE::default();
    if let Err(e) =
        unsafe { OpenProcessToken(proc_handle.0, TOKEN_QUERY | TOKEN_DUPLICATE, &mut token_raw) }
    {
        bail!("Refusing to connect to unverified named pipe server (pid {server_pid}): failed to open token ({e})");
    }
    let token = OwnedHandle(token_raw);

    // Query token user SID — LocalSystem (S-1-5-18) is always trusted.
    let mut needed: u32 = 0;
    let _ = unsafe { GetTokenInformation(token.0, TokenUser, None, 0, &mut needed) };
    if needed > 0 && needed <= 4096 {
        // Allocate usize-aligned storage so casting to `*const TOKEN_USER` is never misaligned.
        let words = (needed as usize).div_ceil(std::mem::size_of::<usize>());
        let mut user_buf = vec![0usize; words];
        if unsafe {
            GetTokenInformation(
                token.0,
                TokenUser,
                Some(user_buf.as_mut_ptr() as *mut _),
                (words * std::mem::size_of::<usize>()) as u32,
                &mut needed,
            )
        }
        .is_ok()
        {
            let token_user = unsafe { &*(user_buf.as_ptr() as *const TOKEN_USER) };
            if sid_to_string(token_user.User.Sid).as_deref() == Some("S-1-5-18") {
                return Ok(());
            }
        }
    }

    // Otherwise require an elevated token belonging to Built-in Administrators (S-1-5-32-544).
    let mut elevation = TOKEN_ELEVATION::default();
    let mut elev_len: u32 = 0;
    if let Err(e) = unsafe {
        GetTokenInformation(
            token.0,
            TokenElevation,
            Some(&mut elevation as *mut _ as *mut _),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut elev_len,
        )
    } {
        bail!("Refusing to connect to unverified named pipe server (pid {server_pid}): failed to query elevation ({e})");
    }
    if elevation.TokenIsElevated == 0 {
        bail!("Refusing to send credentials to unprivileged named pipe server (pid {server_pid})");
    }

    // CheckTokenMembership requires an impersonation token, not a primary process token.
    let mut imp_token_raw = HANDLE::default();
    if let Err(e) = unsafe { DuplicateToken(token.0, SecurityIdentification, &mut imp_token_raw) } {
        bail!("Refusing to connect to unverified named pipe server (pid {server_pid}): DuplicateToken failed ({e})");
    }
    let imp_token = OwnedHandle(imp_token_raw);

    // 4-byte aligned buffer (68 bytes = 17 DWORDs) satisfies Win32 SID alignment requirements.
    let mut admin_sid_buf = [0u32; 17];
    let mut admin_sid_len = std::mem::size_of_val(&admin_sid_buf) as u32;
    if unsafe {
        CreateWellKnownSid(
            WIN_BUILTIN_ADMINISTRATORS_SID,
            PSID::default(),
            admin_sid_buf.as_mut_ptr() as *mut c_void,
            &mut admin_sid_len,
        )
    } == 0
    {
        bail!("Failed to construct Administrators SID");
    }
    let mut is_admin = windows::Win32::Foundation::BOOL(0);
    if let Err(e) = unsafe {
        CheckTokenMembership(
            imp_token.0,
            PSID(admin_sid_buf.as_mut_ptr() as *mut c_void),
            &mut is_admin,
        )
    } {
        bail!("CheckTokenMembership failed on pipe server token (pid {server_pid}): {e}");
    }
    if !is_admin.as_bool() {
        bail!("Refusing to connect to non-administrator named pipe server (pid {server_pid})");
    }
    Ok(())
}

#[cfg(windows)]
async fn send_request_on_pipe_inner(
    pipe_name: &str,
    req: &ServiceRequest,
    timeout: Duration,
    verify_server: bool,
) -> Result<ServiceResponse> {
    use crate::protocol::{read_framed_json, write_framed_json};
    use anyhow::Context;
    use tokio::net::windows::named_pipe::ClientOptions;

    const ERROR_FILE_NOT_FOUND: i32 = 2;
    const ERROR_PIPE_BUSY: i32 = 231;
    // Prevent a rogue local pipe server from impersonating an elevated client before we verify
    // the server's security descriptor/PID.
    const PIPE_CLIENT_SQOS: u32 = windows::Win32::Storage::FileSystem::SECURITY_SQOS_PRESENT.0
        | windows::Win32::Storage::FileSystem::SECURITY_ANONYMOUS.0;

    tokio::time::timeout(timeout, async {
        let mut client = {
            let mut busy_attempts = 0u32;
            let mut not_found_attempts = 0u32;
            loop {
                match ClientOptions::new()
                    .security_qos_flags(PIPE_CLIENT_SQOS)
                    .open(pipe_name)
                {
                    Ok(c) => break c,
                    Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY) && busy_attempts < 40 => {
                        busy_attempts += 1;
                        tokio::time::sleep(Duration::from_millis(50)).await;
                    }
                    Err(e)
                        if e.raw_os_error() == Some(ERROR_FILE_NOT_FOUND)
                            && not_found_attempts < 10 =>
                    {
                        not_found_attempts += 1;
                        tokio::time::sleep(Duration::from_millis(50)).await;
                    }
                    Err(e) => {
                        return Err(e).context("Failed to connect to Qzyrium TUN Service pipe");
                    }
                }
            }
        };

        if verify_server {
            verify_pipe_server_is_privileged(&client)?;
        }

        write_framed_json(&mut client, req).await?;
        read_framed_json(&mut client).await
    })
    .await
    .context("Timed out waiting for Qzyrium TUN Service")?
}

#[cfg(windows)]
pub async fn send_request_on_pipe(
    pipe_name: &str,
    req: &ServiceRequest,
    timeout: Duration,
) -> Result<ServiceResponse> {
    send_request_on_pipe_inner(pipe_name, req, timeout, true).await
}

/// Test-only helper for in-process unprivileged sandbox IPC tests.
#[cfg(windows)]
#[doc(hidden)]
pub async fn send_request_on_pipe_unverified(
    pipe_name: &str,
    req: &ServiceRequest,
    timeout: Duration,
) -> Result<ServiceResponse> {
    send_request_on_pipe_inner(pipe_name, req, timeout, false).await
}

#[cfg(windows)]
pub async fn send_request(req: &ServiceRequest, timeout: Duration) -> Result<ServiceResponse> {
    send_request_on_pipe(crate::protocol::SERVICE_PIPE_NAME, req, timeout).await
}

#[cfg(not(windows))]
pub async fn send_request_on_pipe(
    _pipe_name: &str,
    _req: &ServiceRequest,
    _timeout: Duration,
) -> Result<ServiceResponse> {
    bail!("Qzyrium TUN Service is only supported on Windows")
}

#[cfg(not(windows))]
pub async fn send_request(_req: &ServiceRequest, _timeout: Duration) -> Result<ServiceResponse> {
    bail!("Qzyrium TUN Service is only supported on Windows")
}

async fn call_on_pipe<T>(
    pipe_name: &str,
    req: &ServiceRequest,
    timeout: Duration,
    op: &str,
    extract: impl FnOnce(ServiceResponse) -> std::result::Result<T, ServiceResponse>,
) -> Result<T> {
    match send_request_on_pipe(pipe_name, req, timeout).await? {
        ServiceResponse::Error { message } => bail!("{}", message),
        resp => match extract(resp) {
            Ok(val) => Ok(val),
            Err(other) => bail!("Unexpected response to {}: {:?}", op, other),
        },
    }
}

async fn call<T>(
    req: &ServiceRequest,
    timeout: Duration,
    op: &str,
    extract: impl FnOnce(ServiceResponse) -> std::result::Result<T, ServiceResponse>,
) -> Result<T> {
    call_on_pipe(
        crate::protocol::SERVICE_PIPE_NAME,
        req,
        timeout,
        op,
        extract,
    )
    .await
}

pub async fn ping() -> Result<ServiceStatus> {
    ping_with_timeout(Duration::from_secs(3)).await
}

pub async fn ping_with_timeout(timeout: Duration) -> Result<ServiceStatus> {
    call(&ServiceRequest::Ping, timeout, "Ping", |r| match r {
        ServiceResponse::Pong(status) => Ok(status),
        other => Err(other),
    })
    .await
}

pub async fn status() -> Result<ServiceStatus> {
    call(
        &ServiceRequest::Status,
        Duration::from_secs(3),
        "Status",
        |r| match r {
            ServiceResponse::Status(status) => Ok(status),
            other => Err(other),
        },
    )
    .await
}

pub async fn start_core(
    profile_yaml: String,
    settings: Value,
    custom_rules: Vec<CustomRuleItem>,
) -> Result<CoreHandleInfo> {
    let req = ServiceRequest::StartCore {
        profile_yaml,
        settings,
        custom_rules,
    };
    call(&req, Duration::from_secs(45), "StartCore", |r| match r {
        ServiceResponse::CoreStarted(info) => Ok(info),
        other => Err(other),
    })
    .await
}

pub async fn reload_core(
    profile_yaml: String,
    settings: Value,
    custom_rules: Vec<CustomRuleItem>,
) -> Result<CoreHandleInfo> {
    let req = ServiceRequest::ReloadCore {
        profile_yaml,
        settings,
        custom_rules,
    };
    call(&req, Duration::from_secs(45), "ReloadCore", |r| match r {
        ServiceResponse::CoreReloaded(info) => Ok(info),
        other => Err(other),
    })
    .await
}

pub async fn stop_core() -> Result<()> {
    call(
        &ServiceRequest::StopCore,
        Duration::from_secs(15),
        "StopCore",
        |r| match r {
            ServiceResponse::Stopped => Ok(()),
            other => Err(other),
        },
    )
    .await
}

pub async fn get_logs() -> Result<Vec<String>> {
    call(
        &ServiceRequest::GetLogs,
        Duration::from_secs(3),
        "GetLogs",
        |r| match r {
            ServiceResponse::Logs { lines } => Ok(lines),
            other => Err(other),
        },
    )
    .await
}

pub async fn sync_geo(source_dir: &std::path::Path) -> Result<usize> {
    let req = ServiceRequest::SyncGeo {
        source_dir: source_dir.to_string_lossy().into_owned(),
    };
    call(&req, Duration::from_secs(20), "SyncGeo", |r| match r {
        ServiceResponse::GeoSynced { copied } => Ok(copied),
        other => Err(other),
    })
    .await
}
