use crate::profile::models::ProfileItem;
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

const MAX_BACKUP_BYTES: usize = 100 * 1024 * 1024;
const PENDING_NAME: &str = "restore-pending.json";
const JOURNAL_NAME: &str = "restore-journal.json";
const FAILED_NAME: &str = "restore-failed.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupProfile {
    pub profile: ProfileItem,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Backup {
    pub format: String,
    pub version: u32,
    pub created_at: String,
    pub settings: Value,
    pub profiles: Vec<BackupProfile>,
    pub themes: Vec<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileRecord {
    pub name: String,
    pub content: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RestoreJournal {
    committed: bool,
    files: Vec<FileRecord>,
}

pub fn is_safe_id(id: &str) -> bool {
    if id.is_empty() || id.len() > 64 {
        return false;
    }
    if !id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return false;
    }
    let lower = id.to_ascii_lowercase();
    let reserved = [
        "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7",
        "com8", "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
    ];
    !reserved.contains(&lower.as_str())
}

fn target_path(root: &Path, name: &str) -> Result<PathBuf> {
    if name != "settings.json" && name != "profiles.json" {
        let parts: Vec<&str> = name.split('/').collect();
        if parts.len() != 2 {
            bail!("Unsafe restore path: {}", name);
        }
        let dir = parts[0];
        let file = parts[1];
        if dir != "profiles" && dir != "themes" {
            bail!("Unsafe restore path: {}", name);
        }
        let expected_ext = if dir == "profiles" { "yaml" } else { "json" };
        let (stem, ext) = file
            .rsplit_once('.')
            .ok_or_else(|| anyhow::anyhow!("Unsafe restore path: {}", name))?;
        if ext != expected_ext || !is_safe_id(stem) {
            bail!("Unsafe restore path: {}", name);
        }
    }
    let path = root.join(name);
    // Ensure path is strictly inside root
    if !path.starts_with(root) {
        bail!("Unsafe restore path escapes root: {}", name);
    }
    Ok(path)
}

fn atomic_write(path: &Path, content: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let temp = path.with_extension(format!("tmp.{}", uuid::Uuid::new_v4()));
    fs::write(&temp, content)?;
    fs::rename(&temp, path)?;
    Ok(())
}

pub fn parse_backup(content: &str) -> Result<Backup> {
    if content.len() > MAX_BACKUP_BYTES {
        bail!("Backup exceeds 100 MB");
    }
    let backup: Backup = serde_json::from_str(content).context("Unsupported backup format")?;
    if backup.format != "qzyrium-backup" || backup.version != 1 {
        bail!("Unsupported backup format");
    }
    if chrono::DateTime::parse_from_rfc3339(&backup.created_at).is_err() {
        bail!("Invalid backup createdAt timestamp");
    }
    if !backup.settings.is_object() {
        bail!("Invalid backup settings");
    }
    if let Some(port) = backup.settings["kernel"]["mixedPort"].as_i64() {
        if port < 0 || port > 65535 {
            bail!("Invalid kernel port in backup settings");
        }
    }

    let mut profile_ids = HashSet::new();
    for item in &backup.profiles {
        let profile = &item.profile;
        if !is_safe_id(&profile.id) {
            bail!("Invalid backup profile ID: {}", profile.id);
        }
        let lower = profile.id.to_ascii_lowercase();
        if !profile_ids.insert(lower) {
            bail!("Duplicate backup profile ID: {}", profile.id);
        }
        if profile.name.trim().is_empty() {
            bail!("Missing backup profile name");
        }
        if !["local", "remote"].contains(&profile.profile_type.as_str()) {
            bail!("Invalid backup profile type: {}", profile.profile_type);
        }
        if !item.content.trim().is_empty() {
            let parsed: Value =
                serde_yaml::from_str(&item.content).context("Profile YAML must be a mapping")?;
            if !parsed.is_object() {
                bail!("Profile YAML must be a mapping");
            }
        }
    }

    if let Some(active_id) = backup.settings["activeProfileId"].as_str() {
        if !active_id.is_empty()
            && !backup
                .profiles
                .iter()
                .any(|p| p.profile.id == active_id)
        {
            bail!("Backup references a missing active profile: {}", active_id);
        }
    }

    let mut theme_ids = HashSet::new();
    for theme in &backup.themes {
        let id = theme["id"]
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("Missing theme ID"))?;
        if !is_safe_id(id) {
            bail!("Invalid theme ID: {}", id);
        }
        let lower = id.to_ascii_lowercase();
        if !theme_ids.insert(lower) {
            bail!("Duplicate theme ID: {}", id);
        }
    }

    Ok(backup)
}

pub fn stage_backup_restore(root: &Path, backup: &Backup) -> Result<()> {
    let serialized = serde_json::to_string_pretty(backup)?;
    // Re-verify that it parses correctly before saving
    parse_backup(&serialized)?;
    atomic_write(&root.join(PENDING_NAME), serialized.as_bytes())?;
    Ok(())
}

fn read_optional(path: &Path) -> Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(s) => Ok(Some(s)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn write_records(root: &Path, files: &[FileRecord]) -> Result<()> {
    for file in files {
        let path = target_path(root, &file.name)?;
        if let Some(content) = &file.content {
            atomic_write(&path, content.as_bytes())?;
        } else if path.exists() {
            let _ = fs::remove_file(path);
        }
    }
    Ok(())
}

/// Applies any staged backup or recovers an interrupted restore transaction.
/// Safe to run before any services open files on startup.
pub fn apply_pending_backup(root: &Path) -> Result<bool> {
    let journal_path = root.join(JOURNAL_NAME);
    let pending_path = root.join(PENDING_NAME);

    // If an interrupted journal exists, recover or finish transaction first
    if let Some(journal_str) = read_optional(&journal_path)? {
        let journal: RestoreJournal =
            serde_json::from_str(&journal_str).context("Invalid restore journal")?;
        for file in &journal.files {
            target_path(root, &file.name)?;
        }
        if !journal.committed {
            write_records(root, &journal.files)?;
        } else if pending_path.exists() {
            let _ = fs::remove_file(&pending_path);
        }
        let _ = fs::remove_file(&journal_path);
    }

    let Some(pending_str) = read_optional(&pending_path)? else {
        return Ok(false);
    };

    let backup = match parse_backup(&pending_str) {
        Ok(b) => b,
        Err(e) => {
            let _ = fs::rename(&pending_path, root.join(FAILED_NAME));
            return Err(e);
        }
    };

    let profiles_metadata = serde_json::json!({
        "activeId": backup.settings.get("activeProfileId").and_then(|v| v.as_str()),
        "items": backup.profiles.iter().map(|item| &item.profile).collect::<Vec<_>>()
    });

    let mut files: Vec<FileRecord> = vec![
        FileRecord {
            name: "settings.json".into(),
            content: Some(serde_json::to_string_pretty(&backup.settings)?),
        },
        FileRecord {
            name: "profiles.json".into(),
            content: Some(serde_json::to_string_pretty(&profiles_metadata)?),
        },
    ];

    for item in &backup.profiles {
        files.push(FileRecord {
            name: format!("profiles/{}.yaml", item.profile.id),
            content: Some(item.content.clone()),
        });
    }

    for theme in &backup.themes {
        let id = theme["id"].as_str().unwrap();
        files.push(FileRecord {
            name: format!("themes/{}.json", id),
            content: Some(serde_json::to_string_pretty(theme)?),
        });
    }

    let included: HashSet<String> = files.iter().map(|f| f.name.clone()).collect();

    // Check for existing files in profiles and themes that are not in the backup to delete them
    for dir_name in &["profiles", "themes"] {
        let dir_path = root.join(dir_name);
        if let Ok(entries) = fs::read_dir(dir_path) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                let ext = if *dir_name == "profiles" { ".yaml" } else { ".json" };
                if !name.ends_with(ext) {
                    continue;
                }
                let relative = format!("{}/{}", dir_name, name);
                if included.contains(&relative) {
                    continue;
                }
                if target_path(root, &relative).is_ok() {
                    files.push(FileRecord {
                        name: relative,
                        content: None,
                    });
                }
            }
        }
    }

    // Capture previous contents for rollback journal
    let mut previous = Vec::new();
    for file in &files {
        let path = target_path(root, &file.name)?;
        previous.push(FileRecord {
            name: file.name.clone(),
            content: read_optional(&path)?,
        });
    }

    let uncommitted_journal = RestoreJournal {
        committed: false,
        files: previous.clone(),
    };
    atomic_write(
        &journal_path,
        serde_json::to_string_pretty(&uncommitted_journal)?.as_bytes(),
    )?;

    let write_res = write_records(root, &files);
    if let Err(e) = write_res {
        // Rollback
        let _ = write_records(root, &previous);
        let _ = fs::remove_file(&journal_path);
        let _ = fs::rename(&pending_path, root.join(FAILED_NAME));
        return Err(e);
    }

    let committed_journal = RestoreJournal {
        committed: true,
        files: previous,
    };
    atomic_write(
        &journal_path,
        serde_json::to_string_pretty(&committed_journal)?.as_bytes(),
    )?;

    let _ = fs::remove_file(&pending_path);
    let _ = fs::remove_file(&journal_path);

    Ok(true)
}
