use crate::atomic::{read_checked, write_atomic_checked};
use anyhow::{bail, Context, Result};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::Mutex;

pub use crate::constants::{DEFAULT_CONTROLLER_PORT, DEFAULT_MIXED_PORT};
pub const DEFAULT_DELAY_TEST_URL: &str = "https://www.gstatic.com/generate_204";
pub const DEFAULT_SUBSCRIPTION_USER_AGENT: &str = "clash.meta/qzyrium";
pub const DEFAULT_SUBSCRIPTION_TIMEOUT_SECONDS: u64 = 60;
pub const DEFAULT_SYSPROXY_BYPASS: &[&str] = &[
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
    "<local>",
];
const LEGACY_STATIC_CONTROLLER_SECRET: &str = "qzyrium_secret_token";

pub fn generate_controller_secret() -> String {
    format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}

pub fn default_app_config_json() -> Value {
    static TEMPLATE: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    let mut cfg = TEMPLATE
        .get_or_init(|| {
            let mut base: Value = serde_json::from_str(
                r#"{
        "general": {
            "autoStart": false,
            "autoStartAsAdmin": false,
            "autoCheckUpdates": true,
            "autoDownloadUpdates": true,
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
            "seasonalThemes": true,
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
            "globeTwinkle": true,
            "onlyVpnTraffic": true,
            "hideSysProxyTunWarning": false,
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
            "delayTestUrl": "",
            "delayTestTimeout": 5000,
            "delayTestConcurrency": 6,
            "serviceCheckTargets": [],
            "pinnedProxies": [],
            "userAgent": "",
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
            "mixedPort": 0,
            "controllerPort": 0,
            "controllerSecret": "",
            "allowLan": false,
            "ipv6": false,
            "coreDownloadMirror": "",
            "coreCustomRepo": "",
            "coreCustomAssetPrefix": "",
            "coreCustomTag": "",
            "mirrorRuleProviders": false,
            "geoAutoUpdate": true,
            "subscriptionTimeoutSeconds": 0,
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
            "bypass": []
        },
        "activeProfileId": null,
        "selectedGroupProxies": {}
    }"#,
            )
            .expect("invalid default_app_config_json");
            base["general"]["delayTestUrl"] = Value::String(DEFAULT_DELAY_TEST_URL.to_string());
            base["general"]["userAgent"] =
                Value::String(DEFAULT_SUBSCRIPTION_USER_AGENT.to_string());
            base["general"]["serviceCheckTargets"] =
                serde_json::to_value(crate::service_check::default_service_check_targets())
                    .expect("valid default_service_check_targets");
            base["kernel"]["mixedPort"] = serde_json::json!(DEFAULT_MIXED_PORT);
            base["kernel"]["controllerPort"] = serde_json::json!(DEFAULT_CONTROLLER_PORT);
            base["kernel"]["subscriptionTimeoutSeconds"] =
                serde_json::json!(DEFAULT_SUBSCRIPTION_TIMEOUT_SECONDS);
            base["sysProxy"]["bypass"] = serde_json::json!(DEFAULT_SYSPROXY_BYPASS);
            base
        })
        .clone();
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

fn require_u64_range(
    obj: &Value,
    key: &str,
    min: u64,
    max: u64,
    unit: &str,
) -> Result<Option<u64>> {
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

fn validate_optional_str(
    obj: &Value,
    key: &str,
    check: impl FnOnce(&str) -> Result<()>,
) -> Result<()> {
    let Some(val) = obj.get(key) else {
        return Ok(());
    };
    if val.is_null() {
        return Ok(());
    }
    let Some(s) = val.as_str() else {
        bail!("{key} must be a string");
    };
    let trimmed = s.trim();
    if !trimmed.is_empty() {
        check(trimmed)?;
    }
    Ok(())
}

pub fn validate_mirror_url(raw: &str) -> Result<reqwest::Url> {
    let m = raw.trim();
    if m.chars().any(|c| c.is_control()) {
        bail!("coreDownloadMirror contains invalid control characters");
    }
    let check_target = if m.contains("{url}") {
        m.replace("{url}", "https%3A%2F%2Fgithub.com%2Fowner%2Frepo")
    } else {
        m.to_string()
    };
    let url = reqwest::Url::parse(&check_target)
        .context("coreDownloadMirror must be a valid https:// URL")?;
    if !url.username().is_empty() || url.password().is_some() || url.fragment().is_some() {
        bail!("coreDownloadMirror must not include credentials or fragment");
    }
    if !m.contains("{url}") && url.query().is_some() {
        bail!("coreDownloadMirror must not include query parameters unless using {{url}} template");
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
        if let (Some(mp), Some(cp)) = (mixed_port, controller_port) {
            if mp == cp {
                bail!("mixedPort and controllerPort cannot be the same ({mp})");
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
            if secret.chars().any(char::is_control) {
                bail!("controllerSecret contains invalid control characters");
            }
        }
        validate_optional_str(kernel, "coreDownloadMirror", |m| {
            validate_mirror_url(m).map(|_| ())
        })?;
        validate_optional_str(kernel, "coreCustomRepo", |r| {
            if !crate::updater::is_valid_github_repo(r) {
                bail!("coreCustomRepo must be a valid GitHub 'owner/repo'");
            }
            Ok(())
        })?;
        validate_optional_str(kernel, "coreCustomAssetPrefix", |p| {
            if !crate::updater::is_valid_asset_prefix(p) {
                bail!("coreCustomAssetPrefix contains invalid characters");
            }
            Ok(())
        })?;
        validate_optional_str(kernel, "coreCustomTag", |t| {
            if !crate::updater::is_valid_release_tag(t) {
                bail!("coreCustomTag contains invalid characters");
            }
            Ok(())
        })?;
        if let Some(tun) = kernel.get("tun") {
            if !tun.is_object() {
                bail!("kernel.tun must be an object");
            }
            require_enum(tun, "stack", &["gvisor", "system", "mixed"])?;
            require_u64_range(tun, "mtu", 1280, 65535, "")?;
        }
    }
    if let Some(general) = val.get("general") {
        require_u64_range(general, "delayTestTimeout", 100, 60000, " ms")?;
        require_u64_range(general, "delayTestConcurrency", 1, 32, "")?;
        require_u64_range(general, "connectionInterval", 250, 60000, " ms")?;
        require_u64_range(general, "maxLogs", 50, 50000, "")?;
        validate_optional_str(general, "delayTestUrl", |trimmed| {
            let parsed = reqwest::Url::parse(trimmed)
                .map_err(|_| anyhow::anyhow!("delayTestUrl must be a valid URL"))?;
            if !matches!(parsed.scheme(), "http" | "https")
                || !parsed.username().is_empty()
                || parsed.password().is_some()
                || parsed.host_str().is_none()
                || trimmed.chars().any(char::is_control)
            {
                bail!("delayTestUrl must be a valid http:// or https:// URL without credentials");
            }
            crate::net::validate_external_url(&parsed, true)
                .map_err(|e| anyhow::anyhow!("delayTestUrl rejected by security policy: {e}"))?;
            Ok(())
        })?;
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
        if let Some(pac_val) = sys_proxy.get("pacScript") {
            let Some(pac) = pac_val.as_str() else {
                bail!("sysProxy.pacScript must be a string");
            };
            if pac.len() > 512 * 1024 {
                bail!("sysProxy.pacScript exceeds 512 KiB limit");
            }
        }
        if let Some(bypass_val) = sys_proxy.get("bypass") {
            let Some(arr) = bypass_val.as_array() else {
                bail!("sysProxy.bypass must be an array");
            };
            if arr.len() > 256 {
                bail!("sysProxy.bypass exceeds 256 entries");
            }
            if !arr.iter().all(|item| {
                item.as_str().is_some_and(|s| {
                    s.len() <= 256
                        && !s
                            .chars()
                            .any(|c| c.is_control() || c == '\u{2028}' || c == '\u{2029}')
                })
            }) {
                bail!("sysProxy.bypass entries must be valid strings");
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
            | DEFAULT_SUBSCRIPTION_USER_AGENT
            | "clash.meta/qzyriumvpn"
            | "clash.meta/qzyrium-clash"
    ) {
        return DEFAULT_SUBSCRIPTION_USER_AGENT.to_string();
    }
    trimmed.to_string()
}

fn normalize_pinned_proxies(val: &Value) -> Value {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    if let Some(arr) = val.as_array() {
        for item in arr {
            let Some(s) = item.as_str() else {
                continue;
            };
            let trimmed = s.trim();
            if trimmed.is_empty() || trimmed.chars().count() > 256 {
                continue;
            }
            if seen.insert(trimmed.to_string()) {
                out.push(Value::String(trimmed.to_string()));
                if out.len() >= 256 {
                    break;
                }
            }
        }
    }
    Value::Array(out)
}

fn sync_general_invariants(val: &mut Value, patch: Option<&Value>) {
    if let Some(gen) = val.get_mut("general").and_then(|v| v.as_object_mut()) {
        if let Some(pinned) = gen.get("pinnedProxies") {
            let normalized = normalize_pinned_proxies(pinned);
            gen.insert("pinnedProxies".to_string(), normalized);
        }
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
            let normalized = match ch.trim().to_ascii_lowercase().as_str() {
                "release" => "stable".to_string(),
                other => other.to_string(),
            };
            if !normalized.is_empty() {
                kernel.insert("channel".to_string(), Value::String(normalized));
            }
        }
    }
    if let Some(sel) = val
        .get_mut("selectedGroupProxies")
        .and_then(|v| v.as_object_mut())
    {
        sel.retain(|_, v| v.as_str().is_some_and(|s| !s.is_empty()));
    }
}

pub(crate) fn is_valid_settings_bytes(bytes: &[u8]) -> bool {
    std::str::from_utf8(bytes)
        .ok()
        .map(|s| s.strip_prefix('\u{feff}').unwrap_or(s))
        .and_then(|s| serde_json::from_str::<Value>(s).ok())
        .is_some_and(|v| normalize_settings(&v).is_ok())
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

        let (initial_value, rotated_legacy_secret) = read_checked(&config_path, |data| {
            let mut loaded = serde_json::from_str::<Value>(data).ok()?;
            let mut rotated = false;
            if let Some(kernel) = loaded.get_mut("kernel").and_then(|v| v.as_object_mut()) {
                if kernel
                    .get("controllerSecret")
                    .and_then(|v| v.as_str())
                    .is_some_and(|s| s == LEGACY_STATIC_CONTROLLER_SECRET || s.trim().is_empty())
                {
                    kernel.insert(
                        "controllerSecret".to_string(),
                        Value::String(generate_controller_secret()),
                    );
                    rotated = true;
                }
            }
            let normalized = Self::normalize(&loaded).ok()?;
            Some((normalized, rotated))
        })
        .unwrap_or_else(|| (default_app_config_json(), false));

        if rotated_legacy_secret && config_path.exists() {
            if let Ok(serialized) = serde_json::to_string_pretty(&initial_value) {
                let _ = write_atomic_checked(
                    &config_path,
                    serialized.as_bytes(),
                    true,
                    is_valid_settings_bytes,
                );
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

    async fn persist_value(&self, value: &Value) -> Result<()> {
        let serialized = serde_json::to_string_pretty(value)?;
        let path = self.config_path.clone();
        tokio::task::spawn_blocking(move || {
            write_atomic_checked(&path, serialized.as_bytes(), true, is_valid_settings_bytes)
        })
        .await
        .context("Settings save task panicked")?
        .with_context(|| format!("Failed to save config to {:?}", self.config_path))
    }

    pub async fn update_value(&self, patch: Value) -> Result<Value> {
        let mut lock = self.cache.lock().await;
        let mut candidate = lock.clone();
        deep_merge(&mut candidate, &patch);
        sync_general_invariants(&mut candidate, Some(&patch));
        validate_settings_value(&candidate)?;
        self.persist_value(&candidate).await?;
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
        self.persist_value(&base).await?;
        let out = base.clone();
        *lock = base;
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn normalize_settings_dedups_trims_filters_and_caps_pinned_proxies() {
        let too_long = "x".repeat(257);
        let max_ok = "y".repeat(256);
        let mut raw = json!({
            "general": {
                "pinnedProxies": [
                    "  Node A  ",
                    "",
                    "   ",
                    123,
                    null,
                    "Node B",
                    "Node A",
                    "  Node B",
                    too_long,
                    max_ok,
                    "Node C"
                ]
            }
        });

        let normalized = normalize_settings(&raw).expect("valid settings");
        assert_eq!(
            normalized["general"]["pinnedProxies"],
            json!(["Node A", "Node B", max_ok, "Node C"])
        );

        let many: Vec<String> = (0..300).map(|i| format!("node-{i:03}")).collect();
        raw["general"]["pinnedProxies"] = json!(many);
        let capped = normalize_settings(&raw).expect("valid settings");
        let arr = capped["general"]["pinnedProxies"].as_array().unwrap();
        assert_eq!(arr.len(), 256);
        assert_eq!(arr[0], "node-000");
        assert_eq!(arr[255], "node-255");

        raw["general"]["pinnedProxies"] = json!("not-an-array");
        let fallback = normalize_settings(&raw).expect("valid settings");
        assert_eq!(fallback["general"]["pinnedProxies"], json!([]));
    }

    #[tokio::test]
    async fn update_value_deep_merges_selected_group_proxies() {
        let dir = tempfile::tempdir().unwrap();
        let svc = SettingService::new(dir.path());
        svc.update_value(json!({ "selectedGroupProxies": { "GroupA": "Node1" } }))
            .await
            .unwrap();
        let updated = svc
            .update_value(json!({ "selectedGroupProxies": { "GroupB": "Node2" } }))
            .await
            .unwrap();
        assert_eq!(updated["selectedGroupProxies"]["GroupA"], "Node1");
        assert_eq!(updated["selectedGroupProxies"]["GroupB"], "Node2");

        let cleared = svc
            .update_value(json!({ "selectedGroupProxies": { "GroupA": null } }))
            .await
            .unwrap();
        assert!(cleared["selectedGroupProxies"].get("GroupA").is_none());
        assert_eq!(cleared["selectedGroupProxies"]["GroupB"], "Node2");
    }

    #[test]
    fn tun_mtu_minimum_matches_1280() {
        assert!(validate_settings_value(&json!({ "kernel": { "tun": { "mtu": 1279 } } })).is_err());
        assert!(validate_settings_value(&json!({ "kernel": { "tun": { "mtu": 1280 } } })).is_ok());
    }

    #[tokio::test]
    async fn persist_value_does_not_overwrite_valid_backup_with_corrupt_primary() {
        let dir = tempfile::tempdir().unwrap();
        let svc = SettingService::new(dir.path());
        let valid_bak = serde_json::to_string_pretty(&default_app_config_json()).unwrap();
        let bak_path = dir.path().join("settings.json.bak");
        std::fs::write(&bak_path, &valid_bak).unwrap();
        std::fs::write(svc.config_path(), b"{not-valid-json").unwrap();

        svc.update_value(json!({ "general": { "language": "en" } }))
            .await
            .unwrap();
        assert_eq!(std::fs::read_to_string(&bak_path).unwrap(), valid_bak);
    }

    #[tokio::test]
    async fn load_rotates_empty_and_legacy_controller_secret_without_wiping_settings() {
        for bad_secret in ["", "   ", LEGACY_STATIC_CONTROLLER_SECRET] {
            let dir = tempfile::tempdir().unwrap();
            let mut cfg = default_app_config_json();
            cfg["general"]["language"] = json!("en");
            cfg["kernel"]["mixedPort"] = json!(17895);
            cfg["kernel"]["controllerSecret"] = json!(bad_secret);
            let path = dir.path().join("settings.json");
            std::fs::write(&path, serde_json::to_string_pretty(&cfg).unwrap()).unwrap();

            let svc = SettingService::new(dir.path());
            let loaded = svc.get_value().await;
            assert_eq!(loaded["general"]["language"], "en");
            assert_eq!(loaded["kernel"]["mixedPort"], 17895);
            let rotated = loaded["kernel"]["controllerSecret"].as_str().unwrap();
            assert!(!rotated.trim().is_empty());
            assert_ne!(rotated, LEGACY_STATIC_CONTROLLER_SECRET);

            let persisted: Value =
                serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
            assert_eq!(persisted["kernel"]["controllerSecret"], rotated);
            assert_eq!(persisted["general"]["language"], "en");
        }
    }
}
