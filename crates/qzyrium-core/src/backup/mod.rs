mod crypto;
#[cfg(feature = "backup-zip")]
mod diagnostics;
mod mobile;

pub use crypto::{decrypt_backup_json, encrypt_backup_json, is_encrypted_backup_json};
#[cfg(feature = "backup-zip")]
pub use diagnostics::{export_diagnostics_zip, redact_diagnostic_text};
pub use mobile::normalize_mobile_backup_json;

use crate::atomic::WriteBatch;
use crate::models::ProfileItem;
use crate::profile_manager::ProfileManager;
use crate::settings::SettingService;
use crate::themes::{CustomThemePack, ThemeStore};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::Path;

const MAX_BACKUP_BYTES: usize = 100 * 1024 * 1024;

/// Export backup JSON, optionally encrypting it with `password` when provided and non-empty.
pub async fn export_backup_json_with_password(
    settings_svc: &SettingService,
    profile_mgr: &ProfileManager,
    data_dir: &Path,
    app_version: &str,
    password: Option<&str>,
) -> Result<String> {
    let plain = export_backup_json(settings_svc, profile_mgr, data_dir, app_version).await?;
    let Some(pw) = password.filter(|p| !p.is_empty()) else {
        return Ok(plain);
    };
    let pw_owned = pw.to_string();
    tokio::task::spawn_blocking(move || encrypt_backup_json(&plain, &pw_owned))
        .await
        .context("Backup encryption task panicked")?
}

/// Import a plain OR password-encrypted backup JSON archive.
pub async fn import_backup_json_with_password(
    raw_json: &str,
    password: Option<&str>,
    settings_svc: &SettingService,
    profile_mgr: &ProfileManager,
    data_dir: &Path,
) -> Result<BackupArchive> {
    if raw_json.len() > MAX_BACKUP_BYTES {
        bail!("Backup JSON exceeds 100 MiB size limit");
    }
    let plain = if is_encrypted_backup_json(raw_json) {
        let Some(pw) = password.filter(|p| !p.is_empty()) else {
            bail!("Encrypted backup requires a password");
        };
        let raw_owned = raw_json.to_string();
        let pw_owned = pw.to_string();
        tokio::task::spawn_blocking(move || decrypt_backup_json(&raw_owned, &pw_owned))
            .await
            .context("Backup decryption task panicked")??
    } else {
        raw_json.to_string()
    };
    import_backup_json(&plain, settings_svc, profile_mgr, data_dir).await
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupArchive {
    pub format: String, // "qzyrium-backup"
    pub version: u32,   // 1
    #[serde(alias = "createdAt", default)]
    pub exported_at: String,
    #[serde(default)]
    pub app_version: String,
    pub settings: Value,
    pub profiles: Vec<ProfileItem>,
    #[serde(default)]
    pub profile_contents: HashMap<String, String>,
    #[serde(default)]
    pub themes: Vec<CustomThemePack>,
}

/// Also accepts classic Electron backup format where `profiles` is `[{ profile, content }]`.
fn parse_backup_archive(raw_json: &str) -> Result<BackupArchive> {
    if raw_json.len() > MAX_BACKUP_BYTES {
        bail!("Backup JSON exceeds 100 MiB size limit");
    }
    if let Ok(archive) = serde_json::from_str::<BackupArchive>(raw_json) {
        return Ok(archive);
    }
    let val: Value = serde_json::from_str(raw_json).context("Invalid Qzyrium backup JSON")?;
    let format = val["format"].as_str().unwrap_or("").to_string();
    let version = val["version"]
        .as_u64()
        .and_then(|v| u32::try_from(v).ok())
        .unwrap_or(0);
    let exported_at = val["exportedAt"]
        .as_str()
        .or_else(|| val["createdAt"].as_str())
        .unwrap_or("")
        .to_string();
    let app_version = val["appVersion"].as_str().unwrap_or("").to_string();
    let settings = val
        .get("settings")
        .cloned()
        .context("Missing settings in backup")?;
    let mut profiles = Vec::new();
    let mut profile_contents = HashMap::new();
    if let Some(arr) = val.get("profiles").and_then(|v| v.as_array()) {
        for entry in arr {
            if let Some(p_val) = entry.get("profile") {
                let item: ProfileItem =
                    serde_json::from_value(p_val.clone()).context("Invalid profile entry")?;
                let content = entry
                    .get("content")
                    .and_then(|v| v.as_str())
                    .context("Missing profile content in classic backup")?
                    .to_string();
                profile_contents.insert(item.id.clone(), content);
                profiles.push(item);
            } else {
                let item: ProfileItem =
                    serde_json::from_value(entry.clone()).context("Invalid profile entry")?;
                profiles.push(item);
            }
        }
    }
    if let Some(map) = val.get("profileContents").and_then(|v| v.as_object()) {
        for (k, v) in map {
            if let Some(s) = v.as_str() {
                profile_contents.insert(k.clone(), s.to_string());
            }
        }
    }
    let themes: Vec<CustomThemePack> = val
        .get("themes")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    Ok(BackupArchive {
        format,
        version,
        exported_at,
        app_version,
        settings,
        profiles,
        profile_contents,
        themes,
    })
}

pub async fn export_backup_json(
    settings_svc: &SettingService,
    profile_mgr: &ProfileManager,
    data_dir: &Path,
    app_version: &str,
) -> Result<String> {
    // Keep this lock order in sync with import to snapshot metadata and files together.
    let settings_guard = settings_svc.cache.lock().await;
    let profiles_guard = profile_mgr.profiles.lock().await;
    let active = profile_mgr.active_id.lock().await;
    let profiles = profiles_guard.clone();
    if active
        .as_ref()
        .is_some_and(|id| !profiles.iter().any(|p| p.id == *id))
    {
        bail!("Cannot export a backup with a missing active profile");
    }
    let mut settings = settings_guard.clone();
    settings["activeProfileId"] = json!(active
        .as_deref()
        .or_else(|| profiles.first().map(|p| p.id.as_str())));

    let profile_data_dir = profile_mgr.data_dir().to_path_buf();
    let theme_data_dir = data_dir.to_path_buf();
    let app_version_owned = app_version.to_string();

    let archive = tokio::task::spawn_blocking(move || -> Result<BackupArchive> {
        let mut profile_contents = HashMap::new();
        for p in &profiles {
            let content = crate::profile_manager::read_profile_in(&profile_data_dir, &p.id)?;
            profile_contents.insert(p.id.clone(), content);
        }
        let themes = ThemeStore::new(&theme_data_dir).load_all();

        Ok(BackupArchive {
            format: "qzyrium-backup".to_string(),
            version: 1,
            exported_at: chrono::Utc::now().to_rfc3339(),
            app_version: app_version_owned,
            settings,
            profiles,
            profile_contents,
            themes,
        })
    })
    .await
    .context("Backup export task panicked")??;

    drop(active);
    drop(profiles_guard);
    drop(settings_guard);

    tokio::task::spawn_blocking(move || Ok(serde_json::to_string_pretty(&archive)?))
        .await
        .context("Backup serialization task panicked")?
}

pub async fn import_backup_json(
    raw_json: &str,
    settings_svc: &SettingService,
    profile_mgr: &ProfileManager,
    data_dir: &Path,
) -> Result<BackupArchive> {
    let raw_owned = raw_json.to_string();
    let mut archive = tokio::task::spawn_blocking(move || parse_backup_archive(&raw_owned))
        .await
        .context("Backup parse task panicked")??;
    if archive.format != "qzyrium-backup" || archive.version != 1 {
        bail!("Unsupported backup format or version");
    }

    let mut normalized = SettingService::normalize(&archive.settings)?;
    for profile in &mut archive.profiles {
        if let Some(raw_url) = profile.support_url.as_deref() {
            profile.support_url = crate::net::validate_external_open_url(raw_url).ok();
        }
        if let Some(raw_url) = profile.home_url.as_deref() {
            profile.home_url = crate::net::validate_external_open_url(raw_url).ok();
        }
    }
    let active_id = match &normalized["activeProfileId"] {
        Value::Null => archive.profiles.first().map(|p| p.id.clone()),
        Value::String(id) if archive.profiles.iter().any(|p| p.id == *id) => Some(id.clone()),
        _ => bail!("Active profile is missing from backup"),
    };
    normalized["activeProfileId"] = json!(active_id);
    let mut themes = HashSet::new();
    for pack in &archive.themes {
        ThemeStore::validate(pack)?;
        if !themes.insert(pack.id.to_ascii_lowercase()) {
            bail!("Duplicate theme ID");
        }
    }

    let mut settings = settings_svc.cache.lock().await;
    let mut profiles = profile_mgr.profiles.lock().await;
    let mut active = profile_mgr.active_id.lock().await;

    let profile_data_dir = profile_mgr.data_dir().to_path_buf();
    let profiles_file = profile_mgr.profiles_file().to_path_buf();
    let config_path = settings_svc.config_path().to_path_buf();
    let data_dir_owned = data_dir.to_path_buf();
    let normalized_bytes = serde_json::to_vec_pretty(&normalized)?;
    let archive_profiles = archive.profiles.clone();
    let archive_contents = archive.profile_contents.clone();
    let archive_themes = archive.themes.clone();

    tokio::task::spawn_blocking(move || -> Result<()> {
        let mut batch = WriteBatch::default();
        crate::profile_manager::stage_profiles_in(
            &profile_data_dir,
            &profiles_file,
            &mut batch,
            &archive_profiles,
            &archive_contents,
        )?;
        for pack in &archive_themes {
            let path = data_dir_owned
                .join("themes")
                .join(format!("{}.json", pack.id));
            batch.add(&path, &serde_json::to_vec_pretty(pack)?, false)?;
        }
        batch.add(&config_path, &normalized_bytes, true)?;
        batch.commit()?;

        // Clean up orphaned profile YAML files and custom themes not present in restored backup
        // Compare ASCII-lowercased IDs so Windows case-preserving NTFS never deletes a restored profile.
        let keep_profiles: HashSet<String> = archive_profiles
            .iter()
            .map(|p| p.id.to_ascii_lowercase())
            .collect();
        if let Ok(entries) = std::fs::read_dir(profile_data_dir.join("profiles")) {
            for entry in entries.flatten() {
                let path = entry.path();
                if let Some(fname) = path.file_name().and_then(|s| s.to_str()) {
                    let stem = fname
                        .strip_suffix(".yaml.bak")
                        .or_else(|| fname.strip_suffix(".yaml"));
                    if let Some(id) = stem {
                        if !keep_profiles.contains(&id.to_ascii_lowercase()) {
                            let _ = std::fs::remove_file(&path);
                        }
                    }
                }
            }
        }
        if let Ok(entries) = std::fs::read_dir(data_dir_owned.join("themes")) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) == Some("json") {
                    if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                        if !themes.contains(&stem.to_ascii_lowercase()) {
                            let _ = std::fs::remove_file(&path);
                        }
                    }
                }
            }
        }
        Ok(())
    })
    .await
    .context("Backup import task panicked")??;

    *settings = normalized.clone();
    *profiles = archive.profiles.clone();
    *active = active_id;
    archive.settings = normalized;
    Ok(archive)
}
