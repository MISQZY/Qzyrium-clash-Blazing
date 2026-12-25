pub mod palette;
pub mod seasonal;

pub use seasonal::{
    active_seasonal_theme_on, active_seasonal_theme_today, is_seasonal_theme_id,
    seasonal_theme_by_id, MonthDay, SeasonalEffect, SeasonalThemeSpec, AUTUMN_THEME,
    AUTUMN_THEME_ID, HALLOWEEN_THEME, HALLOWEEN_THEME_ID, NEW_YEAR_THEME, NEW_YEAR_THEME_ID,
    SEASONAL_THEMES, SPRING_BLOSSOM_THEME, SPRING_BLOSSOM_THEME_ID, SUMMER_SOLSTICE_THEME,
    SUMMER_SOLSTICE_THEME_ID, VALENTINES_THEME, VALENTINES_THEME_ID,
};

use crate::atomic::{ensure_safe_identifier, write_atomic};
use crate::models::CustomLocalizationPack;
use anyhow::{bail, Context, Result};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::marker::PhantomData;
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

pub trait JsonPack: Serialize + DeserializeOwned {
    const SUBDIR: &'static str;
    const MAX_BYTES: usize;
    const LIMIT_LABEL: &'static str;
    const KIND_LABEL: &'static str;

    fn id(&self) -> &str;
    fn sort_name(&self) -> &str;
    fn validate(&self) -> Result<()>;
}

pub struct JsonPackStore<T: JsonPack> {
    dir: PathBuf,
    _marker: PhantomData<T>,
}

impl<T: JsonPack> JsonPackStore<T> {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            dir: data_dir.join(T::SUBDIR),
            _marker: PhantomData,
        }
    }

    pub fn load_all(&self) -> Vec<T> {
        let mut packs = Vec::new();
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return packs;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let Ok(link_meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if link_meta.file_type().is_symlink() || !link_meta.file_type().is_file() {
                continue;
            }
            let Ok(file) = fs::File::open(&path) else {
                continue;
            };
            use std::io::Read;
            let mut raw_bytes = Vec::new();
            if file
                .take(T::MAX_BYTES as u64 + 1)
                .read_to_end(&mut raw_bytes)
                .is_err()
                || raw_bytes.len() > T::MAX_BYTES
            {
                continue;
            }
            if let Ok(raw) = String::from_utf8(raw_bytes) {
                if let Ok(pack) = serde_json::from_str::<T>(&raw) {
                    if Self::validate(&pack).is_ok() {
                        packs.push(pack);
                    }
                }
            }
        }
        packs.sort_by(|a, b| a.sort_name().cmp(b.sort_name()));
        packs
    }

    pub fn validate(pack: &T) -> Result<()> {
        pack.validate()
    }

    pub fn save(&self, pack: &T) -> Result<()> {
        Self::validate(pack)?;
        let path = self.dir.join(format!("{}.json", pack.id()));
        let json = serde_json::to_string_pretty(pack)?;
        write_atomic(&path, json.as_bytes(), false)?;
        Ok(())
    }

    pub fn import_from_json(&self, raw_json: &str) -> Result<T> {
        if raw_json.len() > T::MAX_BYTES {
            bail!(
                "{} JSON exceeds {} size limit",
                T::KIND_LABEL,
                T::LIMIT_LABEL
            );
        }
        let pack: T = serde_json::from_str(raw_json)
            .with_context(|| format!("Invalid {} JSON", T::KIND_LABEL.to_ascii_lowercase()))?;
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

impl JsonPack for CustomThemePack {
    const SUBDIR: &'static str = "themes";
    const MAX_BYTES: usize = 256 * 1024;
    const LIMIT_LABEL: &'static str = "256 KiB";
    const KIND_LABEL: &'static str = "Theme";

    fn id(&self) -> &str {
        &self.id
    }

    fn sort_name(&self) -> &str {
        &self.name
    }

    fn validate(&self) -> Result<()> {
        ensure_safe_identifier(&self.id)?;
        if self.name.trim().is_empty() || self.name.chars().count() > 80 {
            bail!("Theme name must be 1-80 characters");
        }
        if matches!(
            self.id.to_ascii_lowercase().as_str(),
            "system" | "dark" | "light"
        ) || is_seasonal_theme_id(&self.id)
        {
            bail!("Theme ID conflicts with a built-in theme");
        }
        if !matches!(self.base.as_str(), "dark" | "light") {
            bail!("Theme base must be 'dark' or 'light'");
        }
        if self.tokens.is_empty() || self.tokens.len() > 200 {
            bail!("Theme pack must contain between 1 and 200 color tokens");
        }
        for (k, v) in &self.tokens {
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
}

impl JsonPack for CustomLocalizationPack {
    const SUBDIR: &'static str = "localizations";
    const MAX_BYTES: usize = 2 * 1024 * 1024;
    const LIMIT_LABEL: &'static str = "2 MiB";
    const KIND_LABEL: &'static str = "Localization";

    fn id(&self) -> &str {
        &self.id
    }

    fn sort_name(&self) -> &str {
        &self.name
    }

    fn validate(&self) -> Result<()> {
        ensure_safe_identifier(&self.id)?;
        if self.name.trim().is_empty() || self.name.chars().count() > 80 {
            bail!("Localization name must be 1-80 characters");
        }
        if !matches!(self.base_language.as_str(), "en" | "ru") {
            bail!("Base language must be 'en' or 'ru'");
        }
        if self.locale.trim().is_empty() || self.locale.len() > 32 {
            bail!("Localization locale must be 1-32 characters");
        }
        Ok(())
    }
}

pub type ThemeStore = JsonPackStore<CustomThemePack>;
pub type CustomLocalizationStore = JsonPackStore<CustomLocalizationPack>;

impl ThemeStore {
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
