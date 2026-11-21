#[cfg(windows)]
use std::os::windows::io::{FromRawHandle, OwnedHandle};
#[cfg(windows)]
use std::sync::OnceLock;
#[cfg(windows)]
use windows::core::PCWSTR;
#[cfg(windows)]
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
    SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
#[cfg(windows)]
use windows::Win32::System::Threading::GetCurrentProcess;

#[cfg(windows)]
static CHILD_JOB: OnceLock<Result<OwnedHandle, String>> = OnceLock::new();

pub fn ensure_child_job() -> Result<(), String> {
    #[cfg(windows)]
    {
        CHILD_JOB
            .get_or_init(create_child_job)
            .as_ref()
            .map(|_| ())
            .map_err(Clone::clone)
    }
    #[cfg(not(windows))]
    {
        Ok(())
    }
}

#[cfg(windows)]
fn create_child_job() -> Result<OwnedHandle, String> {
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
