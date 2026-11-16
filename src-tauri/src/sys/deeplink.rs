use anyhow::Result;
use regex::Regex;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PendingProfileImport {
    pub id: String,
    pub url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

pub fn extract_protocol_url(arg: &str) -> Option<String> {
    let trimmed = arg.trim();
    let re = Regex::new(r"(?i)^(clash|qzyrium|mihomo)://").unwrap();
    if re.is_match(trimmed) {
        Some(trimmed.to_string())
    } else {
        None
    }
}

pub fn parse_subscription_import_url(input: &str) -> Option<PendingProfileImport> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }

    let re = Regex::new(r"(?i)^(clash|qzyrium|mihomo)://").unwrap();
    if re.is_match(trimmed) {
        if let Some(q_idx) = trimmed.find('?') {
            let query = &trimmed[q_idx + 1..];
            let mut target_url = None;
            let mut target_name = None;
            for part in query.split('&') {
                if let Some((k, v)) = part.split_once('=') {
                    let decoded = urlencoding::decode(v)
                        .map(|c| c.to_string())
                        .unwrap_or_else(|_| v.to_string());
                    if k == "url" {
                        target_url = Some(decoded);
                    } else if k == "name" {
                        target_name = Some(decoded);
                    }
                }
            }
            if let Some(u) = target_url {
                return Some(PendingProfileImport {
                    id: uuid::Uuid::new_v4().to_string(),
                    url: u.trim().to_string(),
                    name: target_name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty()),
                });
            }
        }
    }

    None
}

#[cfg(windows)]
pub fn register_protocol_handlers() -> Result<()> {
    use winreg::enums::*;
    use winreg::RegKey;

    let exe_path = std::env::current_exe()?;
    let exe_str = exe_path.to_str().unwrap_or("");
    if exe_str.is_empty() {
        return Ok(());
    }

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let classes = hkcu.open_subkey_with_flags("Software\\Classes", KEY_ALL_ACCESS)?;

    for scheme in ["clash", "qzyrium", "mihomo"] {
        let (key, _) = classes.create_subkey(scheme)?;
        let _ = key.set_value("", &format!("URL:{scheme} Protocol"));
        let _ = key.set_value("URL Protocol", &"");

        let (icon_key, _) = key.create_subkey("DefaultIcon")?;
        let _ = icon_key.set_value("", &format!("\"{exe_str}\",0"));

        let (cmd_key, _) = key.create_subkey("shell\\open\\command")?;
        let _ = cmd_key.set_value("", &format!("\"{exe_str}\" \"%1\""));
    }

    Ok(())
}

#[cfg(not(windows))]
pub fn register_protocol_handlers() -> Result<()> {
    Ok(())
}
