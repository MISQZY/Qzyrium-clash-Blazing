mod linux;
mod windows;

#[cfg(target_os = "linux")]
pub use linux::run_appimage_update;
pub use linux::{parse_apply_appimage_update_args, AppImageUpdateArgs};
#[cfg(windows)]
pub use windows::run_portable_update;
pub use windows::{parse_apply_portable_update_args, PortableUpdateArgs};

use anyhow::{bail, Context, Result};
use qzyrium_core::atomic::{is_transient_windows_lock, rename_with_retry};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

pub(super) struct ParsedUpdateCliArgs {
    pub target: PathBuf,
    pub parent_pid: u32,
    pub portable_exe: Option<PathBuf>,
    pub relaunch_silent: bool,
    pub expected_sha256: String,
}

/// Parse `<flag> <target_path> <parent_pid> --expected-sha256 <hex>` anywhere in `args`,
/// optionally capturing `--portable-exe <src>` and `--silent` / `-s`.
/// Fails closed if `parent_pid == 0` or `--expected-sha256` is missing/malformed.
pub(super) fn parse_update_cli_args<I>(
    args: I,
    flag: &str,
    allow_portable_exe: bool,
) -> Option<ParsedUpdateCliArgs>
where
    I: IntoIterator<Item = OsString>,
{
    let list: Vec<OsString> = args.into_iter().collect();
    let mut target: Option<PathBuf> = None;
    let mut parent_pid: Option<u32> = None;
    let mut portable_exe: Option<PathBuf> = None;
    let mut expected_sha256: Option<String> = None;
    let mut invalid_sha256 = false;
    let mut relaunch_silent = false;

    let mut i = 0;
    while i < list.len() {
        let arg = list[i].to_string_lossy();
        if arg.as_ref() == flag {
            if let (Some(t), Some(p)) = (list.get(i + 1), list.get(i + 2)) {
                target = Some(PathBuf::from(t));
                parent_pid = p.to_string_lossy().parse::<u32>().ok().filter(|&id| id > 0);
                i += 3;
                continue;
            }
        } else if allow_portable_exe && arg.as_ref() == "--portable-exe" {
            if let Some(src) = list.get(i + 1) {
                portable_exe = Some(PathBuf::from(src));
                i += 2;
                continue;
            }
        } else if arg.as_ref() == "--expected-sha256" {
            if let Some(sha) = list.get(i + 1) {
                let s = sha.to_string_lossy().trim().to_string();
                if qzyrium_core::atomic::is_valid_sha256_hex(&s) {
                    expected_sha256 = Some(s);
                } else {
                    invalid_sha256 = true;
                }
                i += 2;
                continue;
            }
            invalid_sha256 = true;
        } else if matches!(arg.as_ref(), "--silent" | "-s") {
            relaunch_silent = true;
        }
        i += 1;
    }

    if invalid_sha256 {
        return None;
    }

    Some(ParsedUpdateCliArgs {
        target: target?,
        parent_pid: parent_pid?,
        portable_exe,
        relaunch_silent,
        expected_sha256: expected_sha256?,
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

#[cfg(any(windows, target_os = "linux"))]
fn open_verified_update_source(source_bin: &Path, expected_sha256: &str) -> Result<std::fs::File> {
    if !qzyrium_core::atomic::is_valid_sha256_hex(expected_sha256) {
        bail!("Invalid or missing expected SHA-256 digest for update source");
    }
    let link_meta = std::fs::symlink_metadata(source_bin)
        .with_context(|| format!("Failed to stat update source {}", source_bin.display()))?;
    if link_meta.file_type().is_symlink() || !link_meta.file_type().is_file() {
        bail!(
            "Refusing symlink or non-regular update source: {}",
            source_bin.display()
        );
    }
    let mut file = std::fs::File::open(source_bin)
        .with_context(|| format!("Failed to open update source {}", source_bin.display()))?;
    use std::io::Seek;
    let actual = sha256_file_handle(&mut file)?;
    file.rewind()?;
    if !actual.eq_ignore_ascii_case(expected_sha256) {
        bail!("Update source SHA-256 mismatch (expected {expected_sha256}, got {actual})");
    }
    Ok(file)
}

#[cfg(any(windows, target_os = "linux"))]
fn sha256_file_handle(file: &mut std::fs::File) -> Result<String> {
    use std::io::Seek;
    file.rewind()?;
    // Bound update binary hash check at 250 MiB matching updater download cap (streaming, no full-file Vec).
    const MAX_UPDATE_BYTES: u64 = 250 * 1024 * 1024;
    qzyrium_core::atomic::sha256_reader_capped(&mut *file, MAX_UPDATE_BYTES)
}

fn replace_binary_with_extension_atomically(
    source_bin: &Path,
    target_bin: &Path,
    required_ext: &str,
) -> Result<()> {
    let link_meta = std::fs::symlink_metadata(source_bin).with_context(|| {
        format!(
            "Update source executable not found: {}",
            source_bin.display()
        )
    })?;
    if link_meta.file_type().is_symlink() || !link_meta.file_type().is_file() {
        bail!(
            "Refusing symlink or non-regular update source: {}",
            source_bin.display()
        );
    }
    let mut src_file = std::fs::File::open(source_bin)
        .with_context(|| format!("Failed to open update source {}", source_bin.display()))?;
    replace_binary_from_handle_atomically(&mut src_file, source_bin, target_bin, required_ext)
}

fn replace_binary_from_handle_atomically(
    src_file: &mut std::fs::File,
    source_bin: &Path,
    target_bin: &Path,
    required_ext: &str,
) -> Result<()> {
    use std::io::{Read, Seek};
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
        std::fs::canonicalize(target_bin)
            .with_context(|| format!("Failed to resolve symlink target {}", target_bin.display()))?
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
    let lower_target_name = file_name.to_ascii_lowercase();
    if !lower_target_name.ends_with(required_ext) {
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

    let bak_path = parent.join(format!(".{file_name}.update.old"));

    const MAX_UPDATE_BYTES: u64 = 250 * 1024 * 1024;
    let mut tmp = tempfile::NamedTempFile::new_in(parent).with_context(|| {
        format!(
            "Failed to create secure staging file in {}",
            parent.display()
        )
    })?;
    src_file.rewind()?;
    let written = std::io::copy(&mut src_file.take(MAX_UPDATE_BYTES + 1), tmp.as_file_mut())
        .with_context(|| {
            format!(
                "Failed to write updated executable into staging file in {}",
                parent.display()
            )
        })?;
    if written > MAX_UPDATE_BYTES {
        bail!("Update executable exceeds maximum allowed size (250 MiB)");
    }
    tmp.as_file().sync_all().with_context(|| {
        format!(
            "Failed to flush staged executable to disk in {}",
            parent.display()
        )
    })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        tmp.as_file()
            .set_permissions(std::fs::Permissions::from_mode(0o755))
            .with_context(|| {
                format!(
                    "Failed to set executable permissions on staged file in {}",
                    parent.display()
                )
            })?;
    }
    let tmp_path = tmp.into_temp_path();

    let _ = std::fs::remove_file(&bak_path);
    if let Err(e) = rename_with_retry(target_bin, &bak_path) {
        drop(tmp_path);
        return Err(e).with_context(|| {
            format!(
                "Failed to move running target {} aside for update",
                target_bin.display()
            )
        });
    }

    if let Err(e) = rename_with_retry(&tmp_path, target_bin) {
        drop(tmp_path);
        let _ = rename_with_retry(&bak_path, target_bin);
        return Err(e).with_context(|| {
            format!(
                "Failed to promote updated executable to {}",
                target_bin.display()
            )
        });
    }
    let _ = tmp_path.keep();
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

/// Remove any leftover `.{name}.update.old` / `.{name}.update.tmp` files adjacent to a portable exe.
pub fn cleanup_portable_update_artifacts(portable_exe: &Path) {
    let resolved =
        if std::fs::symlink_metadata(portable_exe).is_ok_and(|m| m.file_type().is_symlink()) {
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
