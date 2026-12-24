mod crypto;
#[cfg(feature = "backup-zip")]
mod diagnostics;
mod mobile;

pub use crypto::{decrypt_backup_json, encrypt_backup_json, is_encrypted_backup_json};
#[cfg(feature = "backup-zip")]
pub use diagnostics::{export_diagnostics_zip, redact_diagnostic_text, redact_yaml_secrets};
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

pub(crate) const MAX_BACKUP_BYTES: usize = 100 * 1024 * 1024;

pub(crate) fn ensure_backup_size_within(len: usize, limit: usize) -> Result<()> {
    if len > limit {
        bail!("Backup JSON size ({len} bytes) exceeds maximum allowed limit ({limit} bytes)");
    }
    Ok(())
}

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

/// Import a plain OR password-encrypted backup JSON archive by taking ownership of `raw_json`
/// to avoid duplicating multi-megabyte payloads in memory.
pub async fn import_backup_json_with_password_owned(
    raw_json: String,
    password: Option<&str>,
    settings_svc: &SettingService,
    profile_mgr: &ProfileManager,
    data_dir: &Path,
) -> Result<BackupArchive> {
    ensure_backup_size_within(raw_json.len(), MAX_BACKUP_BYTES)?;
    let pw_owned = password.filter(|p| !p.is_empty()).map(str::to_string);
    let parsed = tokio::task::spawn_blocking(move || -> Result<ParsedBackup> {
        let plain = if is_encrypted_backup_json(&raw_json) {
            let Some(pw) = pw_owned.as_deref() else {
                bail!("Encrypted backup requires a password");
            };
            decrypt_backup_json(&raw_json, pw)?
        } else {
            raw_json
        };
        parse_backup_archive(&plain)
    })
    .await
    .context("Backup decode/parse task panicked")??;
    import_parsed_backup(parsed, settings_svc, profile_mgr, data_dir).await
}

/// Import a plain OR password-encrypted backup JSON archive.
pub async fn import_backup_json_with_password(
    raw_json: &str,
    password: Option<&str>,
    settings_svc: &SettingService,
    profile_mgr: &ProfileManager,
    data_dir: &Path,
) -> Result<BackupArchive> {
    ensure_backup_size_within(raw_json.len(), MAX_BACKUP_BYTES)?;
    import_backup_json_with_password_owned(
        raw_json.to_string(),
        password,
        settings_svc,
        profile_mgr,
        data_dir,
    )
    .await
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

struct ParsedBackup {
    archive: BackupArchive,
    /// `false` when the backup omitted `"themes"` (e.g. classic Electron backups),
    /// meaning pre-existing custom themes on disk must be preserved.
    has_themes: bool,
}

/// Strictly parses modern (`profileContents`) and classic Electron (`[{ profile, content }]`)
/// backups in a single JSON pass without silently dropping malformed or missing sections.
fn parse_backup_archive(raw_json: &str) -> Result<ParsedBackup> {
    ensure_backup_size_within(raw_json.len(), MAX_BACKUP_BYTES)?;
    let mut val: Value = serde_json::from_str(raw_json).context("Invalid Qzyrium backup JSON")?;
    let obj = val
        .as_object_mut()
        .context("Backup root must be a JSON object")?;

    let format = obj
        .get("format")
        .and_then(|v| v.as_str())
        .context("Missing or invalid backup 'format'")?
        .to_string();
    let version = obj
        .get("version")
        .and_then(|v| v.as_u64())
        .and_then(|v| u32::try_from(v).ok())
        .context("Missing or invalid backup 'version'")?;
    if format != "qzyrium-backup" || version != 1 {
        bail!("Unsupported backup format or version");
    }

    let exported_at = obj
        .get("exportedAt")
        .or_else(|| obj.get("createdAt"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let app_version = obj
        .get("appVersion")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    let settings = obj
        .remove("settings")
        .context("Missing 'settings' in backup")?;
    if !settings.is_object() {
        bail!("Backup 'settings' must be a JSON object");
    }

    let profiles_val = obj
        .remove("profiles")
        .context("Missing 'profiles' array in backup")?;
    let Value::Array(entries) = profiles_val else {
        bail!("Backup 'profiles' must be a JSON array");
    };

    let contents_val = obj.remove("profileContents");
    let has_contents_obj = contents_val.is_some();
    let is_classic = !has_contents_obj
        && entries
            .first()
            .is_some_and(|e| e.as_object().is_some_and(|m| m.contains_key("profile")));

    let mut profiles = Vec::with_capacity(entries.len());
    let mut profile_contents = HashMap::with_capacity(entries.len());

    if is_classic {
        for entry in entries {
            let Value::Object(mut entry_map) = entry else {
                bail!("Invalid profile entry in classic backup");
            };
            let p_val = entry_map
                .remove("profile")
                .context("Missing 'profile' field in classic backup entry")?;
            let item: ProfileItem =
                serde_json::from_value(p_val).context("Invalid profile entry in classic backup")?;
            let content_val = entry_map
                .remove("content")
                .context("Missing 'content' field in classic backup entry")?;
            let Value::String(content) = content_val else {
                bail!("Profile 'content' must be a string in classic backup");
            };
            profile_contents.insert(item.id.clone(), content);
            profiles.push(item);
        }
    } else {
        for entry in entries {
            let item: ProfileItem =
                serde_json::from_value(entry).context("Invalid profile entry in backup")?;
            profiles.push(item);
        }
        match contents_val {
            Some(Value::Object(map)) => {
                for (k, v) in map {
                    let Value::String(s) = v else {
                        bail!("Profile content for '{k}' must be a string");
                    };
                    profile_contents.insert(k, s);
                }
            }
            Some(_) => bail!("Backup 'profileContents' must be a JSON object"),
            None if !profiles.is_empty() => {
                bail!("Missing 'profileContents' in backup");
            }
            None => {}
        }
    }

    let (themes, has_themes) = match obj.remove("themes") {
        Some(themes_val) => {
            if !themes_val.is_array() {
                bail!("Backup 'themes' must be a JSON array");
            }
            let parsed: Vec<CustomThemePack> =
                serde_json::from_value(themes_val).context("Invalid 'themes' section in backup")?;
            (parsed, true)
        }
        None => (Vec::new(), false),
    };

    Ok(ParsedBackup {
        archive: BackupArchive {
            format,
            version,
            exported_at,
            app_version,
            settings,
            profiles,
            profile_contents,
            themes,
        },
        has_themes,
    })
}

pub async fn export_backup_json(
    settings_svc: &SettingService,
    profile_mgr: &ProfileManager,
    data_dir: &Path,
    app_version: &str,
) -> Result<String> {
    // Keep this lock order in sync with import to snapshot metadata and raw files together,
    // then release locks before YAML validation and JSON serialization.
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

    let (profiles, profile_contents, themes) =
        tokio::task::spawn_blocking(move || -> Result<_> {
            let mut profile_contents = HashMap::with_capacity(profiles.len());
            for p in &profiles {
                let content =
                    crate::profile_manager::read_profile_in(&profile_data_dir, &p.id)?;
                profile_contents.insert(p.id.clone(), content);
            }
            let themes = ThemeStore::new(&theme_data_dir).load_all();
            Ok((profiles, profile_contents, themes))
        })
        .await
        .context("Backup export snapshot task panicked")??;

    drop(active);
    drop(profiles_guard);
    drop(settings_guard);

    tokio::task::spawn_blocking(move || -> Result<String> {
        for p in &profiles {
            if let Some(yaml) = profile_contents.get(&p.id) {
                crate::profile_manager::validate_yaml(yaml)
                    .with_context(|| format!("Invalid profile YAML for '{}'", p.id))?;
            }
        }
        let archive = BackupArchive {
            format: "qzyrium-backup".to_string(),
            version: 1,
            exported_at: chrono::Utc::now().to_rfc3339(),
            app_version: app_version_owned,
            settings,
            profiles,
            profile_contents,
            themes,
        };
        let out = serde_json::to_string_pretty(&archive)?;
        ensure_backup_size_within(out.len(), MAX_BACKUP_BYTES)?;
        Ok(out)
    })
    .await
    .context("Backup serialization task panicked")?
}

pub async fn import_backup_json(
    raw_json: &str,
    settings_svc: &SettingService,
    profile_mgr: &ProfileManager,
    data_dir: &Path,
) -> Result<BackupArchive> {
    ensure_backup_size_within(raw_json.len(), MAX_BACKUP_BYTES)?;
    let raw_owned = raw_json.to_string();
    let parsed = tokio::task::spawn_blocking(move || parse_backup_archive(&raw_owned))
        .await
        .context("Backup parse task panicked")??;
    import_parsed_backup(parsed, settings_svc, profile_mgr, data_dir).await
}

async fn import_parsed_backup(
    parsed: ParsedBackup,
    settings_svc: &SettingService,
    profile_mgr: &ProfileManager,
    data_dir: &Path,
) -> Result<BackupArchive> {
    let ParsedBackup {
        mut archive,
        has_themes,
    } = parsed;

    // Validate settings, URLs, profile IDs, profile YAMLs, and themes BEFORE acquiring locks.
    let mut normalized = SettingService::normalize(&archive.settings)?;
    sanitize_imported_backup_settings(&mut normalized);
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

    let mut theme_ids = HashSet::new();
    if has_themes {
        for pack in &archive.themes {
            ThemeStore::validate(pack)?;
            if !theme_ids.insert(pack.id.to_ascii_lowercase()) {
                bail!("Duplicate theme ID");
            }
        }
    }

    let archive = tokio::task::spawn_blocking(move || -> Result<BackupArchive> {
        crate::profile_manager::validate_profile_ids(&archive.profiles)?;
        if archive.profile_contents.len() != archive.profiles.len() {
            bail!("Profile content count mismatch");
        }
        for item in &archive.profiles {
            let yaml = archive
                .profile_contents
                .get(&item.id)
                .context("Missing profile content")?;
            crate::profile_manager::validate_yaml(yaml)?;
        }
        Ok(archive)
    })
    .await
    .context("Backup validation task panicked")??;

    let mut settings = settings_svc.cache.lock().await;
    let mut profiles = profile_mgr.profiles.lock().await;
    let mut active = profile_mgr.active_id.lock().await;

    let profile_data_dir = profile_mgr.data_dir().to_path_buf();
    let profiles_file = profile_mgr.profiles_file().to_path_buf();
    let config_path = settings_svc.config_path().to_path_buf();
    let data_dir_owned = data_dir.to_path_buf();
    let normalized_bytes = serde_json::to_vec_pretty(&normalized)?;

    // Move `archive` into the blocking task and return it to avoid cloning profile_contents.
    let (mut archive, cleanup_warnings) = tokio::task::spawn_blocking(
        move || -> Result<(BackupArchive, Vec<String>)> {
            let mut batch = WriteBatch::default();
            crate::profile_manager::stage_profiles_in(
                &profile_data_dir,
                &profiles_file,
                &mut batch,
                &archive.profiles,
                &archive.profile_contents,
            )?;
            if has_themes {
                for pack in &archive.themes {
                    let path = data_dir_owned
                        .join("themes")
                        .join(format!("{}.json", pack.id));
                    batch.add(&path, &serde_json::to_vec_pretty(pack)?, false)?;
                }
            }
            batch.add_checked(
                &config_path,
                &normalized_bytes,
                true,
                crate::settings::is_valid_settings_bytes,
            )?;
            batch.commit()?;

            let mut cleanup_warnings = Vec::new();

            // Clean up orphaned profile YAML files not present in restored backup.
            // Compare ASCII-lowercased IDs so Windows case-preserving NTFS never deletes a restored profile.
            let keep_profiles: HashSet<String> = archive
                .profiles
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
                                if let Err(e) = std::fs::remove_file(&path) {
                                    cleanup_warnings.push(format!(
                                        "Failed to remove orphaned profile file {}: {e}",
                                        path.display()
                                    ));
                                }
                            }
                        }
                    }
                }
            }
            if has_themes {
                if let Ok(entries) = std::fs::read_dir(data_dir_owned.join("themes")) {
                    for entry in entries.flatten() {
                        let path = entry.path();
                        if path.extension().and_then(|e| e.to_str()) == Some("json") {
                            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                                if !theme_ids.contains(&stem.to_ascii_lowercase()) {
                                    if let Err(e) = std::fs::remove_file(&path) {
                                        cleanup_warnings.push(format!(
                                            "Failed to remove orphaned theme file {}: {e}",
                                            path.display()
                                        ));
                                    }
                                }
                            }
                        }
                    }
                }
            }
            Ok((archive, cleanup_warnings))
        },
    )
    .await
    .context("Backup import task panicked")??;

    for warning in cleanup_warnings {
        tracing::warn!(target: "qzyrium::backup", "{warning}");
    }

    *settings = normalized.clone();
    *profiles = archive.profiles.clone();
    *active = active_id;
    archive.settings = normalized;
    Ok(archive)
}

/// Strips machine-local paths and high-risk supply-chain overrides from untrusted backup JSON
/// so importing a backup cannot trigger UNC/SMB leaks, hijack future core updates, or inject
/// loopback/SSRF URLs into `geox-url`.
fn sanitize_imported_backup_settings(normalized: &mut Value) {
    if let Some(general) = normalized
        .get_mut("general")
        .and_then(|v| v.as_object_mut())
    {
        general.insert("customBackgroundPath".to_string(), Value::String(String::new()));
    }
    if let Some(kernel) = normalized
        .get_mut("kernel")
        .and_then(|v| v.as_object_mut())
    {
        if kernel
            .get("channel")
            .and_then(|v| v.as_str())
            .is_some_and(|ch| ch.eq_ignore_ascii_case("custom") || ch.eq_ignore_ascii_case("local"))
        {
            kernel.insert("channel".to_string(), Value::String("stable".to_string()));
        }
        kernel.insert("coreCustomRepo".to_string(), Value::String(String::new()));
        kernel.insert(
            "coreCustomAssetPrefix".to_string(),
            Value::String(String::new()),
        );
        kernel.insert("coreCustomTag".to_string(), Value::String(String::new()));
        if let Some(geox) = kernel
            .get_mut("resources")
            .and_then(|r| r.as_object_mut())
            .and_then(|r| r.get_mut("geox-url"))
            .and_then(|g| g.as_object_mut())
        {
            geox.retain(|_, v| {
                v.as_str()
                    .and_then(|u| reqwest::Url::parse(u.trim()).ok())
                    .is_some_and(|parsed| crate::net::validate_external_url(&parsed, false).is_ok())
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ensure_backup_size_within_checks_exact_byte_boundary() {
        assert!(ensure_backup_size_within(10, 10).is_ok());
        assert!(ensure_backup_size_within(0, 10).is_ok());
        let err = ensure_backup_size_within(11, 10).unwrap_err().to_string();
        assert!(err.contains("11") && err.contains("10"));

        let multibyte = "Привет \"мир\"\n";
        assert!(ensure_backup_size_within(multibyte.len(), multibyte.len()).is_ok());
        assert!(ensure_backup_size_within(multibyte.len(), multibyte.len() - 1).is_err());
    }

    #[test]
    fn sanitize_imported_backup_settings_strips_supply_chain_unc_and_ssrf_geox() {
        let mut settings = crate::settings::default_app_config_json();
        settings["general"]["customBackgroundPath"] = json!(r"\\attacker\share\bg.png");
        settings["kernel"]["channel"] = json!("custom");
        settings["kernel"]["coreCustomRepo"] = json!("evil/core");
        settings["kernel"]["coreCustomAssetPrefix"] = json!("evil");
        settings["kernel"]["coreCustomTag"] = json!("v1.0.0");
        settings["kernel"]["resources"] = json!({
            "geox-url": {
                "geoip": "http://127.0.0.1:8080/geoip.dat",
                "geosite": "https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest/geosite.dat"
            }
        });

        sanitize_imported_backup_settings(&mut settings);

        assert_eq!(settings["general"]["customBackgroundPath"], "");
        assert_eq!(settings["kernel"]["channel"], "stable");
        assert_eq!(settings["kernel"]["coreCustomRepo"], "");
        assert_eq!(settings["kernel"]["coreCustomAssetPrefix"], "");
        assert_eq!(settings["kernel"]["coreCustomTag"], "");
        let geox = settings["kernel"]["resources"]["geox-url"]
            .as_object()
            .unwrap();
        assert!(!geox.contains_key("geoip"));
        assert!(geox.contains_key("geosite"));
    }
}
