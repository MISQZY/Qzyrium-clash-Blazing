#[cfg(windows)]
use super::{is_within_updates_dir, replace_executable_atomically};
#[cfg(windows)]
use anyhow::{bail, Context, Result};
#[cfg(windows)]
use qzyrium_core::atomic::is_transient_windows_lock;
use std::ffi::OsString;
#[cfg(windows)]
use std::path::Path;
use std::path::PathBuf;
#[cfg(windows)]
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortableUpdateArgs {
    pub target_exe: PathBuf,
    pub parent_pid: u32,
    pub portable_exe: Option<PathBuf>,
    pub relaunch_silent: bool,
}

/// Parse `--apply-portable-update <target_exe> <parent_pid>` anywhere in the command line
/// (works both when wrapped by the NSIS portable launcher `--portable --portable-exe <src> ...`
/// and when invoked directly on a standalone binary). Rejects `parent_pid == 0`.
pub fn parse_apply_portable_update_args<I>(args: I) -> Option<PortableUpdateArgs>
where
    I: IntoIterator<Item = OsString>,
{
    let list: Vec<OsString> = args.into_iter().collect();
    let mut target_exe: Option<PathBuf> = None;
    let mut parent_pid: Option<u32> = None;
    let mut portable_exe: Option<PathBuf> = None;
    let mut relaunch_silent = false;

    let mut i = 0;
    while i < list.len() {
        let arg = list[i].to_string_lossy();
        match arg.as_ref() {
            "--apply-portable-update" => {
                if let (Some(t), Some(p)) = (list.get(i + 1), list.get(i + 2)) {
                    target_exe = Some(PathBuf::from(t));
                    parent_pid = p.to_string_lossy().parse::<u32>().ok().filter(|&id| id > 0);
                    i += 3;
                    continue;
                }
            }
            "--portable-exe" => {
                if let Some(src) = list.get(i + 1) {
                    portable_exe = Some(PathBuf::from(src));
                    i += 2;
                    continue;
                }
            }
            "--silent" | "-s" => {
                relaunch_silent = true;
            }
            _ => {}
        }
        i += 1;
    }

    Some(PortableUpdateArgs {
        target_exe: target_exe?,
        parent_pid: parent_pid?,
        portable_exe,
        relaunch_silent,
    })
}

#[cfg(windows)]
fn wait_for_pid_exit(pid: u32, timeout_ms: u32) {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE,
    };

    if pid == 0 {
        return;
    }
    unsafe {
        if let Ok(handle) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            let _ = WaitForSingleObject(handle, timeout_ms);
            let _ = CloseHandle(handle);
        }
    }
}

/// Complete a silent portable self-update: validate the update source lives inside
/// `<data_dir>/updates/`, wait for the old instance to exit, atomically replace the
/// existing target portable executable, and relaunch it with `--update-relaunch`.
#[cfg(windows)]
pub fn run_portable_update(args: PortableUpdateArgs, data_dir: &Path) -> Result<()> {
    let source_exe = match args.portable_exe {
        Some(ref p) => {
            if !is_within_updates_dir(p, data_dir) {
                bail!(
                    "Refusing portable self-update from untrusted source outside updates directory: {}",
                    p.display()
                );
            }
            p.clone()
        }
        None => {
            let cur = std::env::current_exe().context("Cannot resolve current executable")?;
            if !is_within_updates_dir(&cur, data_dir) {
                bail!(
                    "Refusing portable self-update from untrusted current executable: {}",
                    cur.display()
                );
            }
            cur
        }
    };

    wait_for_pid_exit(args.parent_pid, 30_000);
    // Allow any outer NSIS portable wrapper to finish cleaning up its temp directory and release locks.
    std::thread::sleep(Duration::from_millis(300));

    let mut last_err = None;
    for attempt in 0..12 {
        match replace_executable_atomically(&source_exe, &args.target_exe) {
            Ok(()) => {
                last_err = None;
                break;
            }
            Err(e) => {
                let transient = e
                    .chain()
                    .find_map(|cause| cause.downcast_ref::<std::io::Error>())
                    .is_some_and(is_transient_windows_lock);
                last_err = Some(e);
                if transient && attempt < 11 {
                    std::thread::sleep(Duration::from_millis(400));
                } else {
                    break;
                }
            }
        }
    }

    if let Some(e) = last_err {
        // Best-effort relaunch of the original untouched binary so the user is not stranded.
        if args.target_exe.is_file() {
            let mut fallback = std::process::Command::new(&args.target_exe);
            fallback.arg("--update-relaunch");
            if args.relaunch_silent {
                fallback.arg("--silent");
            }
            let _ = fallback.spawn();
        }
        return Err(e);
    }

    let mut cmd = std::process::Command::new(&args.target_exe);
    cmd.arg("--update-relaunch");
    if args.relaunch_silent {
        cmd.arg("--silent");
    }
    cmd.spawn().with_context(|| {
        format!(
            "Updated portable binary but failed to relaunch {}",
            args.target_exe.display()
        )
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::parse_apply_portable_update_args;
    use std::ffi::OsString;
    use std::path::PathBuf;

    #[test]
    fn parses_apply_portable_update_args_from_nsis_wrapper_and_direct_cli() {
        let wrapped = [
            "Qzyrium.exe",
            "--portable",
            "--portable-exe",
            r"C:\Users\u\AppData\Roaming\Qzyrium\updates\new.exe",
            "--apply-portable-update",
            r"D:\Apps\Qzyrium.exe",
            "4242",
            "--silent",
        ]
        .into_iter()
        .map(OsString::from);
        let parsed = parse_apply_portable_update_args(wrapped).unwrap();
        assert_eq!(parsed.target_exe, PathBuf::from(r"D:\Apps\Qzyrium.exe"));
        assert_eq!(parsed.parent_pid, 4242);
        assert_eq!(
            parsed.portable_exe,
            Some(PathBuf::from(
                r"C:\Users\u\AppData\Roaming\Qzyrium\updates\new.exe"
            ))
        );
        assert!(parsed.relaunch_silent);

        // Zero PID must be rejected so callers cannot bypass parent-exit synchronization.
        assert!(parse_apply_portable_update_args(
            [
                "Qzyrium.exe",
                "--apply-portable-update",
                r"D:\Apps\Qzyrium.exe",
                "0"
            ]
            .into_iter()
            .map(OsString::from)
        )
        .is_none());

        assert!(parse_apply_portable_update_args(
            ["Qzyrium.exe", "--silent"].into_iter().map(OsString::from)
        )
        .is_none());
    }
}
