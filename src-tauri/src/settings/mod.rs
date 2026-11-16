use anyhow::{bail, Context, Result};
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
    load_error: Option<String>,
    config: Arc<std::sync::RwLock<Value>>,
    operation: Mutex<()>,
}

impl SettingService {
    pub fn new(data_dir: &Path) -> Self {
        let config_path = data_dir.join("settings.json");
        let loaded = (|| -> Result<Value> {
            let bytes = match fs::read(&config_path) {
                Ok(bytes) => bytes,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(default_app_config_json()),
                Err(error) => return Err(error.into()),
            };
            let result = (|| -> Result<Value> {
                let stored: Value = serde_json::from_slice(&bytes)?;
                let mut config = default_app_config_json();
                deep_merge(&mut config, &stored);
                validate_config(&config)?;
                Ok(config)
            })();
            match result {
                Ok(config) => Ok(config),
                Err(error) => {
                    use std::io::Write;
                    let backup = data_dir.join(format!("settings.corrupt-{}.json", uuid::Uuid::new_v4()));
                    let preserved = (|| -> Result<()> {
                        let mut options = fs::OpenOptions::new();
                        options.write(true).create_new(true);
                        #[cfg(unix)] { use std::os::unix::fs::OpenOptionsExt; options.mode(0o600); }
                        let mut file = options.open(&backup)?;
                        file.write_all(&bytes)?;
                        file.sync_all()?;
                        Ok(())
                    })();
                    match preserved {
                        Ok(()) => bail!("Invalid settings.json: {error:#}. Original preserved at {}. Restore valid settings before starting the application", backup.display()),
                        Err(backup_error) => bail!("Invalid settings.json: {error:#}. Backup failed: {backup_error:#}. Original file was not modified"),
                    }
                }
            }
        })();
        let (config, load_error) = match loaded {
            Ok(config) => (config, None),
            Err(error) => (default_app_config_json(), Some(format!("Cannot load settings: {error:#}"))),
        };

        Self {
            config_path,
            load_error,
            config: Arc::new(std::sync::RwLock::new(config)),
            operation: Mutex::new(()),
        }
    }

    pub fn check_storage(&self) -> Result<()> {
        if let Some(error) = &self.load_error { bail!("{error}"); }
        Ok(())
    }

    pub async fn get_value(&self) -> Value { self.get_value_sync() }

    pub fn get_value_sync(&self) -> Value { self.config.read().unwrap().clone() }

    pub async fn update_value(&self, patch: Value) -> Result<Value> {
        if !patch.is_object() { bail!("Settings patch must be an object"); }
        let _operation = self.operation.lock().await;
        let mut candidate = self.get_value_sync();
        deep_merge(&mut candidate, &patch);
        self.commit(candidate).await
    }

    pub async fn replace_value(&self, candidate: Value) -> Result<Value> {
        let _operation = self.operation.lock().await;
        self.commit(candidate).await
    }

    async fn commit(&self, candidate: Value) -> Result<Value> {
        self.check_storage()?;
        validate_config(&candidate)?;
        if let Some(parent) = self.config_path.parent() { tokio::fs::create_dir_all(parent).await?; }
        let json = serde_json::to_vec_pretty(&candidate)?;
        let temp = self.config_path.with_extension(format!("tmp.{}", uuid::Uuid::new_v4()));
        let result = async {
            tokio::fs::write(&temp, json).await?;
            tokio::fs::rename(&temp, &self.config_path).await
        }.await;
        if result.is_err() { let _ = tokio::fs::remove_file(&temp).await; }
        result.context("Failed to save settings")?;
        *self.config.write().unwrap() = candidate.clone();
        Ok(candidate)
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
        Self::extract_ports(&self.config.read().unwrap())
    }
    pub async fn get_core_ports(&self) -> (u16, u16, Option<String>, bool) { self.get_core_ports_sync() }

}

fn validate_config(config: &Value) -> Result<()> {
    for section in ["general", "kernel", "sysProxy"] {
        if !config[section].is_object() { bail!("Settings section {} must be an object", section); }
    }
    crate::sys::shortcuts::parse_shortcuts(&config["general"]["shortcuts"]).map_err(anyhow::Error::msg)?;
    let kernel = &config["kernel"];
    crate::core::updater::CoreChannel::parse(kernel["channel"].as_str().unwrap_or_default())?;
    let mut ports = std::collections::HashSet::new();
    for key in ["mixedPort", "controllerPort"] {
        let port = kernel[key].as_u64().filter(|p| (1..=65535).contains(p))
            .with_context(|| format!("Invalid {}: expected a port between 1 and 65535", key))?;
        if !ports.insert(port) { bail!("Listening ports must be unique"); }
    }
    if !kernel["tun"].is_object() { bail!("TUN settings must be an object"); }
    if !["rule", "global", "direct"].contains(&kernel["mode"].as_str().unwrap_or_default()) { bail!("Invalid routing mode"); }
    if !["debug", "info", "warning", "error", "silent"].contains(&kernel["logLevel"].as_str().unwrap_or_default()) { bail!("Invalid log level"); }
    if !kernel["controllerSecret"].is_string() { bail!("Controller secret must be a string"); }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[tokio::test]
    async fn invalid_updates_preserve_memory_and_disk() {
        let dir = tempdir().unwrap();
        let service = SettingService::new(dir.path());
        let saved = service.update_value(serde_json::json!({})).await.unwrap();
        let disk = fs::read(dir.path().join("settings.json")).unwrap();
        for patch in [Value::Null, serde_json::json!({"kernel": null}),
            serde_json::json!({"kernel": {"mixedPort": 65536}}),
            serde_json::json!({"kernel": {"channel": "../outside"}}),
            serde_json::json!({"kernel": {"controllerPort": 7895}})] {
            assert!(service.update_value(patch).await.is_err());
            assert_eq!(service.get_value().await, saved);
            assert_eq!(fs::read(dir.path().join("settings.json")).unwrap(), disk);
        }
        // A failed disk write must not commit the candidate in memory.
        fs::remove_file(dir.path().join("settings.json")).unwrap();
        fs::create_dir(dir.path().join("settings.json")).unwrap();
        assert!(service.update_value(serde_json::json!({"kernel": {"mixedPort": 8123}})).await.is_err());
        assert_eq!(service.get_value().await, saved);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1, "temporary file cleaned up");
    }

    #[tokio::test]
    async fn invalid_stored_settings_are_preserved_and_cannot_be_overwritten() {
        for bytes in [b"null".as_slice(), b"{broken", b"{\"kernel\":{\"mixedPort\":-1}}", &[0xff, 0xfe]] {
            let dir = tempdir().unwrap();
            fs::write(dir.path().join("settings.json"), bytes).unwrap();
            let service = SettingService::new(dir.path());
            let error = service.check_storage().unwrap_err().to_string();
            assert!(error.contains("Original preserved"));
            assert!(service.update_value(serde_json::json!({})).await.is_err());
            assert!(service.replace_value(default_app_config_json()).await.is_err());
            assert_eq!(fs::read(dir.path().join("settings.json")).unwrap(), bytes);
            let backup = fs::read_dir(dir.path()).unwrap().map(|entry| entry.unwrap().path())
                .find(|path| path.file_name().unwrap().to_string_lossy().starts_with("settings.corrupt-")).unwrap();
            assert_eq!(fs::read(backup).unwrap(), bytes);
        }
    }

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

