use anyhow::{bail, Context, Result};
use qzyrium_core::atomic::rename_with_retry;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortableUpdateArgs {
    pub target_exe: PathBuf,
    pub parent_pid: u32,
    pub portable_exe: Option<PathBuf>,
    pub relaunch_silent: bool,
}

/// Parse `--apply-portable-update <target_exe> <parent_pid>` anywhere in the command line
/// (works both when wrapped by the NSIS portable launcher `--portable --portable-exe <src> ...`
/// and when invoked directly on a standalone binary).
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
                    parent_pid = p.to_string_lossy().parse::<u32>().ok();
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

/// Atomically copy `source_exe` over `target_exe` with a `.old` rollback backup and retries
/// for transient Windows file locks while the previous process exits.
pub fn replace_executable_atomically(source_exe: &Path, target_exe: &Path) -> Result<()> {
    if !source_exe.is_file() {
        bail!("Update source executable not found: {}", source_exe.display());
    }
    let parent = target_exe
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or_else(|| anyhow::anyhow!("Invalid target executable path"))?;
    let file_name = target_exe
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| anyhow::anyhow!("Invalid target executable filename"))?;
    if !file_name.to_ascii_lowercase().ends_with(".exe") {
        bail!("Refusing to overwrite non-.exe target: {}", target_exe.display());
    }
    if let (Ok(src_c), Ok(dst_c)) = (
        std::fs::canonicalize(source_exe),
        std::fs::canonicalize(target_exe),
    ) {
        if src_c == dst_c {
            return Ok(());
        }
    }

    let tmp_path = parent.join(format!(".{file_name}.update.tmp"));
    let bak_path = parent.join(format!(".{file_name}.update.old"));

    let _ = std::fs::remove_file(&tmp_path);
    std::fs::copy(source_exe, &tmp_path).with_context(|| {
        format!(
            "Failed to stage updated executable to {}",
            tmp_path.display()
        )
    })?;

    let had_target = target_exe.exists();
    if had_target {
        let _ = std::fs::remove_file(&bak_path);
        if let Err(e) = rename_with_retry(target_exe, &bak_path) {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(e).with_context(|| {
                format!(
                    "Failed to move running target {} aside for update",
                    target_exe.display()
                )
            });
        }
    }

    if let Err(e) = rename_with_retry(&tmp_path, target_exe) {
        let _ = std::fs::remove_file(&tmp_path);
        if had_target {
            let _ = rename_with_retry(&bak_path, target_exe);
        }
        return Err(e).with_context(|| {
            format!(
                "Failed to promote updated executable to {}",
                target_exe.display()
            )
        });
    }

    if had_target {
        let _ = std::fs::remove_file(&bak_path);
    }
    Ok(())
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

/// Complete a silent portable self-update: wait for the old instance to exit, atomically
/// replace the target portable executable, and relaunch the updated binary.
#[cfg(windows)]
pub fn run_portable_update(args: PortableUpdateArgs) -> Result<()> {
    let source_exe = match args.portable_exe {
        Some(p) if p.is_file() => p,
        _ => std::env::current_exe().context("Cannot resolve current executable")?,
    };

    wait_for_pid_exit(args.parent_pid, 15_000);
    // Allow any outer NSIS portable wrapper to finish cleaning up its temp directory and release locks.
    std::thread::sleep(std::time::Duration::from_millis(300));

    // Retry replacement briefly in case the outer portable wrapper takes another moment to exit.
    let mut last_err = None;
    for attempt in 0..12 {
        match replace_executable_atomically(&source_exe, &args.target_exe) {
            Ok(()) => {
                last_err = None;
                break;
            }
            Err(e) => {
                last_err = Some(e);
                if attempt < 11 {
                    std::thread::sleep(std::time::Duration::from_millis(400));
                }
            }
        }
    }
    if let Some(e) = last_err {
        return Err(e);
    }

    let mut cmd = std::process::Command::new(&args.target_exe);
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

/// Best-effort removal of stale downloaded installers in `<data_dir>/updates/`.
/// Never deletes the currently running binary or active portable wrapper.
pub fn cleanup_stale_update_installers(data_dir: &Path, skip_paths: &[PathBuf]) {
    let updates_dir = data_dir.join("updates");
    let Ok(entries) = std::fs::read_dir(&updates_dir) else {
        return;
    };
    let canonical_skips: Vec<PathBuf> = skip_paths
        .iter()
        .filter_map(|p| std::fs::canonicalize(p).ok())
        .collect();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        if !matches!(
            ext.as_str(),
            "exe" | "msi" | "deb" | "rpm" | "appimage" | "tmp" | "part"
        ) {
            continue;
        }
        if let Ok(canon) = std::fs::canonicalize(&path) {
            if canonical_skips.iter().any(|s| s == &canon) {
                continue;
            }
        }
        let _ = std::fs::remove_file(&path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

        assert!(parse_apply_portable_update_args(
            ["Qzyrium.exe", "--silent"].into_iter().map(OsString::from)
        )
        .is_none());
    }

    #[test]
    fn replace_executable_atomically_replaces_target_and_cleans_backup() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("downloaded.exe");
        let dst = dir.path().join("Qzyrium.exe");
        std::fs::write(&src, b"new-binary-payload").unwrap();
        std::fs::write(&dst, b"old-binary-payload").unwrap();

        replace_executable_atomically(&src, &dst).unwrap();

        assert_eq!(std::fs::read(&dst).unwrap(), b"new-binary-payload");
        assert!(!dir.path().join(".Qzyrium.exe.update.old").exists());
        assert!(!dir.path().join(".Qzyrium.exe.update.tmp").exists());
    }

    #[test]
    fn replace_executable_atomically_rejects_non_exe_target() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("downloaded.exe");
        let dst = dir.path().join("notes.txt");
        std::fs::write(&src, b"new").unwrap();
        std::fs::write(&dst, b"keep").unwrap();

        assert!(replace_executable_atomically(&src, &dst).is_err());
        assert_eq!(std::fs::read(&dst).unwrap(), b"keep");
    }

    #[test]
    fn cleanup_stale_update_installers_deletes_old_installers_only() {
        let dir = tempfile::tempdir().unwrap();
        let upd = dir.path().join("updates");
        std::fs::create_dir_all(&upd).unwrap();
        let old_setup = upd.join("Qzyrium_0.2.4_setup.exe");
        let active_portable = upd.join("Qzyrium_0.2.5.exe");
        let keep_note = upd.join("README.txt");
        std::fs::write(&old_setup, b"old").unwrap();
        std::fs::write(&active_portable, b"active").unwrap();
        std::fs::write(&keep_note, b"note").unwrap();

        cleanup_stale_update_installers(dir.path(), std::slice::from_ref(&active_portable));

        assert!(!old_setup.exists());
        assert!(active_portable.exists());
        assert!(keep_note.exists());
    }
}
