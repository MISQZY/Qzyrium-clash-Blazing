#[cfg(windows)]
use qzyrium_service::security::KillOnCloseJob;
#[cfg(windows)]
use std::sync::OnceLock;

#[cfg(windows)]
static CHILD_JOB: OnceLock<Result<KillOnCloseJob, String>> = OnceLock::new();

#[cfg(windows)]
fn get_child_job() -> Result<&'static KillOnCloseJob, String> {
    CHILD_JOB
        .get_or_init(|| KillOnCloseJob::new().map_err(|error| format!("{error:#}")))
        .as_ref()
        .map_err(Clone::clone)
}

pub fn ensure_child_job() -> Result<(), String> {
    #[cfg(windows)]
    {
        get_child_job().map(|_| ())
    }
    #[cfg(not(windows))]
    {
        Ok(())
    }
}

// Keep the UI and any UAC replacement outside the kill-on-close job.
#[cfg(windows)]
pub fn protect_core(child: &tokio::process::Child) -> Result<(), String> {
    get_child_job()?
        .assign_child(child)
        .map_err(|error| format!("Cannot assign Mihomo to job: {error:#}"))
}
