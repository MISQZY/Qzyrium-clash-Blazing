use anyhow::{bail, Context, Result};
use ring::digest::{digest, Context as DigestContext, SHA256};
use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use tempfile::NamedTempFile;

/// Resolve a relative provider file path strictly confined inside `base_dir`,
/// rejecting absolute paths, `..` traversal, symlinks/reparse points, and non-regular files.
pub fn resolve_safe_provider_path(base_dir: &Path, raw: &str) -> Option<PathBuf> {
    if base_dir.as_os_str().is_empty() {
        return None;
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let p = Path::new(trimmed);
    if p.is_absolute() {
        return None;
    }
    let mut clean = PathBuf::new();
    for comp in p.components() {
        match comp {
            Component::CurDir => {}
            Component::Normal(part) => clean.push(part),
            _ => return None,
        }
    }
    if clean.as_os_str().is_empty() {
        return None;
    }
    let candidate = base_dir.join(clean);
    let link_meta = fs::symlink_metadata(&candidate).ok()?;
    if link_meta.file_type().is_symlink() || !link_meta.file_type().is_file() {
        return None;
    }
    let canon_base = fs::canonicalize(base_dir).ok()?;
    let canon_target = fs::canonicalize(&candidate).ok()?;
    if !canon_target.starts_with(&canon_base) {
        return None;
    }
    Some(canon_target)
}

/// Compute lowercase hex-encoded SHA-256 digest of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(digest(&SHA256, bytes).as_ref())
}

/// Stream a reader up to `max_bytes` and compute its lowercase hex-encoded SHA-256 digest.
pub fn sha256_reader_capped<R: Read>(reader: R, max_bytes: u64) -> Result<String> {
    let mut limited = reader.take(max_bytes.saturating_add(1));
    let mut hasher = DigestContext::new(&SHA256);
    let mut buf = [0u8; 64 * 1024];
    let mut total: u64 = 0;
    loop {
        let n = limited
            .read(&mut buf)
            .context("Failed to read stream for SHA-256 hashing")?;
        if n == 0 {
            break;
        }
        total = total.saturating_add(n as u64);
        if total > max_bytes {
            bail!("Input exceeds {max_bytes} byte limit");
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finish().as_ref()))
}

/// Stream a file and compute its lowercase hex-encoded SHA-256 digest.
pub fn sha256_file(path: &Path) -> Result<String> {
    let mut file = fs::File::open(path)
        .with_context(|| format!("Failed to open {} for SHA-256 hashing", path.display()))?;
    let mut hasher = DigestContext::new(&SHA256);
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .with_context(|| format!("Failed to read {} for SHA-256 hashing", path.display()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finish().as_ref()))
}

/// Compute the first 16 lowercase hex characters of the SHA-256 digest of `bytes`.
pub fn sha256_short_16(bytes: &[u8]) -> String {
    sha256_hex(bytes)[..16].to_string()
}

/// Return true if `s` is a valid 64-character ASCII hexadecimal SHA-256 string.
pub fn is_valid_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Verify that `bytes` match the `expected` 64-char hex SHA-256 digest (case-insensitive).
pub fn verify_sha256(bytes: &[u8], expected: &str, label: &str) -> Result<()> {
    let expected_norm = expected.trim().to_ascii_lowercase();
    if !is_valid_sha256_hex(&expected_norm) {
        bail!("Invalid expected SHA-256 checksum for {}", label);
    }
    let actual = sha256_hex(bytes);
    if actual != expected_norm {
        bail!(
            "{} SHA-256 mismatch (expected {}, got {})",
            label,
            expected_norm,
            actual
        );
    }
    Ok(())
}

/// Return true if `segment`'s filename stem (before the first `.`) is a reserved
/// Windows device name (`CON`, `PRN`, `AUX`, `NUL`, `COM1`..`COM9`, `LPT1`..`LPT9`),
/// matched case-insensitively.
pub fn is_windows_reserved_name(segment: &str) -> bool {
    let stem = segment.split('.').next().unwrap_or(segment);
    matches!(
        stem.to_ascii_uppercase().as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

/// Validate that an ID (profile ID, theme ID, localization ID) is safe for filesystem filenames.
pub fn is_safe_identifier(id: &str) -> bool {
    if id.is_empty()
        || id.len() > 128
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        || id.contains("..")
    {
        return false;
    }
    !is_windows_reserved_name(id)
}

/// Ensure identifier is safe or return error.
pub fn ensure_safe_identifier(id: &str) -> Result<()> {
    if !is_safe_identifier(id) {
        bail!("Unsafe identifier: {}", id);
    }
    Ok(())
}

fn backup_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".bak");
    PathBuf::from(name)
}

fn stage(path: &Path, content: &[u8]) -> Result<NamedTempFile> {
    let dir = path.parent().context("Missing destination directory")?;
    fs::create_dir_all(dir)?;
    let mut file = NamedTempFile::new_in(dir)?;
    file.write_all(content)?;
    file.as_file().sync_all()?;
    Ok(file)
}

/// Returns `true` when an I/O error looks like a transient Windows sharing/AV lock
/// (`ERROR_ACCESS_DENIED`, `ERROR_SHARING_VIOLATION`, `ERROR_LOCK_VIOLATION`).
pub fn is_transient_windows_lock(e: &std::io::Error) -> bool {
    #[cfg(windows)]
    {
        e.kind() == std::io::ErrorKind::PermissionDenied
            || matches!(e.raw_os_error(), Some(5 | 32 | 33))
    }
    #[cfg(not(windows))]
    {
        let _ = e;
        false
    }
}

/// Rename `src` to `dst`, retrying briefly on transient Windows sharing/AV locks.
pub fn rename_with_retry(src: &Path, dst: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        const RETRY_DELAYS_MS: [u64; 8] = [10, 20, 40, 60, 80, 100, 120, 150];
        for delay_ms in RETRY_DELAYS_MS {
            match fs::rename(src, dst) {
                Ok(()) => return Ok(()),
                Err(err) if is_transient_windows_lock(&err) => {
                    std::thread::sleep(std::time::Duration::from_millis(delay_ms));
                }
                Err(err) => return Err(err),
            }
        }
    }
    fs::rename(src, dst)
}

#[cfg(windows)]
pub(crate) fn persist_with_retry(mut file: NamedTempFile, target: &Path) -> Result<()> {
    const RETRY_DELAYS_MS: [u64; 8] = [10, 20, 40, 60, 80, 100, 120, 150];
    for delay_ms in RETRY_DELAYS_MS {
        match file.persist(target) {
            Ok(_) => return Ok(()),
            Err(err) => {
                if !is_transient_windows_lock(&err.error) {
                    return Err(err.error)
                        .with_context(|| format!("Cannot replace {}", target.display()));
                }
                file = err.file;
                std::thread::sleep(std::time::Duration::from_millis(delay_ms));
            }
        }
    }
    file.persist(target)
        .map(|_| ())
        .map_err(|e| e.error)
        .with_context(|| format!("Cannot replace {}", target.display()))
}

#[cfg(not(windows))]
pub(crate) fn persist_with_retry(file: NamedTempFile, target: &Path) -> Result<()> {
    file.persist(target)
        .map(|_| ())
        .map_err(|e| e.error)
        .with_context(|| format!("Cannot replace {}", target.display()))
}

/// Stream `src` into a sibling temp file of `dst`, optionally enforcing `max_bytes`,
/// verifying `expected_sha256`, and setting `0o755` on Unix, then atomically persist to `dst`.
/// Returns the lowercase hex SHA-256 digest of the copied file.
pub fn copy_file_atomic_with_limit(
    src: &Path,
    dst: &Path,
    max_bytes: u64,
    expected_sha256: Option<&str>,
    executable: bool,
) -> Result<u64> {
    copy_file_atomic_with_hash(src, dst, max_bytes, expected_sha256, executable).map(|(n, _)| n)
}

/// Same as [`copy_file_atomic_with_limit`] but also returns the computed SHA-256 hex digest.
pub fn copy_file_atomic_with_hash(
    src: &Path,
    dst: &Path,
    max_bytes: u64,
    expected_sha256: Option<&str>,
    executable: bool,
) -> Result<(u64, String)> {
    let dir = dst.parent().context("Missing destination directory")?;
    fs::create_dir_all(dir)?;
    let mut reader = fs::File::open(src)
        .with_context(|| format!("Failed to open source file {}", src.display()))?;
    let mut tmp = NamedTempFile::new_in(dir)?;
    let mut hasher = DigestContext::new(&SHA256);
    let mut buf = [0u8; 64 * 1024];
    let mut total: u64 = 0;
    loop {
        let n = reader
            .read(&mut buf)
            .with_context(|| format!("Failed to read source file {}", src.display()))?;
        if n == 0 {
            break;
        }
        total = total.saturating_add(n as u64);
        if total > max_bytes {
            bail!(
                "Source file {} exceeds maximum size limit ({} bytes)",
                src.display(),
                max_bytes
            );
        }
        hasher.update(&buf[..n]);
        tmp.write_all(&buf[..n])?;
    }
    let actual_sha = hex::encode(hasher.finish().as_ref());
    if let Some(expected) = expected_sha256 {
        let expected_norm = expected.trim().to_ascii_lowercase();
        if !is_valid_sha256_hex(&expected_norm) {
            bail!("Invalid expected SHA-256 checksum for {}", src.display());
        }
        if actual_sha != expected_norm {
            bail!(
                "{} SHA-256 mismatch (expected {}, got {})",
                src.display(),
                expected_norm,
                actual_sha
            );
        }
    }
    #[cfg(unix)]
    if executable {
        use std::os::unix::fs::PermissionsExt;
        tmp.as_file()
            .set_permissions(fs::Permissions::from_mode(0o755))
            .with_context(|| format!("Failed to set 0o755 permissions on {}", dst.display()))?;
    }
    #[cfg(not(unix))]
    let _ = executable;
    tmp.as_file().sync_all()?;
    persist_with_retry(tmp, dst)?;
    Ok((total, actual_sha))
}

/// Persist a sibling file without unlinking the destination on rename failure.
pub fn write_atomic(path: &Path, content: &[u8], keep_backup: bool) -> Result<()> {
    write_atomic_checked(path, content, keep_backup, |_| true)
}

/// Persist a sibling file without unlinking the destination on rename failure.
/// When `keep_backup` is true and `path` exists, the existing bytes are copied to
/// `.bak` only if `validate_backup` returns `true` so a corrupt primary file can
/// never overwrite a valid last-known-good backup.
pub fn write_atomic_checked(
    path: &Path,
    content: &[u8],
    keep_backup: bool,
    validate_backup: impl Fn(&[u8]) -> bool,
) -> Result<()> {
    let file = stage(path, content)?;
    if keep_backup && path.try_exists()? {
        let old = fs::read(path)?;
        if validate_backup(&old) {
            persist_with_retry(stage(path, &old)?, &backup_path(path))?;
        }
    }
    persist_with_retry(file, path)
}

/// Atomically write an executable file and set `0o755` permissions on Unix platforms
/// BEFORE persisting so there is never a `0o600` window at the target path.
pub fn write_atomic_executable(path: &Path, content: &[u8], keep_backup: bool) -> Result<()> {
    let file = stage(path, content)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.as_file()
            .set_permissions(fs::Permissions::from_mode(0o755))
            .with_context(|| format!("Failed to set 0o755 permissions on {}", path.display()))?;
    }
    if keep_backup && path.try_exists()? {
        let old = fs::read(path)?;
        persist_with_retry(stage(path, &old)?, &backup_path(path))?;
    }
    persist_with_retry(file, path)
}

struct Replacement {
    target: PathBuf,
    new: NamedTempFile,
    old: Option<NamedTempFile>,
}

/// Stage every write before modifying the first destination. On a commit error
/// restore already replaced files in reverse order. A process crash between
/// different renames still requires recovery from the individual backups.
#[derive(Default)]
pub(crate) struct WriteBatch(Vec<Replacement>);

impl WriteBatch {
    pub fn add(&mut self, path: &Path, content: &[u8], backup: bool) -> Result<()> {
        self.add_checked(path, content, backup, |_| true)
    }

    /// Stage a replacement for `path`, only updating `path.bak` when `backup == true` AND
    /// `is_valid_existing(&existing_bytes)` confirms the current on-disk file is not corrupt.
    pub fn add_checked(
        &mut self,
        path: &Path,
        content: &[u8],
        backup: bool,
        is_valid_existing: impl Fn(&[u8]) -> bool,
    ) -> Result<()> {
        let new = stage(path, content)?;
        let old = if path.try_exists()? {
            let bytes = fs::read(path)?;
            if backup && is_valid_existing(&bytes) {
                self.add(&backup_path(path), &bytes, false)?;
            }
            Some(stage(path, &bytes)?)
        } else {
            None
        };
        self.0.push(Replacement {
            target: path.to_owned(),
            new,
            old,
        });
        Ok(())
    }

    pub fn commit(self) -> Result<()> {
        let mut applied: Vec<(PathBuf, Option<NamedTempFile>)> = Vec::new();
        for Replacement { target, new, old } in self.0 {
            if let Err(err) = persist_with_retry(new, &target) {
                let mut failures = Vec::new();
                for (path, original) in applied.into_iter().rev() {
                    let result = match original {
                        Some(file) => persist_with_retry(file, &path).map_err(|e| e.to_string()),
                        None => fs::remove_file(&path).map_err(|e| e.to_string()),
                    };
                    if let Err(error) = result {
                        failures.push(format!("{}: {}", path.display(), error));
                    }
                }
                if !failures.is_empty() {
                    bail!(
                        "Failed to replace {}: {}; rollback failed: {}",
                        target.display(),
                        err,
                        failures.join(", ")
                    );
                }
                return Err(err);
            }
            applied.push((target, old));
        }
        Ok(())
    }
}

/// Parse both candidates before deciding to use defaults. Repair the primary
/// without copying corrupt bytes into the last known good backup.
pub(crate) fn read_checked<T>(path: &Path, parse: impl Fn(&str) -> Option<T>) -> Option<T> {
    if let Some(value) = fs::read_to_string(path)
        .ok()
        .and_then(|s| parse(s.strip_prefix('\u{feff}').unwrap_or(&s)))
    {
        return Some(value);
    }
    let text = fs::read_to_string(backup_path(path)).ok()?;
    let clean = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let value = parse(clean)?;
    if let Err(err) = write_atomic(path, clean.as_bytes(), false) {
        tracing::warn!("Failed to restore {}: {}", path.display(), err);
    }
    Some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_rolls_back_previous_renames_if_later_commit_fails() {
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("first");
        let second = dir.path().join("second");
        fs::write(&first, b"old").unwrap();
        let mut batch = WriteBatch::default();
        batch.add(&first, b"new", true).unwrap();
        batch.add(&second, b"new", false).unwrap();
        fs::create_dir(&second).unwrap();
        assert!(batch.commit().is_err());
        assert_eq!(fs::read(&first).unwrap(), b"old");
        assert!(!backup_path(&first).exists());
        assert!(second.is_dir());
    }

    #[test]
    fn sha256_file_and_rename_with_retry_work() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("a.bin");
        let dst = dir.path().join("b.bin");
        let payload = b"qzyrium-core-test-payload";
        fs::write(&src, payload).unwrap();
        assert_eq!(sha256_file(&src).unwrap(), sha256_hex(payload));
        rename_with_retry(&src, &dst).unwrap();
        assert!(!src.exists());
        assert_eq!(fs::read(&dst).unwrap(), payload);
    }

    #[test]
    fn write_atomic_executable_writes_and_keeps_backup() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("tool.bin");
        write_atomic_executable(&bin, b"v1", true).unwrap();
        assert_eq!(fs::read(&bin).unwrap(), b"v1");
        write_atomic_executable(&bin, b"v2", true).unwrap();
        assert_eq!(fs::read(&bin).unwrap(), b"v2");
        assert_eq!(fs::read(backup_path(&bin)).unwrap(), b"v1");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&bin).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o755);
        }
    }

    #[test]
    fn windows_reserved_names_and_safe_identifiers() {
        for name in ["CON", "con", "nul.txt", "COM1.yaml", "lpt9.json", "AUX"] {
            assert!(is_windows_reserved_name(name), "expected reserved: {name}");
        }
        for name in ["config", "com10", "lpt0", "my-profile", ""] {
            assert!(!is_windows_reserved_name(name), "expected allowed: {name}");
        }
        assert!(!is_safe_identifier("con"));
        assert!(!is_safe_identifier("LPT1"));
        assert!(is_safe_identifier("profile_1-ok"));
    }

    #[test]
    fn write_atomic_checked_preserves_valid_backup_when_primary_is_corrupt() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("state.json");
        let bak = backup_path(&target);
        fs::write(&bak, br#"{"good":1}"#).unwrap();
        fs::write(&target, b"{corrupt").unwrap();

        let is_json = |bytes: &[u8]| serde_json::from_slice::<serde_json::Value>(bytes).is_ok();

        // Simulate read_checked recovering from .bak while primary stayed corrupt (e.g. failed repair)
        let recovered = read_checked(&target, |s| {
            serde_json::from_str::<serde_json::Value>(s).ok()
        });
        assert_eq!(recovered.unwrap()["good"], 1);
        // Re-corrupt primary to simulate failed repair write
        fs::write(&target, b"{corrupt").unwrap();

        // Subsequent write must NOT copy corrupt primary over the valid .bak
        write_atomic_checked(&target, br#"{"good":2}"#, true, is_json).unwrap();
        assert_eq!(fs::read(&target).unwrap(), br#"{"good":2}"#);
        assert_eq!(fs::read(&bak).unwrap(), br#"{"good":1}"#);

        // Next write after primary is valid again updates .bak normally
        write_atomic_checked(&target, br#"{"good":3}"#, true, is_json).unwrap();
        assert_eq!(fs::read(&target).unwrap(), br#"{"good":3}"#);
        assert_eq!(fs::read(&bak).unwrap(), br#"{"good":2}"#);
    }

    #[test]
    fn sha256_reader_capped_enforces_exact_boundary() {
        let data = b"hello world";
        assert_eq!(
            sha256_reader_capped(std::io::Cursor::new(data), data.len() as u64).unwrap(),
            sha256_hex(data)
        );
        assert!(sha256_reader_capped(std::io::Cursor::new(data), (data.len() - 1) as u64).is_err());
    }
}
