//! Manual Windows UAC smoke test. Uses no profile, network, proxy or tray.
//! Run with --portable to also exercise the portable launcher's lifetime.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
fn main() -> anyhow::Result<()> {
    use anyhow::ensure;
    use qzyrium_desktop::{elevation, ensure_child_job, is_elevated, restart_as_admin};
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows::core::HSTRING;
    use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
    use windows::Win32::System::Threading::*;

    let child = std::env::args().nth(1).as_deref() == Some("--elevated-restart");
    let parent = if child {
        ensure!(is_elevated(), "UAC did not elevate the replacement");
        std::env::args().nth(2).unwrap().parse::<u32>()?
    } else {
        std::process::id()
    };
    let name = HSTRING::from(format!("Local\\QzyriumSmokeComplete-{parent}"));
    let guard =
        elevation::acquire_startup_lock().ok_or_else(|| anyhow::anyhow!("Instance busy"))?;
    ensure_child_job().map_err(anyhow::Error::msg)?;
    if child {
        unsafe {
            let event =
                OwnedHandle::from_raw_handle(OpenEventW(EVENT_MODIFY_STATE, false, &name)?.0);
            SetEvent(HANDLE(event.as_raw_handle()))?;
        }
        return Ok(());
    }
    let event = unsafe { OwnedHandle::from_raw_handle(CreateEventW(None, true, false, &name)?.0) };
    restart_as_admin()?;
    drop(guard);
    elevation::wait_for_portable_child();
    let status = unsafe { WaitForSingleObject(HANDLE(event.as_raw_handle()), 5000) };
    ensure!(
        status == WAIT_OBJECT_0,
        "Replacement did not acquire the lock"
    );
    Ok(())
}

#[cfg(not(windows))]
fn main() {}
