use crate::maintenance::backup::BackupProfile;
use anyhow::Result;
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{Cursor, Read, Seek, SeekFrom, Write},
    path::Path,
};
use zip::{write::SimpleFileOptions, ZipWriter};

pub fn redact_diagnostic_log(message: &str, secrets: &[String]) -> String {
    let mut text = message.to_string();

    // Unique secrets, sorted by descending length
    let mut unique_secrets: Vec<&String> = secrets
        .iter()
        .filter(|s| !s.trim().is_empty())
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    unique_secrets.sort_by(|a, b| b.len().cmp(&a.len()));

    for secret in unique_secrets {
        if secret.len() >= 3 {
            text = text.replace(secret.as_str(), "[REDACTED]");
        } else {
            // Short secrets: word-boundary replace
            let pattern = format!(r"(?i)\b{}\b", regex::escape(secret));
            if let Ok(re) = regex::Regex::new(&pattern) {
                text = re.replace_all(&text, "[REDACTED]").to_string();
            }
        }
    }

    // Common sensitive patterns
    if let Ok(re) = regex::Regex::new(r#"(?i)(["']?(?:password|passwd|secret|token|uuid|client[_-]?id|api[_-]?key|private[_-]?key|authorization|username)["']?\s*[:=]\s*)(?:"[^"]*"|'[^']*'|[^\s,;]+)"#) {
        text = re.replace_all(&text, "$1[REDACTED]").to_string();
    }
    if let Ok(re) = regex::Regex::new(r"(?i)(?:[a-z]:[\\/]|\\\\|/(?:Users|home|tmp|var|opt)/)[^\r\n]*") {
        text = re.replace_all(&text, "[PATH]").to_string();
    }
    if let Ok(re) = regex::Regex::new(r"(?i)\b[\w.+-]+@[\w.-]+\.[a-z]{2,}\b") {
        text = re.replace_all(&text, "[EMAIL]").to_string();
    }
    if let Ok(re) = regex::Regex::new(r"\b\d{1,3}(?:\.\d{1,3}){3}\b") {
        text = re.replace_all(&text, "[IP]").to_string();
    }
    if let Ok(re) = regex::Regex::new(r"(?i)[0-9a-f]{0,4}(?::[0-9a-f]{0,4}){2,7}") {
        text = re.replace_all(&text, "[IP]").to_string();
    }
    if let Ok(re) = regex::Regex::new(r"(?i)(?:[\w_-]+\.)+[a-z][\w-]{1,62}\b") {
        text = re.replace_all(&text, "[HOST]").to_string();
    }
    if let Ok(re) = regex::Regex::new(r"(?i)\b[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}\b") {
        text = re.replace_all(&text, "[ID]").to_string();
    }
    if let Ok(re) = regex::Regex::new(r"[A-Za-z0-9+/_=-]{40,}") {
        text = re.replace_all(&text, "[REDACTED]").to_string();
    }

    text
}

pub fn collect_secrets(val: &Value, result: &mut Vec<String>, key: &str, depth: usize) {
    if depth > 32 {
        return;
    }
    if let Some(s) = val.as_str() {
        let lkey = key.to_ascii_lowercase();
        if [
            "name", "password", "secret", "token", "key", "uuid", "server", "host", "sni", "url",
            "path", "id", "user", "auth", "credential", "cert",
        ]
        .iter()
        .any(|k| lkey.contains(k))
        {
            result.push(s.to_string());
        }
    } else if let Some(arr) = val.as_array() {
        for item in arr {
            collect_secrets(item, result, key, depth + 1);
        }
    } else if let Some(obj) = val.as_object() {
        for (k, v) in obj {
            collect_secrets(v, result, k, depth + 1);
        }
    }
}

fn read_log_tail(path: &Path) -> Result<String> {
    let mut file = File::open(path)?;
    let metadata = file.metadata()?;
    let size = metadata.len();
    let start = size.saturating_sub(128 * 1024);
    file.seek(SeekFrom::Start(start))?;
    let mut buf = Vec::new();
    file.read_to_end(&mut buf)?;
    let text = String::from_utf8_lossy(&buf);
    if start > 0 {
        if let Some(idx) = text.find('\n') {
            return Ok(text[idx + 1..].to_string());
        }
    }
    Ok(text.to_string())
}

pub struct DiagnosticsInput {
    pub app_version: String,
    pub core_version: String,
    pub core_status: String,
    pub settings: Value,
    pub profiles: Vec<BackupProfile>,
    pub logs_dir: std::path::PathBuf,
}

pub fn create_diagnostics(input: DiagnosticsInput) -> Result<Vec<u8>> {
    let mut secrets = Vec::new();
    collect_secrets(&input.settings, &mut secrets, "", 0);

    let mut include_logs = true;
    for item in &input.profiles {
        let p_val = serde_json::to_value(&item.profile).unwrap_or(Value::Null);
        collect_secrets(&p_val, &mut secrets, "", 0);
        if !item.content.trim().is_empty() {
            match serde_yaml::from_str::<Value>(&item.content) {
                Ok(val) => collect_secrets(&val, &mut secrets, "", 0),
                Err(_) => include_logs = false,
            }
        }
    }

    let mut buffer = Cursor::new(Vec::new());
    let mut zip = ZipWriter::new(&mut buffer);
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    let mut logs_status = json!({});

    for source in ["app", "connections"] {
        if !include_logs {
            logs_status[source] = json!("omitted: profile could not be parsed for redaction");
            continue;
        }

        let dir = input.logs_dir.join(source);
        if !dir.exists() {
            logs_status[source] = json!("unavailable");
            continue;
        }

        let mut samples = Vec::new();
        let latest_log = dir.join("latest.log");
        if latest_log.exists() {
            if let Ok(content) = read_log_tail(&latest_log) {
                samples.push(content);
            }
        }

        if let Ok(entries) = fs::read_dir(&dir) {
            let mut archive_files: Vec<_> = entries
                .flatten()
                .filter(|e| {
                    let name = e.file_name().to_string_lossy().to_string();
                    name.ends_with(".log") && name != "latest.log"
                })
                .collect();
            archive_files.sort_by_key(|e| std::cmp::Reverse(e.file_name()));
            if let Some(first) = archive_files.first() {
                if let Ok(content) = read_log_tail(&first.path()) {
                    samples.push(content);
                }
            }
        }

        if samples.is_empty() {
            logs_status[source] = json!("unavailable");
        } else {
            let combined = samples.join("\n");
            let errors: Vec<&str> = combined
                .lines()
                .filter(|line| line.contains("[ERROR]") || line.contains("[WARNING]"))
                .collect();
            let slice_start = errors.len().saturating_sub(500);
            let relevant = errors[slice_start..].join("\n");
            let redacted = redact_diagnostic_log(&relevant, &secrets);

            zip.start_file(format!("logs/{}.log", source), options)?;
            zip.write_all(redacted.as_bytes())?;
            logs_status[source] = json!("included: recent warnings and errors");
        }
    }

    let report = json!({
        "format": "qzyrium-diagnostics",
        "version": 1,
        "createdAt": chrono::Utc::now().to_rfc3339(),
        "appVersion": input.app_version,
        "system": {
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
        },
        "core": {
            "version": input.core_version,
            "status": input.core_status,
        },
        "settings": {
            "general": input.settings.get("general"),
            "kernel": {
                "mode": input.settings["kernel"]["mode"],
                "logLevel": input.settings["kernel"]["logLevel"],
                "mixedPort": input.settings["kernel"]["mixedPort"],
                "controllerPort": input.settings["kernel"]["controllerPort"],
                "allowLan": input.settings["kernel"]["allowLan"],
            },
            "sysProxy": {
                "enable": input.settings["sysProxy"]["enable"],
                "mode": input.settings["sysProxy"]["mode"],
            }
        },
        "profiles": {
            "total": input.profiles.len(),
            "remote": input.profiles.iter().filter(|p| p.profile.profile_type == "remote").count(),
        },
        "logs": logs_status,
    });

    zip.start_file("report.json", options)?;
    zip.write_all(serde_json::to_string_pretty(&report)?.as_bytes())?;
    zip.finish()?;

    Ok(buffer.into_inner())
}
