use anyhow::Result;

pub fn is_elevated() -> bool {
    #[cfg(windows)]
    {
        #[link(name = "shell32")]
        extern "system" {
            fn IsUserAnAdmin() -> i32;
        }
        unsafe { IsUserAnAdmin() != 0 }
    }

    #[cfg(not(windows))]
    {
        unsafe { libc::geteuid() == 0 }
    }
}

pub fn restart_as_admin() -> Result<()> {
    #[cfg(windows)]
    {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

        let exe_path = std::env::current_exe()?;
        let exe_wide: Vec<u16> = exe_path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let operation_wide: Vec<u16> = OsStr::new("runas")
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        // The elevated process waits until this owner has stopped its core and
        // released the single-instance lock before initializing Tauri.
        let parameters = format!("--wait-for-parent {}{}", std::process::id(), if std::env::args().any(|arg| arg == "--silent") { " --silent" } else { "" });
        let parameters_wide: Vec<u16> = OsStr::new(&parameters)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        unsafe {
            let result = ShellExecuteW(
                None,
                PCWSTR(operation_wide.as_ptr()),
                PCWSTR(exe_wide.as_ptr()),
                PCWSTR(parameters_wide.as_ptr()),
                PCWSTR(std::ptr::null()),
                SW_SHOWNORMAL,
            );
            if result.0 as isize <= 32 {
                anyhow::bail!(
                    "Failed to launch elevated application (ShellExecute error {})",
                    result.0 as isize
                );
            }
        }
        Ok(())
    }

    #[cfg(not(windows))]
    {
        Ok(())
    }
}

#[cfg(windows)]
pub fn wait_for_restart_parent() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        if arg != "--wait-for-parent" {
            continue;
        }
        let pid = args
            .next()
            .and_then(|arg| arg.to_str().and_then(|pid| pid.parse::<u32>().ok()))
            .filter(|pid| *pid > 0 && *pid != std::process::id())
            .ok_or_else(|| anyhow::anyhow!("Invalid restart parent PID"))?;
        wait_for_parent_exit(pid)?;
        break;
    }
    Ok(())
}

#[cfg(windows)]
pub fn wait_for_parent_exit(pid: u32) -> Result<()> {
    use std::os::windows::io::{FromRawHandle, OwnedHandle};
    use windows::Win32::Foundation::{ERROR_INVALID_PARAMETER, WAIT_OBJECT_0};
    use windows::Win32::System::Threading::{
        OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE,
    };

    if pid == 0 || pid == std::process::id() {
        anyhow::bail!("Invalid restart parent PID");
    }
    // SAFETY: A synchronize-only, non-inheritable handle pins the original
    // process while waiting. No PID polling or termination of other apps.
    unsafe {
        let handle = match OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            Ok(handle) => handle,
            Err(error) if error.code() == ERROR_INVALID_PARAMETER.to_hresult() => return Ok(()),
            Err(error) => return Err(error.into()),
        };
        let _owner = OwnedHandle::from_raw_handle(handle.0);
        if WaitForSingleObject(handle, 30_000) != WAIT_OBJECT_0 {
            anyhow::bail!("Timed out waiting for previous application instance to exit");
        }
    }
    Ok(())
}
