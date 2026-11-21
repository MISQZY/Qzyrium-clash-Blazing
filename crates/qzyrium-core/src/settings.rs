use anyhow::{Context, Result};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::Mutex;

pub fn default_app_config_json() -> Value {
    serde_json::from_str(r#"{
        "general": {
            "autoStart": false,
            "autoConnect": false,
            "minimizeToTray": true,
            "closeAction": "tray",
            "theme": "dark",
            "language": "ru",
            "silentStart": false,
            "delayTestUrl": "http://www.gstatic.com/generate_204",
            "delayTestTimeout": 5000
        },
        "kernel": {
            "channel": "stable",
            "mode": "rule",
            "mixedPort": 7895,
            "controllerPort": 9095,
            "controllerSecret": "",
            "allowLan": false,
            "tun": {
                "enable": false,
                "stack": "mixed",
                "autoRoute": true,
                "strictRoute": true
            }
        },
        "sysProxy": {
            "enable": false,
            "mode": "manual",
            "host": "127.0.0.1",
            "bypass": [
                "localhost", "127.*", "10.*", "172.16.*", "192.168.*", "<local>"
            ]
        },
        "activeProfileId": null
    }"#).expect("invalid default_app_config_json")
}

pub fn deep_merge(target: &mut Value, patch: &Value) {
    match (target, patch) {
        (Value::Object(target_map), Value::Object(patch_map)) => {
            for (key, patch_value) in patch_map {
                let target_entry = target_map.entry(key.clone()).or_insert(Value::Null);
                deep_merge(target_entry, patch_value);
            }
        }
        (target_slot, patch_value) => {
            *target_slot = patch_value.clone();
        }
    }
}

pub struct SettingService {
    config_path: PathBuf,
    cache: Arc<Mutex<Value>>,
}

impl SettingService {
    pub fn new(data_dir: &Path) -> Self {
        let config_path = if data_dir.join("settings.json").exists() {
            data_dir.join("settings.json")
        } else {
            data_dir.join("app-config.json")
        };
        let initial_value = if config_path.exists() {
            fs::read_to_string(&config_path)
                .ok()
                .and_then(|data| serde_json::from_str::<Value>(&data).ok())
                .map(|loaded| {
                    let mut base = default_app_config_json();
                    deep_merge(&mut base, &loaded);
                    base
                })
                .unwrap_or_else(default_app_config_json)
        } else {
            default_app_config_json()
        };

        Self {
            config_path,
            cache: Arc::new(Mutex::new(initial_value)),
        }
    }

    pub async fn get_value(&self) -> Value {
        self.cache.lock().await.clone()
    }

    pub async fn update_value(&self, patch: Value) -> Result<Value> {
        let mut lock = self.cache.lock().await;
        deep_merge(&mut lock, &patch);
        let updated = lock.clone();

        if let Some(parent) = self.config_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let serialized = serde_json::to_string_pretty(&updated)?;
        fs::write(&self.config_path, serialized)
            .with_context(|| format!("Failed to save config to {:?}", self.config_path))?;

        Ok(updated)
    }
}
