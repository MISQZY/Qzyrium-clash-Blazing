#[cfg(target_os = "linux")]
use super::{
    is_within_updates_dir, open_verified_update_source, replace_binary_from_handle_atomically,
};
#[cfg(target_os = "linux")]
use anyhow::{bail, Context, Result};
use std::ffi::OsString;
#[cfg(any(target_os = "linux", test))]
use std::path::Path;
use std::path::PathBuf;
#[cfg(target_os = "linux")]
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppImageUpdateArgs {
    pub target_appimage: PathBuf,
    pub parent_pid: u32,
    pub relaunch_silent: bool,
    pub expected_sha256: String,
}

/// Parse `--apply-appimage-update <target_appimage> <parent_pid>` anywhere in the command line.
/// Rejects `parent_pid == 0`.
pub fn parse_apply_appimage_update_args<I>(args: I) -> Option<AppImageUpdateArgs>
where
    I: IntoIterator<Item = OsString>,
{
    let parsed = super::parse_update_cli_args(args, "--apply-appimage-update", false)?;
    Some(AppImageUpdateArgs {
        target_appimage: parsed.target,
        parent_pid: parsed.parent_pid,
        relaunch_silent: parsed.relaunch_silent,
        expected_sha256: parsed.expected_sha256,
    })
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

    // Open and verify the source handle BEFORE waiting for parent_pid to avoid the 30s TOCTOU window.
    let mut source_handle =
        open_verified_update_source(&source_appimage, &args.expected_sha256)?;

    wait_for_pid_exit_unix(args.parent_pid, Duration::from_secs(30));
    std::thread::sleep(Duration::from_millis(200));

    if let Err(e) = replace_binary_from_handle_atomically(
        &mut source_handle,
        &source_appimage,
        &args.target_appimage,
        ".appimage",
    ) {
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

#[cfg(test)]
mod tests {
    use super::super::replace_appimage_atomically;
    use super::{
        parse_apply_appimage_update_args, parse_proc_stat_state, strip_appimage_mount_paths,
    };
    use std::ffi::OsString;
    use std::path::{Path, PathBuf};

    #[test]
    fn parses_apply_appimage_update_args_and_replaces_appimage_atomically() {
        let parsed = parse_apply_appimage_update_args(
            [
                "qzyrium-vpn",
                "--apply-appimage-update",
                "/home/u/Applications/Qzyrium.AppImage",
                "9123",
                "--expected-sha256",
                &"b".repeat(64),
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
        assert_eq!(parsed.expected_sha256, "b".repeat(64));
        assert!(parsed.relaunch_silent);
        // Missing --expected-sha256 must fail closed.
        assert!(parse_apply_appimage_update_args(
            [
                "qzyrium-vpn",
                "--apply-appimage-update",
                "/tmp/a.AppImage",
                "9123"
            ]
            .into_iter()
            .map(OsString::from),
        )
        .is_none());
        assert!(parse_apply_appimage_update_args(
            [
                "qzyrium-vpn",
                "--apply-appimage-update",
                "/tmp/a.AppImage",
                "0",
                "--expected-sha256",
                &"b".repeat(64),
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
}
