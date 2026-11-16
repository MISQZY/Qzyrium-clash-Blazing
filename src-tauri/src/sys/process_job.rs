//! Own the child process tree for the lifetime of the Windows host process.

use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::sync::OnceLock;
use windows::core::PCWSTR;
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
    SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows::Win32::System::Threading::GetCurrentProcess;

// Static values are not dropped at Rust shutdown. Windows closes this handle
// when the host exits, including TerminateProcess, killing its remaining children.
static CHILD_JOB: OnceLock<Result<OwnedHandle, String>> = OnceLock::new();

/// Attach the host before spawning a child: Windows then assigns new children
/// to the job at creation, without a spawn/assign race. Never allow breakaway or
/// handle inheritance. Keep this job across core stops and restarts.
pub fn ensure_child_job() -> Result<(), String> {
    CHILD_JOB
        .get_or_init(create_child_job)
        .as_ref()
        .map(|_| ())
        .map_err(Clone::clone)
}

fn create_child_job() -> Result<OwnedHandle, String> {
    // SAFETY: The job is unnamed and non-inheritable (null security attributes).
    // Its handle is converted immediately into a unique OwnedHandle. All Windows
    // calls complete before their stack-backed inputs go out of scope.
    unsafe {
        let handle = CreateJobObjectW(None, PCWSTR::null())
            .map_err(|error| format!("Cannot create process job: {error}"))?;
        let job = OwnedHandle::from_raw_handle(handle.0);
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(
            handle,
            JobObjectExtendedLimitInformation,
            &limits as *const _ as *const _,
            std::mem::size_of_val(&limits) as u32,
        )
        .map_err(|error| format!("Cannot configure process job: {error}"))?;
        AssignProcessToJobObject(handle, GetCurrentProcess())
            .map_err(|error| format!("Cannot protect child processes with a job: {error}"))?;
        Ok(job)
    }
}
