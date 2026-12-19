#[cfg(windows)]
use qzyrium_service::security::KillOnCloseJob;

pub fn ensure_child_job() -> Result<(), String> {
    #[cfg(windows)]
    {
        KillOnCloseJob::global()
            .map(|_| ())
            .map_err(|error| format!("{error:#}"))
    }
    #[cfg(not(windows))]
    {
        Ok(())
    }
}

// Keep the UI and any UAC replacement outside the kill-on-close job.
#[cfg(windows)]
pub fn protect_core(child: &tokio::process::Child) -> Result<(), String> {
    KillOnCloseJob::assign_global(child)
        .map_err(|error| format!("Cannot assign Mihomo to job: {error:#}"))
}
