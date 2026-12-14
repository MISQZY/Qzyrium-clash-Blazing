use anyhow::{bail, Context, Result};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;

/// Validate that an ID (profile ID, theme ID, localization ID) is safe for filesystem filenames.
pub fn is_safe_identifier(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        && !id.contains("..")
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

/// Persist a sibling file without unlinking the destination on rename failure.
pub fn write_atomic(path: &Path, content: &[u8], keep_backup: bool) -> Result<()> {
    let file = stage(path, content)?;
    if keep_backup && path.try_exists()? {
        let old = fs::read(path)?;
        stage(path, &old)?.persist(backup_path(path))?;
    }
    file.persist(path)
        .with_context(|| format!("Cannot replace {}", path.display()))?;
    Ok(())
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
        let new = stage(path, content)?;
        let old = if path.try_exists()? {
            let bytes = fs::read(path)?;
            if backup {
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
            if let Err(err) = new.persist(&target) {
                let mut failures = Vec::new();
                for (path, original) in applied.into_iter().rev() {
                    let result = match original {
                        Some(file) => file.persist(&path).map(|_| ()).map_err(|e| e.error),
                        None => fs::remove_file(&path),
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
                return Err(err).with_context(|| format!("Cannot replace {}", target.display()));
            }
            applied.push((target, old));
        }
        Ok(())
    }
}

/// Parse both candidates before deciding to use defaults. Repair the primary
/// without copying corrupt bytes into the last known good backup.
pub(crate) fn read_checked<T>(path: &Path, parse: impl Fn(&str) -> Option<T>) -> Option<T> {
    if let Some(value) = fs::read_to_string(path).ok().and_then(|s| parse(&s)) {
        return Some(value);
    }
    let text = fs::read_to_string(backup_path(path)).ok()?;
    let value = parse(&text)?;
    if let Err(err) = write_atomic(path, text.as_bytes(), false) {
        tracing::warn!("Failed to restore {}: {}", path.display(), err);
    }
    Some(value)
}

pub fn read_with_backup_fallback(path: &Path) -> Option<String> {
    read_checked(path, |text| {
        (!text.trim().is_empty()).then(|| text.to_owned())
    })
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
}
