use anyhow::Result;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::Mutex;

fn default_app_config_json() -> Value {
    serde_json::from_str(r#"{
        "general": {
            "autoStart": false,
            "autoStartAsAdmin": false,
            "autoCheckUpdates": true,
            "autoConnect": false,
            "reconnectAfterSleep": false,
            "resumeDelaySeconds": 5,
            "autoRestartCore": false,
            "coreRestartDelaySeconds": 5,
            "coreRestartMaxAttempts": 3,
            "minimizeToTray": true,
            "closeAction": "tray",
            "theme": "dark",
            "language": "ru",
            "liteDashboard": false,
            "onlyVpnTraffic": true,
            "silentStart": false,
            "disableGpu": false,
            "lowMemoryMode": false,
            "autoReleaseWindow": false,
            "autoReleaseWindowMinutes": 5,
            "autoCloseConnection": false,
            "connectionInterval": 2000,
            "maxLogs": 300,
            "appLogEnabled": true,
            "appLogMaxSizeMb": 10,
            "appLogArchives": 20,
            "appLogRetentionDays": 30,
            "connectionLogEnabled": true,
            "connectionLogMaxSizeMb": 10,
            "connectionLogArchives": 20,
            "connectionLogRetentionDays": 30,
            "delayTestUrl": "http://www.gstatic.com/generate_204",
            "delayTestTimeout": 5000,
            "delayTestConcurrency": 6,
            "userAgent": "clash.meta/qzyrium",
            "autoUpdateProfiles": false,
            "subscriptionNotifications": true,
            "updateProfilesOnStart": false,
            "profileStartupMaxAgeHours": 24,
            "profileUpdateInterval": 60,
            "shortcuts": {}
        },
        "kernel": {
            "channel": "stable",
            "mode": "rule",
            "logLevel": "info",
            "inheritLogLevel": false,
            "inheritMixedPort": false,
            "mixedPort": 7895,
            "controllerPort": 9095,
            "controllerSecret": "",
            "allowLan": false,
            "tun": {
                "enable": false,
                "stack": "mixed",
                "autoRoute": true,
                "strictRoute": true,
                "dnsHijack": ["any:53"]
            }
        },
        "sysProxy": {
            "enable": false,
            "mode": "manual",
            "host": "127.0.0.1",
            "pacScript": "",
            "bypass": [
                "localhost", "127.*", "10.*", "172.16.*", "172.17.*",
                "172.18.*", "172.19.*", "172.20.*", "172.21.*", "172.22.*",
                "172.23.*", "172.24.*", "172.25.*", "172.26.*", "172.27.*",
                "172.28.*", "172.29.*", "172.30.*", "172.31.*", "192.168.*", "<local>"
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
    config: Arc<Mutex<Value>>,
}

impl SettingService {
    pub fn new(data_dir: &Path) -> Self {
        let config_path = data_dir.join("settings.json");
        let mut config = default_app_config_json();

        if config_path.exists() {
            if let Ok(file_content) = fs::read_to_string(&config_path) {
                if let Ok(user_json) = serde_json::from_str::<Value>(&file_content) {
                    deep_merge(&mut config, &user_json);
                }
            }
        }

        Self {
            config_path,
            config: Arc::new(Mutex::new(config)),
        }
    }

    pub async fn get_value(&self) -> Value {
        self.config.lock().await.clone()
    }

    pub fn get_value_sync(&self) -> Value {
        if let Ok(cfg) = self.config.try_lock() {
            cfg.clone()
        } else {
            default_app_config_json()
        }
    }

    pub async fn update_value(&self, patch: Value) -> Result<Value> {
        let mut cfg = self.config.lock().await;
        deep_merge(&mut cfg, &patch);

        if let Some(parent) = self.config_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let json = serde_json::to_string_pretty(&*cfg)?;
        fs::write(&self.config_path, json)?;

        Ok(cfg.clone())
    }

    pub fn extract_ports(cfg: &Value) -> (u16, u16, Option<String>, bool) {
        let mixed = cfg.get("kernel")
            .and_then(|k| k.get("mixedPort"))
            .and_then(|p| p.as_u64())
            .unwrap_or(7895) as u16;

        let controller = cfg.get("kernel")
            .and_then(|k| k.get("controllerPort"))
            .and_then(|p| p.as_u64())
            .unwrap_or(9095) as u16;

        let secret = cfg.get("kernel")
            .and_then(|k| k.get("controllerSecret"))
            .and_then(|s| s.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());

        let tun = cfg.get("kernel")
            .and_then(|k| k.get("tun"))
            .and_then(|t| t.get("enable"))
            .and_then(|e| e.as_bool())
            .unwrap_or(false);

        (mixed, controller, secret, tun)
    }

    pub fn get_core_ports_sync(&self) -> (u16, u16, Option<String>, bool) {
        if let Ok(cfg) = self.config.try_lock() {
            Self::extract_ports(&cfg)
        } else {
            (7895, 9095, None, false)
        }
    }

    pub async fn get_core_ports(&self) -> (u16, u16, Option<String>, bool) {
        let cfg = self.config.lock().await;
        Self::extract_ports(&cfg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[tokio::test]
    async fn test_setting_service_defaults_and_updates() {
        let dir = tempdir().unwrap();
        let service = SettingService::new(dir.path());

        let initial = service.get_value().await;
        assert_eq!(initial["general"]["language"], "ru");
        assert_eq!(initial["kernel"]["mixedPort"], 7895);

        let patch = serde_json::json!({
            "general": {
                "language": "en"
            },
            "kernel": {
                "mixedPort": 10808
            }
        });

        let updated = service.update_value(patch).await.expect("update settings");
        assert_eq!(updated["general"]["language"], "en");
        assert_eq!(updated["kernel"]["mixedPort"], 10808);

        // Verify persistence by loading new service instance from same directory
        let reloaded = SettingService::new(dir.path());
        let reloaded_val = reloaded.get_value().await;
        assert_eq!(reloaded_val["general"]["language"], "en");
        assert_eq!(reloaded_val["kernel"]["mixedPort"], 10808);

        let (mixed, controller, _, _) = reloaded.get_core_ports().await;
        assert_eq!(mixed, 10808);
        assert_eq!(controller, 9095);
    }
}

