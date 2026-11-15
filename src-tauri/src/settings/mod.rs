use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::Mutex;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    pub mixed_port: u16,
    pub controller_port: u16,
    pub secret: Option<String>,
    pub tun_mode: bool,
    pub system_proxy: bool,
    pub auto_start: bool,
    pub theme: String,
    pub language: String,
    pub silent_start: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            mixed_port: 7890,
            controller_port: 9090,
            secret: None,
            tun_mode: false,
            system_proxy: false,
            auto_start: false,
            theme: "dark".to_string(),
            language: "ru".to_string(),
            silent_start: false,
        }
    }
}

pub struct SettingService {
    config_path: PathBuf,
    config: Arc<Mutex<AppConfig>>,
}

impl SettingService {
    pub fn new(data_dir: &Path) -> Self {
        let config_path = data_dir.join("settings.json");
        let config = if config_path.exists() {
            fs::read_to_string(&config_path)
                .ok()
                .and_then(|d| serde_json::from_str::<AppConfig>(&d).ok())
                .unwrap_or_default()
        } else {
            AppConfig::default()
        };

        Self {
            config_path,
            config: Arc::new(Mutex::new(config)),
        }
    }

    pub async fn get(&self) -> AppConfig {
        self.config.lock().await.clone()
    }

    pub async fn update(&self, patch: serde_json::Value) -> Result<AppConfig> {
        let mut cfg = self.config.lock().await;
        let mut current_val = serde_json::to_value(&*cfg)?;
        if let serde_json::Value::Object(ref mut map) = current_val {
            if let serde_json::Value::Object(patch_map) = patch {
                for (k, v) in patch_map {
                    map.insert(k, v);
                }
            }
        }
        let updated: AppConfig = serde_json::from_value(current_val)?;
        *cfg = updated.clone();

        if let Some(parent) = self.config_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(&*cfg)?;
        fs::write(&self.config_path, json)?;

        Ok(updated)
    }
}
