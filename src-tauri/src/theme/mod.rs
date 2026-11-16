use anyhow::Result;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

pub struct ThemeStore {
    themes_dir: PathBuf,
}

impl ThemeStore {
    pub fn new(data_dir: &Path) -> Self {
        let themes_dir = data_dir.join("themes");
        let _ = fs::create_dir_all(&themes_dir);
        Self { themes_dir }
    }

    pub fn list_themes(&self) -> (Vec<Value>, Vec<String>) {
        let mut themes = Vec::new();
        let mut skipped = Vec::new();

        if let Ok(entries) = fs::read_dir(&self.themes_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) == Some("json") {
                    let file_name = path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_string();
                    if let Ok(content) = fs::read_to_string(&path) {
                        if let Ok(val) = serde_json::from_str::<Value>(&content) {
                            themes.push(val);
                        } else {
                            skipped.push(file_name);
                        }
                    } else {
                        skipped.push(file_name);
                    }
                }
            }
        }

        (themes, skipped)
    }

    pub fn save_theme(&self, theme: Value) -> Result<Vec<Value>> {
        let id = theme
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("theme");
        let path = self.themes_dir.join(format!("{}.json", id));
        let content = serde_json::to_string_pretty(&theme)?;
        fs::write(path, content)?;
        let (themes, _) = self.list_themes();
        Ok(themes)
    }

    pub fn delete_theme(&self, id: &str) -> Result<Vec<Value>> {
        let path = self.themes_dir.join(format!("{}.json", id));
        if path.exists() {
            let _ = fs::remove_file(path);
        }
        let (themes, _) = self.list_themes();
        Ok(themes)
    }
}
