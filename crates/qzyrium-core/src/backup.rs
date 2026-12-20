use crate::atomic::WriteBatch;
use crate::models::{LogMessage, ProfileItem};
use crate::profile_manager::ProfileManager;
use crate::settings::SettingService;
use crate::themes::{CustomThemePack, ThemeStore};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::Path;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

const MAX_BACKUP_BYTES: usize = 100 * 1024 * 1024;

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
        app_version: app_version.to_string(),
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
    let mut archive = parse_backup_archive(raw_json)?;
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

    // Clean up orphaned profile YAML files and custom themes not present in restored backup
    // Compare ASCII-lowercased IDs so Windows case-preserving NTFS never deletes a restored profile.
    let keep_profiles: HashSet<String> = archive
        .profiles
        .iter()
        .map(|p| p.id.to_ascii_lowercase())
        .collect();
    if let Ok(entries) = std::fs::read_dir(data_dir.join("profiles")) {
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
    if let Ok(entries) = std::fs::read_dir(data_dir.join("themes")) {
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

    *settings = normalized.clone();
    *profiles = archive.profiles.clone();
    *active = active_id;
    archive.settings = normalized;
    Ok(archive)
}

/// Redact secrets, tokens, passwords, IPs, UUIDs, user home paths, and subscription URLs
/// before exporting diagnostics.
pub fn redact_diagnostic_text(input: &str) -> String {
    static RE_URL_QUERY: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static RE_URL_USERINFO: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static RE_PROXY_URI: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static RE_UUID: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static RE_WIN_USER: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static RE_UNIX_USER: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static RE_IPV4: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static RE_IPV6: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();

    let re_url_query = RE_URL_QUERY
        .get_or_init(|| regex::Regex::new(r"https?://[^\s\x22'<>]+(?:\?[^\s\x22'<>]+|/[^\s\x22'<>]{16,})").unwrap());
    let re_url_userinfo = RE_URL_USERINFO
        .get_or_init(|| regex::Regex::new(r"([a-zA-Z][a-zA-Z0-9+.-]*://)[^\s/@\x22'<>]+@").unwrap());
    let re_proxy_uri = RE_PROXY_URI.get_or_init(|| {
        regex::Regex::new(r"(?i)\b(?:vless|vmess|trojan|ss|ssr|hysteria2|hy2|tuic|wireguard|wg)://[^\s\x22'<>]+").unwrap()
    });
    let re_uuid = RE_UUID.get_or_init(|| {
        regex::Regex::new(r"(?i)\b[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\b")
            .unwrap()
    });
    let re_win_user =
        RE_WIN_USER.get_or_init(|| regex::Regex::new(r"(?i)([A-Z]:\\Users\\)[^\\/\s]+").unwrap());
    let re_unix_user =
        RE_UNIX_USER.get_or_init(|| regex::Regex::new(r"(/(?:home|Users)/)[^/\s]+").unwrap());
    let re_ipv4 =
        RE_IPV4.get_or_init(|| regex::Regex::new(r"\b(?:\d{1,3}\.){3}\d{1,3}\b").unwrap());
    let re_ipv6 = RE_IPV6.get_or_init(|| {
        regex::Regex::new(r"(?i)\b(?:[0-9a-f]{1,4}:){2,7}[0-9a-f]{1,4}\b|\b(?:[0-9a-f]{1,4}:)*::(?:[0-9a-f]{1,4}:)*[0-9a-f]{1,4}\b").unwrap()
    });

    let mut out = String::with_capacity(input.len());
    for line in input.lines() {
        let lower = line.to_ascii_lowercase();
        if lower.contains("secret")
            || lower.contains("password")
            || lower.contains("token=")
            || lower.contains("authorization:")
            || lower.contains("x-hwid")
            || lower.contains("bearer ")
            || lower.contains("cookie:")
        {
            out.push_str("[REDACTED LINE]\n");
        } else {
            let s = re_proxy_uri.replace_all(line, "[REDACTED_PROXY_URI]");
            let s = re_url_userinfo.replace_all(&s, "${1}[REDACTED]@");
            let s = re_url_query.replace_all(&s, "[REDACTED_URL]");
            let s = re_uuid.replace_all(&s, "[REDACTED_UUID]");
            let s = re_win_user.replace_all(&s, "${1}[USER]");
            let s = re_unix_user.replace_all(&s, "${1}[USER]");
            let s = re_ipv4.replace_all(&s, |caps: &regex::Captures| {
                let ip = &caps[0];
                if ip == "127.0.0.1" || ip == "0.0.0.0" || ip.starts_with("198.18.") {
                    ip.to_string()
                } else {
                    "[REDACTED_IP]".to_string()
                }
            });
            let s = re_ipv6.replace_all(&s, |caps: &regex::Captures| {
                let ip = &caps[0];
                if ip == "::1" || ip == "::" {
                    ip.to_string()
                } else {
                    "[REDACTED_IPV6]".to_string()
                }
            });
            out.push_str(&s);
            out.push('\n');
        }
    }
    out
}

fn write_redacted_log_entry<W: Write + std::io::Seek>(
    zip: &mut ZipWriter<W>,
    filename: &str,
    options: SimpleFileOptions,
    logs: &[LogMessage],
) -> Result<()> {
    let txt: String = logs
        .iter()
        .map(|l| format!("[{}] [{}] {}", l.time, l.log_type.to_uppercase(), l.payload))
        .collect::<Vec<_>>()
        .join("\n");
    zip.start_file(filename, options)?;
    zip.write_all(redact_diagnostic_text(&txt).as_bytes())?;
    Ok(())
}

fn redact_diagnostic_settings(settings: &Value) -> Value {
    let mut redacted = settings.clone();
    if let Some(root) = redacted.as_object_mut() {
        if let Some(sel) = root
            .get("selectedGroupProxies")
            .and_then(|v| v.as_object())
        {
            if !sel.is_empty() {
                root.insert(
                    "selectedGroupProxies".to_string(),
                    json!(format!("[REDACTED: {} entries]", sel.len())),
                );
            }
        }
        if let Some(targets) = root
            .get("serviceCheckTargets")
            .and_then(|v| v.as_array())
        {
            if !targets.is_empty() {
                root.insert(
                    "serviceCheckTargets".to_string(),
                    json!(format!("[REDACTED: {} entries]", targets.len())),
                );
            }
        }
    }
    if let Some(g) = redacted.get_mut("general").and_then(|v| v.as_object_mut()) {
        for key in ["customBackgroundUrl", "customBackgroundPath", "subscriptionUserAgent"] {
            if g.get(key)
                .and_then(|v| v.as_str())
                .is_some_and(|s| !s.trim().is_empty())
            {
                g.insert(key.to_string(), json!("[REDACTED]"));
            }
        }
    }
    if let Some(k) = redacted.get_mut("kernel").and_then(|v| v.as_object_mut()) {
        k.insert("controllerSecret".to_string(), json!("[REDACTED]"));
        for key in ["coreDownloadMirror", "customCoreRepo", "customCoreAssetPrefix"] {
            if k.get(key)
                .and_then(|v| v.as_str())
                .is_some_and(|s| !s.trim().is_empty())
            {
                k.insert(key.to_string(), json!("[REDACTED]"));
            }
        }
        if let Some(opts) = k.get_mut("options").and_then(|v| v.as_object_mut()) {
            if opts.contains_key("authentication") {
                opts.insert("authentication".to_string(), json!("[REDACTED]"));
            }
        }
        if let Some(res) = k.get_mut("resources").and_then(|v| v.as_object_mut()) {
            for key in ["proxy-providers", "rule-providers"] {
                if res.contains_key(key) {
                    res.insert(key.to_string(), json!("[REDACTED]"));
                }
            }
        }
    }
    if let Some(sp) = redacted.get_mut("sysProxy").and_then(|v| v.as_object_mut()) {
        if sp
            .get("pacScript")
            .and_then(|v| v.as_str())
            .is_some_and(|s| !s.trim().is_empty())
        {
            sp.insert("pacScript".to_string(), json!("[REDACTED]"));
        }
    }
    redacted
}

pub fn export_diagnostics_zip(
    dest_path: &Path,
    settings: &Value,
    app_version: &str,
    core_version: &str,
    is_elevated: bool,
    mihomo_logs: &[LogMessage],
    app_logs: &[LogMessage],
) -> Result<()> {
    let parent = dest_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;
    let mut staged = tempfile::NamedTempFile::new_in(parent)
        .with_context(|| format!("Failed to stage diagnostics archive in {:?}", parent))?;
    {
        let mut zip = ZipWriter::new(staged.as_file_mut());
        let options =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

        // 1. system-info.json
        let sys_info = json!({
            "appVersion": app_version,
            "coreVersion": core_version,
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "isElevated": is_elevated,
            "exportedAt": chrono::Utc::now().to_rfc3339(),
        });
        zip.start_file("system-info.json", options)?;
        zip.write_all(serde_json::to_string_pretty(&sys_info)?.as_bytes())?;

        // 2. settings-redacted.json
        let redacted_settings = redact_diagnostic_settings(settings);
        let settings_json = serde_json::to_string_pretty(&redacted_settings)?;
        zip.start_file("settings-redacted.json", options)?;
        zip.write_all(settings_json.as_bytes())?;

        // 3. mihomo-logs.txt & 4. app-logs.txt
        write_redacted_log_entry(&mut zip, "mihomo-logs.txt", options, mihomo_logs)?;
        write_redacted_log_entry(&mut zip, "app-logs.txt", options, app_logs)?;

        zip.finish()?;
    }
    staged.as_file().sync_all()?;
    staged
        .persist(dest_path)
        .map_err(|e| e.error)
        .with_context(|| format!("Failed to save diagnostics archive {:?}", dest_path))?;
    Ok(())
}

#[cfg(test)]
mod diagnostics_tests {
    use super::*;
    use crate::models::LogSource;
    use std::fs::File;
    use std::io::Read;

    #[test]
    fn diagnostics_zip_redacts_secrets_urls_paths_and_persists_atomically() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("diag.zip");
        let settings = json!({
            "general": {
                "language": "ru",
                "customBackgroundUrl": "https://private.example/img.png?token=abc",
                "customBackgroundPath": "C:\\Users\\Alice\\Pictures\\bg.png",
                "subscriptionUserAgent": "PrivateAgent/1.0"
            },
            "kernel": {
                "controllerSecret": "super-secret-value",
                "coreDownloadMirror": "https://mirror.private/secret",
                "customCoreRepo": "private-org/private-core",
                "options": { "authentication": ["user:pass123"] },
                "resources": { "proxy-providers": { "p1": { "url": "https://sub.example/x" } } }
            },
            "sysProxy": { "pacScript": "function FindProxyForURL() { return 'PROXY 1.2.3.4:80'; }" },
            "selectedGroupProxies": { "Proxy": "Private-Node-01" },
            "serviceCheckTargets": [{ "name": "Internal", "url": "https://corp.internal/ping" }]
        });
        let logs = vec![LogMessage {
            log_type: "info".into(),
            payload: r"Connecting vless://11111111-2222-3333-4444-555555555555@8.8.8.8:443 from C:\Users\Alice\app".into(),
            time: "12:00:00".into(),
            source: LogSource::App,
            timestamp_ms: 1,
        }];

        export_diagnostics_zip(&dest, &settings, "0.3.0", "mihomo v1", false, &[], &logs).unwrap();
        assert!(dest.is_file());

        let file = File::open(&dest).unwrap();
        let mut archive = zip::ZipArchive::new(file).unwrap();

        let mut settings_txt = String::new();
        archive
            .by_name("settings-redacted.json")
            .unwrap()
            .read_to_string(&mut settings_txt)
            .unwrap();
        for leaked in [
            "super-secret-value",
            "pass123",
            "private.example",
            "Alice",
            "PrivateAgent",
            "mirror.private",
            "private-org",
            "Private-Node-01",
            "corp.internal",
            "1.2.3.4",
        ] {
            assert!(
                !settings_txt.contains(leaked),
                "settings-redacted.json leaked {leaked}: {settings_txt}"
            );
        }

        let mut app_log_txt = String::new();
        archive
            .by_name("app-logs.txt")
            .unwrap()
            .read_to_string(&mut app_log_txt)
            .unwrap();
        assert!(!app_log_txt.contains("Alice"));
        assert!(!app_log_txt.contains("8.8.8.8"));
        assert!(!app_log_txt.contains("vless://"));
        assert!(app_log_txt.contains("[REDACTED_PROXY_URI]"));
        assert!(app_log_txt.contains("[USER]"));
    }
}
