use crate::atomic::{read_checked, write_atomic};
use anyhow::{bail, Context, Result};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::Mutex;

pub const DEFAULT_SUBSCRIPTION_USER_AGENT: &str = "clash.meta/qzyrium";
pub const DEFAULT_SUBSCRIPTION_TIMEOUT_SECONDS: u64 = 60;

pub fn default_app_config_json() -> Value {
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
            "trayHoverMode": "window",
            "theme": "dark",
            "sidebarPosition": "left",
            "sidebarCollapsed": false,
            "profilesViewMode": "list",
            "logsSource": "mihomo",
            "logsLevel": "all",
            "logsAutoScroll": true,
            "tourCompleted": false,
            "lastWhatsNewVersion": "",
            "language": "ru",
            "customLocalization": null,
            "customLocalizations": [],
            "liteDashboard": false,
            "onlyVpnTraffic": true,
            "silentStart": false,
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
            "delayTestUrl": "https://www.gstatic.com/generate_204",
            "delayTestTimeout": 5000,
            "delayTestConcurrency": 6,
            "serviceCheckTargets": [
                { "id": "cloudflare", "name": "Cloudflare", "url": "https://cp.cloudflare.com/generate_204", "expected": "204", "kind": "http" },
                { "id": "aws", "name": "AWS", "url": "https://aws.amazon.com/", "expected": "200-399", "kind": "http" },
                { "id": "discord", "name": "Discord", "url": "https://discord.com/api/v10/gateway", "expected": "200", "kind": "http" },
                { "id": "youtube", "name": "YouTube", "url": "https://www.youtube.com/", "expected": "200-399", "kind": "http" },
                { "id": "google", "name": "Google", "url": "https://www.gstatic.com/generate_204", "expected": "204", "kind": "http" },
                { "id": "github", "name": "GitHub", "url": "https://github.com/", "expected": "200", "kind": "http" },
                { "id": "telegram", "name": "Telegram", "url": "https://web.telegram.org/", "expected": "200-399", "kind": "http" }
            ],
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
            "controllerSecret": "qzyrium_secret_token",
            "allowLan": false,
            "ipv6": false,
            "coreDownloadMirror": "",
            "mirrorRuleProviders": false,
            "subscriptionTimeoutSeconds": 60,
            "options": {},
            "dns": null,
            "sniffer": null,
            "resources": null,
            "tun": {
                "enable": false,
                "stack": "gvisor",
                "autoRoute": true,
                "strictRoute": true,
                "dnsHijack": ["any:53", "tcp://any:53"],
                "resilientDns": false,
                "fallbackDns": ["77.88.8.8"],
                "ipv6": false,
                "mtu": 9000,
                "options": {}
            }
        },
        "sysProxy": {
            "enable": false,
            "mode": "manual",
            "host": "127.0.0.1",
            "pacScript": "",
            "bypass": [
                "localhost",
                "127.*",
                "10.*",
                "172.16.*",
                "172.17.*",
                "172.18.*",
                "172.19.*",
                "172.20.*",
                "172.21.*",
                "172.22.*",
                "172.23.*",
                "172.24.*",
                "172.25.*",
                "172.26.*",
                "172.27.*",
                "172.28.*",
                "172.29.*",
                "172.30.*",
                "172.31.*",
                "192.168.*",
                "<local>"
            ]
        },
        "activeProfileId": null,
        "selectedGroupProxies": {}
    }"#).expect("invalid default_app_config_json")
}

/// Keys whose object value should be replaced wholesale when patched (e.g. null to inherit or new map).
const REPLACE_WHOLE_KEYS: &[&str] = &[
    "dns",
    "sniffer",
    "resources",
    "serviceCheckTargets",
    "shortcuts",
    "selectedGroupProxies",
    "customLocalizations",
];

pub fn deep_merge(target: &mut Value, patch: &Value) {
    match (target, patch) {
        (Value::Object(target_map), Value::Object(patch_map)) => {
            for (key, patch_value) in patch_map {
                if REPLACE_WHOLE_KEYS.contains(&key.as_str()) {
                    target_map.insert(key.clone(), patch_value.clone());
                } else {
                    let target_entry = target_map.entry(key.clone()).or_insert(Value::Null);
                    deep_merge(target_entry, patch_value);
                }
            }
        }
        (target_slot, patch_value) => {
            *target_slot = patch_value.clone();
        }
    }
}

pub fn validate_settings_value(val: &Value) -> Result<()> {
    if !val.is_object() {
        bail!("Settings must be an object");
    }
    for key in ["general", "kernel", "sysProxy"] {
        if val.get(key).is_some_and(|section| !section.is_object()) {
            bail!("Settings section {key} must be an object");
        }
    }
    if let Some(kernel) = val.get("kernel") {
        if let Some(port) = kernel.get("mixedPort").and_then(|v| v.as_u64()) {
            if !(1..=65535).contains(&port) {
                bail!("mixedPort must be between 1 and 65535");
            }
        }
        if let Some(port) = kernel.get("controllerPort").and_then(|v| v.as_u64()) {
            if !(1..=65535).contains(&port) {
                bail!("controllerPort must be between 1 and 65535");
            }
        }
        if let Some(timeout) = kernel
            .get("subscriptionTimeoutSeconds")
            .and_then(|v| v.as_u64())
        {
            if !(5..=300).contains(&timeout) {
                bail!("subscriptionTimeoutSeconds must be between 5 and 300");
            }
        }
    }
    if let Some(general) = val.get("general") {
        if let Some(timeout) = general.get("delayTestTimeout").and_then(|v| v.as_u64()) {
            if !(500..=30000).contains(&timeout) {
                bail!("delayTestTimeout must be between 500 and 30000 ms");
            }
        }
        if let Some(c) = general.get("delayTestConcurrency").and_then(|v| v.as_u64()) {
            if !(1..=32).contains(&c) {
                bail!("delayTestConcurrency must be between 1 and 32");
            }
        }
    }
    Ok(())
}

pub fn subscription_user_agent(value: Option<&str>) -> String {
    let trimmed = value.unwrap_or("").trim();
    if trimmed.is_empty() {
        return DEFAULT_SUBSCRIPTION_USER_AGENT.to_string();
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower == "clash.meta"
        || lower == "qzyrium"
        || lower == "qzyriumvpn"
        || lower == "qzyrium-clash"
        || lower == "clash.meta/qzyrium"
    {
        return DEFAULT_SUBSCRIPTION_USER_AGENT.to_string();
    }
    trimmed.to_string()
}

pub struct SettingService {
    config_path: PathBuf,
    pub(crate) cache: Arc<Mutex<Value>>,
}

impl SettingService {
    pub fn new(data_dir: &Path) -> Self {
        let settings_json = data_dir.join("settings.json");
        let app_config_json = data_dir.join("app-config.json");
        let config_path = if settings_json.exists() || !app_config_json.exists() {
            settings_json
        } else {
            app_config_json
        };

        let initial_value = read_checked(&config_path, |data| {
            let loaded = serde_json::from_str::<Value>(data).ok()?;
            Self::normalize(&loaded).ok()
        })
        .unwrap_or_else(default_app_config_json);

        Self {
            config_path,
            cache: Arc::new(Mutex::new(initial_value)),
        }
    }

    pub fn config_path(&self) -> &Path {
        &self.config_path
    }

    pub async fn get_value(&self) -> Value {
        self.cache.lock().await.clone()
    }

    pub async fn update_value(&self, patch: Value) -> Result<Value> {
        let mut lock = self.cache.lock().await;
        let mut candidate = lock.clone();
        deep_merge(&mut candidate, &patch);
        validate_settings_value(&candidate)?;
        let serialized = serde_json::to_string_pretty(&candidate)?;
        write_atomic(&self.config_path, serialized.as_bytes(), true)
            .with_context(|| format!("Failed to save config to {:?}", self.config_path))?;
        *lock = candidate.clone();
        Ok(candidate)
    }

    pub(crate) fn normalize(full: &Value) -> Result<Value> {
        let mut base = default_app_config_json();
        deep_merge(&mut base, full);
        validate_settings_value(&base)?;
        Ok(base)
    }

    pub async fn replace_all(&self, full: Value) -> Result<Value> {
        let base = Self::normalize(&full)?;
        let mut lock = self.cache.lock().await;
        let serialized = serde_json::to_string_pretty(&base)?;
        write_atomic(&self.config_path, serialized.as_bytes(), true)
            .with_context(|| format!("Failed to replace config at {:?}", self.config_path))?;
        *lock = base.clone();
        Ok(base)
    }
}
