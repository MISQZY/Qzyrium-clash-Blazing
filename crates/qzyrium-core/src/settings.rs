use crate::atomic::{read_checked, write_atomic};
use anyhow::{bail, Context, Result};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::Mutex;

pub const DEFAULT_SUBSCRIPTION_USER_AGENT: &str = "clash.meta/qzyrium";
pub const DEFAULT_SUBSCRIPTION_TIMEOUT_SECONDS: u64 = 60;
const LEGACY_STATIC_CONTROLLER_SECRET: &str = "qzyrium_secret_token";

pub fn generate_controller_secret() -> String {
    format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}

pub fn default_app_config_json() -> Value {
    let mut cfg: Value = serde_json::from_str(r#"{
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
            "autoReleaseWindow": true,
            "autoReleaseWindowMinutes": 5,
            "trayHoverMode": "window",
            "theme": "dark",
            "customBackgroundPath": "",
            "backgroundEnabled": true,
            "backgroundBlur": 0,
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
            "serviceCheckTargets": [],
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
            "ipv6": false,
            "coreDownloadMirror": "",
            "coreCustomRepo": "",
            "coreCustomAssetPrefix": "",
            "coreCustomTag": "",
            "mirrorRuleProviders": false,
            "geoAutoUpdate": true,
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
    }"#).expect("invalid default_app_config_json");
    cfg["general"]["serviceCheckTargets"] =
        serde_json::to_value(crate::service_check::default_service_check_targets())
            .expect("valid default_service_check_targets");
    cfg["kernel"]["controllerSecret"] = Value::String(generate_controller_secret());
    cfg
}

/// Keys whose object value should be replaced wholesale when patched (e.g. null to inherit or new map).
const REPLACE_WHOLE_KEYS: &[&str] = &[
    "dns",
    "sniffer",
    "resources",
    "options",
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

fn require_u64_range(obj: &Value, key: &str, min: u64, max: u64, unit: &str) -> Result<Option<u64>> {
    let Some(val) = obj.get(key) else {
        return Ok(None);
    };
    if val.is_null() {
        return Ok(None);
    }
    let Some(n) = val.as_u64() else {
        bail!("{key} must be an integer between {min} and {max}{unit}");
    };
    if !(min..=max).contains(&n) {
        bail!("{key} must be between {min} and {max}{unit}");
    }
    Ok(Some(n))
}

fn require_enum(obj: &Value, key: &str, allowed: &[&str]) -> Result<()> {
    if let Some(val) = obj.get(key) {
        if val.is_null() {
            return Ok(());
        }
        let Some(s) = val.as_str() else {
            bail!("{key} must be a string");
        };
        if !allowed.iter().any(|a| a.eq_ignore_ascii_case(s)) {
            bail!("{key} must be one of: {}", allowed.join(", "));
        }
    }
    Ok(())
}

pub fn validate_mirror_url(raw: &str) -> Result<reqwest::Url> {
    let m = raw.trim();
    if m.chars().any(|c| c.is_control()) {
        bail!("coreDownloadMirror contains invalid control characters");
    }
    let url = reqwest::Url::parse(m).context("coreDownloadMirror must be a valid https:// URL")?;
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        bail!("coreDownloadMirror must not include credentials, query, or fragment");
    }
    crate::net::validate_external_url(&url, false)
        .context("coreDownloadMirror must be a public https:// URL")?;
    Ok(url)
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
        let mixed_port = require_u64_range(kernel, "mixedPort", 1, 65535, "")?;
        let controller_port = require_u64_range(kernel, "controllerPort", 1, 65535, "")?;
        let inherit_mixed = kernel
            .get("inheritMixedPort")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if !inherit_mixed {
            if let (Some(mp), Some(cp)) = (mixed_port, controller_port) {
                if mp == cp {
                    bail!("mixedPort and controllerPort cannot be the same ({mp})");
                }
            }
        }
        require_u64_range(kernel, "subscriptionTimeoutSeconds", 5, 300, " s")?;
        require_enum(
            kernel,
            "channel",
            &["stable", "alpha", "prizrak", "custom", "local"],
        )?;
        require_enum(kernel, "mode", &["rule", "global", "direct"])?;
        require_enum(
            kernel,
            "logLevel",
            &["silent", "error", "warning", "info", "debug"],
        )?;
        if let Some(secret_val) = kernel.get("controllerSecret") {
            let Some(secret) = secret_val.as_str() else {
                bail!("controllerSecret must be a string");
            };
            if secret.trim().is_empty() || secret.len() > 256 {
                bail!("controllerSecret must be between 1 and 256 characters");
            }
            if secret.contains('\r') || secret.contains('\n') || secret.contains('\0') {
                bail!("controllerSecret contains invalid control characters");
            }
        }
        if let Some(mirror_val) = kernel.get("coreDownloadMirror") {
            if let Some(mirror) = mirror_val.as_str() {
                let m = mirror.trim();
                if !m.is_empty() {
                    validate_mirror_url(m)?;
                }
            } else if !mirror_val.is_null() {
                bail!("coreDownloadMirror must be a string");
            }
        }
        if let Some(repo_val) = kernel.get("coreCustomRepo") {
            if let Some(repo) = repo_val.as_str() {
                let r = repo.trim();
                if !r.is_empty() && !crate::updater::is_valid_github_repo(r) {
                    bail!("coreCustomRepo must be a valid GitHub 'owner/repo'");
                }
            } else if !repo_val.is_null() {
                bail!("coreCustomRepo must be a string");
            }
        }
        if let Some(pref_val) = kernel.get("coreCustomAssetPrefix") {
            if let Some(pref) = pref_val.as_str() {
                let p = pref.trim();
                if !p.is_empty() && !crate::updater::is_valid_asset_prefix(p) {
                    bail!("coreCustomAssetPrefix contains invalid characters");
                }
            } else if !pref_val.is_null() {
                bail!("coreCustomAssetPrefix must be a string");
            }
        }
        if let Some(tag_val) = kernel.get("coreCustomTag") {
            if let Some(tag) = tag_val.as_str() {
                let t = tag.trim();
                if !t.is_empty() && !crate::updater::is_valid_release_tag(t) {
                    bail!("coreCustomTag contains invalid characters");
                }
            } else if !tag_val.is_null() {
                bail!("coreCustomTag must be a string");
            }
        }
        if let Some(tun) = kernel.get("tun") {
            if !tun.is_object() {
                bail!("kernel.tun must be an object");
            }
            require_enum(tun, "stack", &["gvisor", "system", "mixed"])?;
            require_u64_range(tun, "mtu", 576, 65535, "")?;
        }
    }
    if let Some(general) = val.get("general") {
        require_u64_range(general, "delayTestTimeout", 100, 60000, " ms")?;
        require_u64_range(general, "delayTestConcurrency", 1, 32, "")?;
        require_u64_range(general, "connectionInterval", 250, 60000, " ms")?;
        require_u64_range(general, "maxLogs", 50, 50000, "")?;
        if let Some(url_val) = general.get("delayTestUrl") {
            if let Some(u) = url_val.as_str() {
                let trimmed = u.trim();
                if !trimmed.is_empty()
                    && !trimmed.starts_with("http://")
                    && !trimmed.starts_with("https://")
                {
                    bail!("delayTestUrl must start with http:// or https://");
                }
            } else if !url_val.is_null() {
                bail!("delayTestUrl must be a string");
            }
        }
        if let Some(targets_val) = general.get("serviceCheckTargets") {
            if !targets_val.is_null() {
                let targets: Vec<crate::models::ServiceCheckTarget> =
                    serde_json::from_value(targets_val.clone())
                        .context("Invalid serviceCheckTargets format")?;
                crate::service_check::validate_service_check_targets(&targets)?;
            }
        }
    }
    if let Some(sys_proxy) = val.get("sysProxy") {
        require_enum(sys_proxy, "mode", &["manual", "pac"])?;
        if let Some(host_val) = sys_proxy.get("host") {
            let Some(host) = host_val.as_str() else {
                bail!("sysProxy.host must be a string");
            };
            let trimmed = host.trim();
            if trimmed.is_empty()
                || !trimmed
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | ':' | '-' | '_'))
            {
                bail!("sysProxy.host contains invalid characters");
            }
        }
        if let Some(bypass_val) = sys_proxy.get("bypass") {
            let Some(arr) = bypass_val.as_array() else {
                bail!("sysProxy.bypass must be an array");
            };
            if !arr.iter().all(|item| item.is_string()) {
                bail!("sysProxy.bypass entries must be strings");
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
    if matches!(
        lower.as_str(),
        "clash.meta"
            | "qzyrium"
            | "qzyriumvpn"
            | "qzyrium-clash"
            | "clash.meta/qzyrium"
            | "clash.meta/qzyriumvpn"
            | "clash.meta/qzyrium-clash"
    ) {
        return DEFAULT_SUBSCRIPTION_USER_AGENT.to_string();
    }
    trimmed.to_string()
}

fn sync_general_invariants(val: &mut Value, patch: Option<&Value>) {
    if let Some(gen) = val.get_mut("general").and_then(|v| v.as_object_mut()) {
        if let Some(ua) = gen.get("userAgent").and_then(|v| v.as_str()) {
            let normalized = subscription_user_agent(Some(ua));
            gen.insert("userAgent".to_string(), Value::String(normalized));
        }
        let patch_gen = patch
            .and_then(|p| p.get("general"))
            .and_then(|g| g.as_object());
        let patched_close = patch_gen.is_some_and(|g| g.contains_key("closeAction"));
        let patched_minimize = patch_gen.is_some_and(|g| g.contains_key("minimizeToTray"));
        if patched_minimize && !patched_close {
            let min_tray = gen
                .get("minimizeToTray")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            gen.insert(
                "closeAction".to_string(),
                Value::String(if min_tray { "tray" } else { "quit" }.to_string()),
            );
        } else if patched_close || patch.is_none() {
            let close_action = gen
                .get("closeAction")
                .and_then(|v| v.as_str())
                .unwrap_or("tray");
            gen.insert(
                "minimizeToTray".to_string(),
                Value::Bool(close_action != "quit"),
            );
        }
    }
    if let Some(kernel) = val.get_mut("kernel").and_then(|v| v.as_object_mut()) {
        if let Some(ch) = kernel.get("channel").and_then(|v| v.as_str()) {
            let normalized = ch.trim().to_ascii_lowercase();
            if !normalized.is_empty() {
                kernel.insert("channel".to_string(), Value::String(normalized));
            }
        }
    }
}

pub fn normalize_settings(val: &Value) -> Result<Value> {
    let mut base = default_app_config_json();
    deep_merge(&mut base, val);
    sync_general_invariants(&mut base, None);
    validate_settings_value(&base)?;
    Ok(base)
}

pub struct SettingService {
    config_path: PathBuf,
    pub(crate) cache: Arc<Mutex<Value>>,
}

impl SettingService {
    pub fn new(data_dir: &Path) -> Self {
        let settings_json = data_dir.join("settings.json");
        let settings_bak = data_dir.join("settings.json.bak");
        let app_config_json = data_dir.join("app-config.json");
        let config_path =
            if settings_json.exists() || settings_bak.exists() || !app_config_json.exists() {
                settings_json
            } else {
                app_config_json
            };

        let mut rotated_legacy_secret = false;
        let mut initial_value = read_checked(&config_path, |data| {
            let loaded = serde_json::from_str::<Value>(data).ok()?;
            Self::normalize(&loaded).ok()
        })
        .unwrap_or_else(default_app_config_json);

        if initial_value["kernel"]["controllerSecret"]
            .as_str()
            .is_some_and(|s| s == LEGACY_STATIC_CONTROLLER_SECRET || s.trim().is_empty())
        {
            initial_value["kernel"]["controllerSecret"] =
                Value::String(generate_controller_secret());
            rotated_legacy_secret = true;
        }
        if rotated_legacy_secret && config_path.exists() {
            if let Ok(serialized) = serde_json::to_string_pretty(&initial_value) {
                let _ = write_atomic(&config_path, serialized.as_bytes(), true);
            }
        }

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
        sync_general_invariants(&mut candidate, Some(&patch));
        validate_settings_value(&candidate)?;
        let serialized = serde_json::to_string_pretty(&candidate)?;
        let path = self.config_path.clone();
        tokio::task::spawn_blocking(move || write_atomic(&path, serialized.as_bytes(), true))
            .await
            .context("Settings save task panicked")?
            .with_context(|| format!("Failed to save config to {:?}", self.config_path))?;
        let out = candidate.clone();
        *lock = candidate;
        Ok(out)
    }

    pub(crate) fn normalize(full: &Value) -> Result<Value> {
        normalize_settings(full)
    }

    pub async fn replace_all(&self, full: Value) -> Result<Value> {
        let base = Self::normalize(&full)?;
        let mut lock = self.cache.lock().await;
        let serialized = serde_json::to_string_pretty(&base)?;
        let path = self.config_path.clone();
        tokio::task::spawn_blocking(move || write_atomic(&path, serialized.as_bytes(), true))
            .await
            .context("Settings replace task panicked")?
            .with_context(|| format!("Failed to replace config at {:?}", self.config_path))?;
        let out = base.clone();
        *lock = base;
        Ok(out)
    }
}
