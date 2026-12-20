use anyhow::{bail, Context, Result};
use qzyrium_core::atomic::{is_transient_windows_lock, rename_with_retry};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortableUpdateArgs {
    pub target_exe: PathBuf,
    pub parent_pid: u32,
    pub portable_exe: Option<PathBuf>,
    pub relaunch_silent: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppImageUpdateArgs {
    pub target_appimage: PathBuf,
    pub parent_pid: u32,
    pub relaunch_silent: bool,
}

/// Parse `--apply-appimage-update <target_appimage> <parent_pid>` anywhere in the command line.
/// Rejects `parent_pid == 0`.
pub fn parse_apply_appimage_update_args<I>(args: I) -> Option<AppImageUpdateArgs>
where
    I: IntoIterator<Item = OsString>,
{
    let list: Vec<OsString> = args.into_iter().collect();
    let mut target_appimage: Option<PathBuf> = None;
    let mut parent_pid: Option<u32> = None;
    let mut relaunch_silent = false;

    let mut i = 0;
    while i < list.len() {
        let arg = list[i].to_string_lossy();
        match arg.as_ref() {
            "--apply-appimage-update" => {
                if let (Some(t), Some(p)) = (list.get(i + 1), list.get(i + 2)) {
                    target_appimage = Some(PathBuf::from(t));
                    parent_pid = p.to_string_lossy().parse::<u32>().ok().filter(|&id| id > 0);
                    i += 3;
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

    Some(AppImageUpdateArgs {
        target_appimage: target_appimage?,
        parent_pid: parent_pid?,
        relaunch_silent,
    })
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

fn remove_file_with_retry(path: &Path) {
    for attempt in 0..10 {
        match std::fs::remove_file(path) {
            Ok(()) => return,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
            Err(e) if is_transient_windows_lock(&e) && attempt < 9 => {
                std::thread::sleep(Duration::from_millis(300));
            }
            Err(_) => return,
        }
    }
}

fn replace_binary_with_extension_atomically(
    source_bin: &Path,
    target_bin: &Path,
    required_ext: &str,
) -> Result<()> {
    if !source_bin.is_file() {
        bail!("Update source executable not found: {}", source_bin.display());
    }
    let src_name = source_bin
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| anyhow::anyhow!("Invalid source executable filename"))?;
    if !src_name.to_ascii_lowercase().ends_with(required_ext) {
        bail!(
            "Refusing to apply non-{required_ext} update source: {}",
            source_bin.display()
        );
    }
    // Resolve symlinks on target_bin so updating a symlinked AppImage/executable updates
    // the real backing file without destroying the symlink.
    let resolved_target = if std::fs::symlink_metadata(target_bin)
        .is_ok_and(|m| m.file_type().is_symlink())
    {
        std::fs::canonicalize(target_bin).with_context(|| {
            format!("Failed to resolve symlink target {}", target_bin.display())
        })?
    } else {
        target_bin.to_path_buf()
    };
    let target_bin = resolved_target.as_path();

    if !target_bin.is_file() {
        bail!(
            "Refusing to create new executable; target does not exist: {}",
            target_bin.display()
        );
    }
    let parent = target_bin
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or_else(|| anyhow::anyhow!("Invalid target executable path"))?;
    let file_name = target_bin
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| anyhow::anyhow!("Invalid target executable filename"))?;
    if !file_name.to_ascii_lowercase().ends_with(required_ext) {
        bail!(
            "Refusing to overwrite non-{required_ext} target: {}",
            target_bin.display()
        );
    }
    if let (Ok(src_c), Ok(dst_c)) = (
        std::fs::canonicalize(source_bin),
        std::fs::canonicalize(target_bin),
    ) {
        if src_c == dst_c {
            return Ok(());
        }
    }

    let tmp_path = parent.join(format!(".{file_name}.update.tmp"));
    let bak_path = parent.join(format!(".{file_name}.update.old"));

    let _ = std::fs::remove_file(&tmp_path);
    let stage_res: Result<()> = (|| {
        let mut src_file = std::fs::File::open(source_bin)
            .with_context(|| format!("Failed to open update source {}", source_bin.display()))?;
        let mut tmp_file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&tmp_path)
            .with_context(|| {
                format!(
                    "Failed to stage updated executable to {}",
                    tmp_path.display()
                )
            })?;
        std::io::copy(&mut src_file, &mut tmp_file).with_context(|| {
            format!(
                "Failed to write updated executable to {}",
                tmp_path.display()
            )
        })?;
        tmp_file.sync_all().with_context(|| {
            format!(
                "Failed to flush staged executable to disk: {}",
                tmp_path.display()
            )
        })?;
        drop(tmp_file);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tmp_path, std::fs::Permissions::from_mode(0o755))
                .with_context(|| {
                    format!(
                        "Failed to set executable permissions on {}",
                        tmp_path.display()
                    )
                })?;
        }
        Ok(())
    })();
    if let Err(e) = stage_res {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(e);
    }

    let _ = std::fs::remove_file(&bak_path);
    if let Err(e) = rename_with_retry(target_bin, &bak_path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(e).with_context(|| {
            format!(
                "Failed to move running target {} aside for update",
                target_bin.display()
            )
        });
    }

    if let Err(e) = rename_with_retry(&tmp_path, target_bin) {
        let _ = std::fs::remove_file(&tmp_path);
        let _ = rename_with_retry(&bak_path, target_bin);
        return Err(e).with_context(|| {
            format!(
                "Failed to promote updated executable to {}",
                target_bin.display()
            )
        });
    }

    remove_file_with_retry(&bak_path);
    Ok(())
}

/// Atomically copy `source_exe` over an EXISTING `target_exe` with a `.old` rollback backup
/// and retries for transient Windows file locks while the previous process exits.
pub fn replace_executable_atomically(source_exe: &Path, target_exe: &Path) -> Result<()> {
    replace_binary_with_extension_atomically(source_exe, target_exe, ".exe")
}

/// Atomically copy `source_appimage` over an EXISTING `target_appimage` with a `.old` rollback
/// backup and `0o755` executable permissions on Unix.
pub fn replace_appimage_atomically(source_appimage: &Path, target_appimage: &Path) -> Result<()> {
    replace_binary_with_extension_atomically(source_appimage, target_appimage, ".appimage")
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

#[cfg(any(target_os = "linux", test))]
fn parse_proc_stat_state(stat: &str) -> Option<&str> {
    // `/proc/<pid>/stat` format: `<pid> (<comm>) <state> ...`.
    // `<comm>` may contain spaces or parentheses, so anchor on the LAST `)`.
    stat.rsplit_once(')')
        .and_then(|(_, rest)| rest.split_whitespace().next())
}

#[cfg(target_os = "linux")]
fn is_linux_zombie(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat"))
        .ok()
        .as_deref()
        .and_then(parse_proc_stat_state)
        == Some("Z")
}

#[cfg(target_os = "linux")]
fn wait_for_pid_exit_unix(pid: u32, timeout: Duration) {
    if pid == 0 {
        return;
    }
    let deadline = std::time::Instant::now() + timeout;
    while std::time::Instant::now() < deadline {
        if is_linux_zombie(pid) {
            return;
        }
        // `kill(pid, 0)` returns 0 if the process exists (or -1 with EPERM if owned by another user).
        let rc = unsafe { libc::kill(pid as libc::pid_t, 0) };
        if rc != 0 {
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() == Some(libc::ESRCH) {
                return;
            }
        }
        std::thread::sleep(Duration::from_millis(150));
    }
}

#[cfg(any(target_os = "linux", test))]
fn strip_appimage_mount_paths(
    val: &std::ffi::OsStr,
    appdir: Option<&Path>,
) -> Option<OsString> {
    let filtered: Vec<PathBuf> = std::env::split_paths(val)
        .filter(|entry| {
            let s = entry.to_string_lossy();
            if s.starts_with("/tmp/.mount_") {
                return false;
            }
            if let Some(dir) = appdir {
                if !dir.as_os_str().is_empty() && entry.starts_with(dir) {
                    return false;
                }
            }
            true
        })
        .collect();
    if filtered.is_empty() {
        None
    } else {
        std::env::join_paths(filtered).ok()
    }
}

#[cfg(target_os = "linux")]
fn scrub_appimage_env(cmd: &mut std::process::Command) {
    let appdir = std::env::var_os("APPDIR")
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty());
    for key in ["APPDIR", "APPIMAGE", "ARGV0", "OWD"] {
        cmd.env_remove(key);
    }
    for key in ["LD_LIBRARY_PATH", "PATH", "XDG_DATA_DIRS"] {
        if let Some(val) = std::env::var_os(key) {
            match strip_appimage_mount_paths(&val, appdir.as_deref()) {
                Some(cleaned) => {
                    cmd.env(key, cleaned);
                }
                None if key != "PATH" => {
                    cmd.env_remove(key);
                }
                None => {}
            }
        }
    }
}

#[cfg(any(windows, target_os = "linux", test))]
fn is_within_updates_dir(candidate: &Path, data_dir: &Path) -> bool {
    let Ok(updates_dir) = std::fs::canonicalize(data_dir.join("updates")) else {
        return false;
    };
    let Ok(canon) = std::fs::canonicalize(candidate) else {
        return false;
    };
    canon.starts_with(&updates_dir) && canon.is_file()
}

/// Complete a silent Linux AppImage self-update: verify the running AppImage resides inside
/// `<data_dir>/updates/`, wait for the previous instance to exit, atomically replace the
/// existing target `.AppImage`, and relaunch it with `--update-relaunch`.
#[cfg(target_os = "linux")]
pub fn run_appimage_update(args: AppImageUpdateArgs, data_dir: &Path) -> Result<()> {
    let source_appimage = std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or_else(|| anyhow::anyhow!("APPIMAGE environment variable is not set"))?;
    if !is_within_updates_dir(&source_appimage, data_dir) {
        bail!(
            "Refusing AppImage self-update from untrusted source outside updates directory: {}",
            source_appimage.display()
        );
    }

    wait_for_pid_exit_unix(args.parent_pid, Duration::from_secs(30));
    std::thread::sleep(Duration::from_millis(200));

    if let Err(e) = replace_appimage_atomically(&source_appimage, &args.target_appimage) {
        if args.target_appimage.is_file() {
            let mut fallback = std::process::Command::new(&args.target_appimage);
            scrub_appimage_env(&mut fallback);
            fallback.arg("--update-relaunch");
            if args.relaunch_silent {
                fallback.arg("--silent");
            }
            let _ = fallback.spawn();
        }
        return Err(e);
    }

    let mut cmd = std::process::Command::new(&args.target_appimage);
    scrub_appimage_env(&mut cmd);
    cmd.arg("--update-relaunch");
    if args.relaunch_silent {
        cmd.arg("--silent");
    }
    cmd.spawn().with_context(|| {
        format!(
            "Updated AppImage but failed to relaunch {}",
            args.target_appimage.display()
        )
    })?;
    Ok(())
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

/// Remove any leftover `.{name}.update.old` / `.{name}.update.tmp` files adjacent to a portable exe.
pub fn cleanup_portable_update_artifacts(portable_exe: &Path) {
    let resolved = if std::fs::symlink_metadata(portable_exe)
        .is_ok_and(|m| m.file_type().is_symlink())
    {
        std::fs::canonicalize(portable_exe).ok()
    } else {
        None
    };
    let effective = resolved.as_deref().unwrap_or(portable_exe);
    let Some(parent) = effective.parent() else {
        return;
    };
    let Some(name) = effective.file_name().and_then(|n| n.to_str()) else {
        return;
    };
    for suffix in [".update.old", ".update.tmp"] {
        let p = parent.join(format!(".{name}{suffix}"));
        if p.is_file() {
            let _ = std::fs::remove_file(&p);
        }
    }
}

/// Best-effort removal of stale downloaded installers in `<data_dir>/updates/` created before
/// `max_modified_before` (captured at process startup so active/fresh downloads are never touched).
pub fn cleanup_stale_update_installers(
    data_dir: &Path,
    skip_paths: &[PathBuf],
    max_modified_before: SystemTime,
) {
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
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let Ok(modified) = meta.modified() else {
            continue;
        };
        if modified >= max_modified_before {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        if !matches!(
            ext.as_str(),
            "exe" | "msi" | "dmg" | "deb" | "rpm" | "appimage" | "tmp" | "part"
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
    fn replace_executable_atomically_rejects_non_exe_or_missing_target() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("downloaded.exe");
        let non_exe_src = dir.path().join("payload.bin");
        let txt_dst = dir.path().join("notes.txt");
        let existing_dst = dir.path().join("Qzyrium.exe");
        let missing_dst = dir.path().join("BrandNew.exe");
        std::fs::write(&src, b"new").unwrap();
        std::fs::write(&non_exe_src, b"bin").unwrap();
        std::fs::write(&txt_dst, b"keep").unwrap();
        std::fs::write(&existing_dst, b"orig").unwrap();

        assert!(replace_executable_atomically(&src, &txt_dst).is_err());
        assert!(replace_executable_atomically(&src, &missing_dst).is_err());
        assert!(!missing_dst.exists());
        assert!(replace_executable_atomically(&non_exe_src, &existing_dst).is_err());
        assert_eq!(std::fs::read(&existing_dst).unwrap(), b"orig");
    }

    #[test]
    fn is_within_updates_dir_rejects_outside_paths() {
        let dir = tempfile::tempdir().unwrap();
        let upd = dir.path().join("updates");
        std::fs::create_dir_all(&upd).unwrap();
        let inside = upd.join("good.exe");
        let outside = dir.path().join("evil.exe");
        std::fs::write(&inside, b"ok").unwrap();
        std::fs::write(&outside, b"bad").unwrap();

        assert!(is_within_updates_dir(&inside, dir.path()));
        assert!(!is_within_updates_dir(&outside, dir.path()));
    }

    #[test]
    fn cleanup_stale_update_installers_respects_cutoff_and_skips() {
        let dir = tempfile::tempdir().unwrap();
        let upd = dir.path().join("updates");
        std::fs::create_dir_all(&upd).unwrap();
        let old_setup = upd.join("Qzyrium_0.2.4_setup.exe");
        let active_portable = upd.join("Qzyrium_0.2.5.exe");
        let keep_note = upd.join("README.txt");
        std::fs::write(&old_setup, b"old").unwrap();
        std::fs::write(&active_portable, b"active").unwrap();
        std::fs::write(&keep_note, b"note").unwrap();

        // Future cutoff deletes stale installer (old_setup) while keeping skipped & non-installer files.
        let future_cutoff = SystemTime::now() + Duration::from_secs(60);
        cleanup_stale_update_installers(
            dir.path(),
            std::slice::from_ref(&active_portable),
            future_cutoff,
        );
        assert!(!old_setup.exists());
        assert!(active_portable.exists());
        assert!(keep_note.exists());

        // Past cutoff preserves freshly downloaded installer created after startup.
        let fresh_setup = upd.join("Qzyrium_0.2.6_setup.exe");
        std::fs::write(&fresh_setup, b"fresh").unwrap();
        let past_cutoff = SystemTime::now() - Duration::from_secs(60);
        cleanup_stale_update_installers(dir.path(), &[], past_cutoff);
        assert!(fresh_setup.exists());
    }

    #[test]
    fn cleanup_portable_update_artifacts_removes_old_and_tmp_siblings() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("Qzyrium.exe");
        let old_bak = dir.path().join(".Qzyrium.exe.update.old");
        let tmp = dir.path().join(".Qzyrium.exe.update.tmp");
        std::fs::write(&exe, b"live").unwrap();
        std::fs::write(&old_bak, b"bak").unwrap();
        std::fs::write(&tmp, b"tmp").unwrap();

        cleanup_portable_update_artifacts(&exe);
        assert!(exe.exists());
        assert!(!old_bak.exists());
        assert!(!tmp.exists());
    }

    #[test]
    fn parses_apply_appimage_update_args_and_replaces_appimage_atomically() {
        let parsed = parse_apply_appimage_update_args(
            [
                "qzyrium-vpn",
                "--apply-appimage-update",
                "/home/u/Applications/Qzyrium.AppImage",
                "9123",
                "--silent",
            ]
            .into_iter()
            .map(OsString::from),
        )
        .unwrap();
        assert_eq!(
            parsed.target_appimage,
            PathBuf::from("/home/u/Applications/Qzyrium.AppImage")
        );
        assert_eq!(parsed.parent_pid, 9123);
        assert!(parsed.relaunch_silent);
        assert!(parse_apply_appimage_update_args(
            [
                "qzyrium-vpn",
                "--apply-appimage-update",
                "/tmp/a.AppImage",
                "0"
            ]
            .into_iter()
            .map(OsString::from),
        )
        .is_none());

        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("new.AppImage");
        let dst = dir.path().join("Qzyrium.AppImage");
        let bad_dst = dir.path().join("notes.txt");
        std::fs::write(&src, b"new-appimage").unwrap();
        std::fs::write(&dst, b"old-appimage").unwrap();
        std::fs::write(&bad_dst, b"keep").unwrap();

        assert!(replace_appimage_atomically(&src, &bad_dst).is_err());
        replace_appimage_atomically(&src, &dst).unwrap();
        assert_eq!(std::fs::read(&dst).unwrap(), b"new-appimage");
        assert!(!dir.path().join(".Qzyrium.AppImage.update.old").exists());
    }

    #[test]
    fn parses_proc_stat_zombie_and_scrubs_appimage_mount_paths() {
        assert_eq!(
            parse_proc_stat_state("4242 (Qzyrium - Clash (Blaze)) Z 1 4242 4242 0 -1"),
            Some("Z")
        );
        assert_eq!(parse_proc_stat_state("4242 (qzyrium) S 1 4242"), Some("S"));
        assert_eq!(parse_proc_stat_state("malformed"), None);

        let joined = std::env::join_paths([
            PathBuf::from("/tmp/.mount_QzyriuABC/usr/lib"),
            PathBuf::from("/usr/lib"),
            PathBuf::from("/custom/appdir/lib"),
        ])
        .unwrap();
        let cleaned =
            strip_appimage_mount_paths(&joined, Some(Path::new("/custom/appdir"))).unwrap();
        let kept: Vec<PathBuf> = std::env::split_paths(&cleaned).collect();
        assert_eq!(kept, vec![PathBuf::from("/usr/lib")]);

        let only_mount = OsString::from("/tmp/.mount_QzyriuABC/usr/lib");
        assert!(strip_appimage_mount_paths(&only_mount, None).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn replace_appimage_atomically_preserves_symlink_and_updates_target() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("new.AppImage");
        let real_dst = dir.path().join("Qzyrium-real.AppImage");
        let link_dst = dir.path().join("Qzyrium.AppImage");
        std::fs::write(&src, b"new-appimage").unwrap();
        std::fs::write(&real_dst, b"old-appimage").unwrap();
        std::os::unix::fs::symlink(&real_dst, &link_dst).unwrap();

        replace_appimage_atomically(&src, &link_dst).unwrap();

        assert!(std::fs::symlink_metadata(&link_dst)
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(std::fs::read(&real_dst).unwrap(), b"new-appimage");
        assert_eq!(std::fs::read(&link_dst).unwrap(), b"new-appimage");
    }
}
