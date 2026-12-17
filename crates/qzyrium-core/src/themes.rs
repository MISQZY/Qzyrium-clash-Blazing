use crate::atomic::{ensure_safe_identifier, write_atomic};
use crate::models::CustomLocalizationPack;
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomThemePack {
    pub id: String,
    pub name: String,
    #[serde(rename = "mode", alias = "base", default = "default_dark")]
    pub base: String, // "dark" | "light"
    #[serde(rename = "colors", alias = "tokens", default)]
    pub tokens: HashMap<String, String>,
}

fn default_dark() -> String {
    "dark".to_string()
}

pub struct ThemeStore {
    themes_dir: PathBuf,
}

const MAX_THEME_BYTES: usize = 256 * 1024;

impl ThemeStore {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            themes_dir: data_dir.join("themes"),
        }
    }

    pub fn load_all(&self) -> Vec<CustomThemePack> {
        let mut packs = Vec::new();
        let Ok(entries) = fs::read_dir(&self.themes_dir) else {
            return packs;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("json")
                && entry
                    .metadata()
                    .map(|m| m.len() as usize <= MAX_THEME_BYTES)
                    .unwrap_or(false)
            {
                if let Ok(raw) = fs::read_to_string(&path) {
                    if let Ok(pack) = serde_json::from_str::<CustomThemePack>(&raw) {
                        if Self::validate(&pack).is_ok() {
                            packs.push(pack);
                        }
                    }
                }
            }
        }
        packs.sort_by(|a, b| a.name.cmp(&b.name));
        packs
    }

    pub fn validate(pack: &CustomThemePack) -> Result<()> {
        ensure_safe_identifier(&pack.id)?;
        if pack.name.trim().is_empty() || pack.name.chars().count() > 80 {
            bail!("Theme name must be 1-80 characters");
        }
        if matches!(
            pack.id.to_ascii_lowercase().as_str(),
            "system" | "dark" | "light"
        ) {
            bail!("Theme ID conflicts with a built-in theme");
        }
        if !matches!(pack.base.as_str(), "dark" | "light") {
            bail!("Theme base must be 'dark' or 'light'");
        }
        if pack.tokens.is_empty() || pack.tokens.len() > 200 {
            bail!("Theme pack must contain between 1 and 200 color tokens");
        }
        for (k, v) in &pack.tokens {
            if !k.starts_with("--")
                || k.len() > 64
                || !k[2..]
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-')
            {
                bail!("Invalid theme token key: {}", k);
            }
            let val = v.trim();
            let val_lower = val.to_ascii_lowercase();
            if val.is_empty()
                || val.len() > 256
                || val
                    .chars()
                    .any(|c| c.is_control() || matches!(c, ';' | '{' | '}' | '\\' | '<' | '>'))
                || val_lower.contains("url(")
                || val_lower.contains("image-set")
                || val_lower.contains("/*")
                || val_lower.contains("@import")
                || val_lower.contains("!important")
                || val_lower.contains("expression(")
            {
                bail!("Unsafe or invalid CSS value for token {}", k);
            }
        }
        Ok(())
    }

    pub fn save(&self, pack: &CustomThemePack) -> Result<()> {
        Self::validate(pack)?;
        let path = self.themes_dir.join(format!("{}.json", pack.id));
        let json = serde_json::to_string_pretty(pack)?;
        write_atomic(&path, json.as_bytes(), false)?;
        Ok(())
    }

    pub fn import_from_json(&self, raw_json: &str) -> Result<CustomThemePack> {
        if raw_json.len() > MAX_THEME_BYTES {
            bail!("Theme JSON exceeds 256 KiB size limit");
        }
        let pack: CustomThemePack =
            serde_json::from_str(raw_json).context("Invalid custom theme JSON")?;
        Self::validate(&pack)?;
        self.save(&pack)?;
        Ok(pack)
    }

    pub fn delete(&self, id: &str) -> Result<()> {
        ensure_safe_identifier(id)?;
        let path = self.themes_dir.join(format!("{}.json", id));
        if path.exists() {
            fs::remove_file(path)?;
        }
        Ok(())
    }

    pub fn sample_template_json() -> String {
        let mut tokens = HashMap::new();
        tokens.insert("--background".into(), "#0c1118".into());
        tokens.insert("--foreground".into(), "#edf2f7".into());
        tokens.insert("--card".into(), "#131b26".into());
        tokens.insert("--primary".into(), "#38bdf8".into());
        tokens.insert("--primary-foreground".into(), "#08121c".into());
        tokens.insert("--secondary".into(), "#1b2636".into());
        tokens.insert("--muted".into(), "#16202e".into());
        tokens.insert("--muted-foreground".into(), "#94a3b8".into());
        tokens.insert("--border".into(), "#253447".into());
        tokens.insert("--sidebar".into(), "#0a0f16".into());
        tokens.insert("--success".into(), "#22c55e".into());
        tokens.insert("--warning".into(), "#f59e0b".into());
        tokens.insert("--destructive".into(), "#ef4444".into());

        let sample = CustomThemePack {
            id: "arctic-ocean".into(),
            name: "Arctic Ocean (Example)".into(),
            base: "dark".into(),
            tokens,
        };
        serde_json::to_string_pretty(&sample).unwrap_or_default()
    }
}

pub struct CustomLocalizationStore {
    dir: PathBuf,
}

const MAX_LOCALIZATION_BYTES: usize = 2 * 1024 * 1024;

impl CustomLocalizationStore {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            dir: data_dir.join("localizations"),
        }
    }

    pub fn load_all(&self) -> Vec<CustomLocalizationPack> {
        let mut packs = Vec::new();
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return packs;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("json")
                && entry
                    .metadata()
                    .map(|m| m.len() as usize <= MAX_LOCALIZATION_BYTES)
                    .unwrap_or(false)
            {
                if let Ok(raw) = fs::read_to_string(&path) {
                    if let Ok(pack) = serde_json::from_str::<CustomLocalizationPack>(&raw) {
                        if Self::validate(&pack).is_ok() {
                            packs.push(pack);
                        }
                    }
                }
            }
        }
        packs.sort_by(|a, b| a.name.cmp(&b.name));
        packs
    }

    pub fn validate(pack: &CustomLocalizationPack) -> Result<()> {
        ensure_safe_identifier(&pack.id)?;
        if pack.name.trim().is_empty() || pack.name.chars().count() > 80 {
            bail!("Localization name must be 1-80 characters");
        }
        if !matches!(pack.base_language.as_str(), "en" | "ru") {
            bail!("Base language must be 'en' or 'ru'");
        }
        if pack.locale.trim().is_empty() || pack.locale.len() > 32 {
            bail!("Localization locale must be 1-32 characters");
        }
        Ok(())
    }

    pub fn save(&self, pack: &CustomLocalizationPack) -> Result<()> {
        Self::validate(pack)?;
        let path = self.dir.join(format!("{}.json", pack.id));
        let json = serde_json::to_string_pretty(pack)?;
        write_atomic(&path, json.as_bytes(), false)?;
        Ok(())
    }

    pub fn import_from_json(&self, raw_json: &str) -> Result<CustomLocalizationPack> {
        if raw_json.len() > MAX_LOCALIZATION_BYTES {
            bail!("Localization JSON exceeds 2 MiB size limit");
        }
        let pack: CustomLocalizationPack =
            serde_json::from_str(raw_json).context("Invalid localization JSON")?;
        Self::validate(&pack)?;
        self.save(&pack)?;
        Ok(pack)
    }

    pub fn delete(&self, id: &str) -> Result<()> {
        ensure_safe_identifier(id)?;
        let path = self.dir.join(format!("{}.json", id));
        if path.exists() {
            fs::remove_file(path)?;
        }
        Ok(())
    }
}

#[test]
fn theme_formats_round_trip() {
    for (mode, colors) in [("mode", "colors"), ("base", "tokens")] {
        let raw = serde_json::json!({
            "id": "test", "name": "Test", (mode): "light", (colors): {"--primary":"#fc0"}
        });
        let pack: CustomThemePack = serde_json::from_value(raw).unwrap();
        ThemeStore::validate(&pack).unwrap();
        let exported = serde_json::to_value(pack).unwrap();
        assert_eq!(exported["mode"], "light");
        assert_eq!(exported["colors"]["--primary"], "#fc0");
    }
}
