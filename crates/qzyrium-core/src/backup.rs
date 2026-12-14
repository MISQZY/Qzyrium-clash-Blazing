use crate::atomic::WriteBatch;
use crate::models::{LogMessage, ProfileItem};
use crate::profile_manager::ProfileManager;
use crate::settings::SettingService;
use crate::themes::{CustomThemePack, ThemeStore};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::Write;
use std::path::Path;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupArchive {
    pub format: String, // "qzyrium-backup"
    pub version: u32,   // 1
    pub exported_at: String,
    pub app_version: String,
    pub settings: Value,
    pub profiles: Vec<ProfileItem>,
    pub profile_contents: HashMap<String, String>,
    #[serde(default)]
    pub themes: Vec<CustomThemePack>,
}

pub async fn export_backup_json(
    settings_svc: &SettingService,
    profile_mgr: &ProfileManager,
    data_dir: &Path,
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
    let mut profile_contents = HashMap::new();
    for p in &profiles {
        let content = profile_mgr.read_profile(&p.id)?;
        crate::profile_manager::validate_yaml(&content)?;
        profile_contents.insert(p.id.clone(), content);
    }
    let themes = ThemeStore::new(data_dir).load_all();

    let archive = BackupArchive {
        format: "qzyrium-backup".to_string(),
        version: 1,
        exported_at: chrono::Utc::now().to_rfc3339(),
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        settings,
        profiles,
        profile_contents,
        themes,
    };

    Ok(serde_json::to_string_pretty(&archive)?)
}

pub async fn import_backup_json(
    raw_json: &str,
    settings_svc: &SettingService,
    profile_mgr: &ProfileManager,
    data_dir: &Path,
) -> Result<BackupArchive> {
    let mut archive: BackupArchive =
        serde_json::from_str(raw_json).context("Invalid Qzyrium backup JSON")?;
    if archive.format != "qzyrium-backup" || archive.version != 1 {
        bail!("Unsupported backup format or version");
    }

    let mut normalized = SettingService::normalize(&archive.settings)?;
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
    let mut batch = WriteBatch::default();
    profile_mgr.stage_profiles(&mut batch, &archive.profiles, &archive.profile_contents)?;
    for pack in &archive.themes {
        let path = data_dir.join("themes").join(format!("{}.json", pack.id));
        batch.add(&path, &serde_json::to_vec_pretty(pack)?, false)?;
    }
    batch.add(
        settings_svc.config_path(),
        &serde_json::to_vec_pretty(&normalized)?,
        true,
    )?;
    batch.commit()?;
    *settings = normalized.clone();
    *profiles = archive.profiles.clone();
    *active = active_id;
    archive.settings = normalized;
    Ok(archive)
}

/// Redact secrets, tokens, passwords, and subscription URLs before exporting diagnostics.
pub fn redact_diagnostic_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for line in input.lines() {
        let lower = line.to_ascii_lowercase();
        if lower.contains("secret")
            || lower.contains("password")
            || lower.contains("token=")
            || lower.contains("authorization:")
            || lower.contains("x-hwid")
        {
            out.push_str("[REDACTED LINE]\n");
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

pub fn export_diagnostics_zip(
    dest_path: &Path,
    settings: &Value,
    core_version: &str,
    is_elevated: bool,
    mihomo_logs: &[LogMessage],
    app_logs: &[LogMessage],
) -> Result<()> {
    if let Some(parent) = dest_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file = File::create(dest_path)
        .with_context(|| format!("Failed to create diagnostics archive {:?}", dest_path))?;
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    // 1. system-info.json
    let sys_info = json!({
        "appVersion": env!("CARGO_PKG_VERSION"),
        "coreVersion": core_version,
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "isElevated": is_elevated,
        "exportedAt": chrono::Utc::now().to_rfc3339(),
    });
    zip.start_file("system-info.json", options)?;
    zip.write_all(serde_json::to_string_pretty(&sys_info)?.as_bytes())?;

    // 2. settings-redacted.json
    let mut redacted_settings = settings.clone();
    if let Some(k) = redacted_settings
        .get_mut("kernel")
        .and_then(|v| v.as_object_mut())
    {
        k.insert("controllerSecret".to_string(), json!("[REDACTED]"));
    }
    zip.start_file("settings-redacted.json", options)?;
    zip.write_all(serde_json::to_string_pretty(&redacted_settings)?.as_bytes())?;

    // 3. mihomo-logs.txt
    let mihomo_txt: String = mihomo_logs
        .iter()
        .map(|l| format!("[{}] [{}] {}", l.time, l.log_type.to_uppercase(), l.payload))
        .collect::<Vec<_>>()
        .join("\n");
    zip.start_file("mihomo-logs.txt", options)?;
    zip.write_all(redact_diagnostic_text(&mihomo_txt).as_bytes())?;

    // 4. app-logs.txt
    let app_txt: String = app_logs
        .iter()
        .map(|l| format!("[{}] [{}] {}", l.time, l.log_type.to_uppercase(), l.payload))
        .collect::<Vec<_>>()
        .join("\n");
    zip.start_file("app-logs.txt", options)?;
    zip.write_all(redact_diagnostic_text(&app_txt).as_bytes())?;

    zip.finish()?;
    Ok(())
}
