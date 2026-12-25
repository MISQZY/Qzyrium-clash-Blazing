mod remote;

pub use remote::{
    effective_profile_interval_mins, fetch_remote_subscription,
    fetch_remote_subscription_with_salt, fetch_remote_subscription_with_salt_and_convert_options,
    is_profile_due_for_auto_update, is_profile_stale_for_startup, next_auto_update_delay_secs,
};
#[cfg(test)]
mod tests;

use crate::atomic::{ensure_safe_identifier, read_checked, write_atomic_checked, WriteBatch};
use crate::converter::{
    convert_subscription, extract_yaml_comment_title, parse_clash_deep_link, SubscriptionMetadata,
};
use crate::models::{AddProfileDto, CustomRuleItem, ProfileItem};
use anyhow::{bail, Context, Result};
use futures_util::stream::{self, StreamExt};
use reqwest::Url;
use std::collections::HashSet;
use std::fs;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::Mutex;
use tracing::info;

use remote::{
    apply_remote_title_if_not_manual, load_or_create_device_seed, scopeguard, selected_profile,
};
pub(crate) use remote::{read_profile_in, stage_profiles_in, validate_profile_ids, validate_yaml};

#[derive(Debug, Clone, Default)]
pub struct ProfileFetchOptions {
    pub custom_ua: Option<String>,
    pub default_ua: Option<String>,
    pub send_hwid: bool,
    pub update_via_proxy: bool,
    pub proxy_port: Option<u16>,
    pub timeout_secs: Option<u64>,
}

pub struct ProfileManager {
    data_dir: PathBuf,
    profiles_file: PathBuf,
    pub(crate) profiles: Arc<Mutex<Vec<ProfileItem>>>,
    pub(crate) active_id: Arc<Mutex<Option<String>>>,
    updating_ids: Arc<std::sync::Mutex<HashSet<String>>>,
    machine_salt: String,
}

impl ProfileManager {
    pub fn new(data_dir: &Path) -> Self {
        let profiles_file = data_dir.join("profiles.json");

        let initial_profiles = read_checked(&profiles_file, |data| {
            let profiles = serde_json::from_str::<Vec<ProfileItem>>(data).ok()?;
            validate_profile_ids(&profiles).ok()?;
            Some(profiles)
        })
        .unwrap_or_default();

        let machine_salt = load_or_create_device_seed(data_dir);

        Self {
            data_dir: data_dir.to_path_buf(),
            profiles_file,
            profiles: Arc::new(Mutex::new(initial_profiles)),
            active_id: Arc::new(Mutex::new(None)),
            updating_ids: Arc::new(std::sync::Mutex::new(HashSet::new())),
            machine_salt,
        }
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub(crate) fn profiles_file(&self) -> &Path {
        &self.profiles_file
    }

    pub async fn get_profiles(&self) -> Vec<ProfileItem> {
        self.profiles.lock().await.clone()
    }

    pub async fn get_profile_by_id(&self, id: &str) -> Option<ProfileItem> {
        self.profiles
            .lock()
            .await
            .iter()
            .find(|p| p.id == id)
            .cloned()
    }

    pub async fn get_profile_content(&self, id: &str) -> Result<String> {
        let _guard = self.profiles.lock().await;
        self.read_profile_async(id).await
    }

    async fn read_profile_async(&self, id: &str) -> Result<String> {
        ensure_safe_identifier(id)?;
        let data_dir = self.data_dir.clone();
        let id_owned = id.to_string();
        tokio::task::spawn_blocking(move || read_profile_in(&data_dir, &id_owned))
            .await
            .context("Profile read task panicked")?
    }

    pub async fn save_profile_content(&self, id: &str, content: &str) -> Result<()> {
        ensure_safe_identifier(id)?;
        validate_yaml(content)?;
        let guard = self.profiles.lock().await;
        if !guard.iter().any(|item| item.id == id) {
            bail!("Profile not found");
        }
        let path = self.profile_yaml_path(id);
        let bytes = content.as_bytes().to_vec();
        tokio::task::spawn_blocking(move || {
            write_atomic_checked(&path, &bytes, true, remote::is_valid_profile_yaml_bytes)
        })
        .await
        .context("Profile content save task panicked")?
    }

    pub async fn get_active_profile_id(&self) -> Option<String> {
        self.active_id.lock().await.clone()
    }

    pub async fn set_active_profile_id(&self, id: Option<String>) {
        *self.active_id.lock().await = id;
    }

    pub async fn get_active_profile(&self) -> Option<ProfileItem> {
        let profiles = self.profiles.lock().await;
        let active = self.active_id.lock().await;
        selected_profile(&profiles, active.as_deref()).cloned()
    }

    pub async fn get_active_profile_with_content(&self) -> Result<(ProfileItem, String)> {
        let profiles = self.profiles.lock().await;
        let active = self.active_id.lock().await;
        let profile = selected_profile(&profiles, active.as_deref())
            .context("No active profile")?
            .clone();
        let content = self.read_profile_async(&profile.id).await?;
        Ok((profile, content))
    }

    pub async fn get_active_profile_content(&self) -> Result<String> {
        self.get_active_profile_with_content()
            .await
            .map(|(_, content)| content)
    }

    pub fn profile_yaml_path(&self, id: &str) -> PathBuf {
        self.data_dir.join("profiles").join(format!("{}.yaml", id))
    }

    pub async fn add_profile(&self, dto: AddProfileDto) -> Result<ProfileItem> {
        self.add_profile_with_options(dto, ProfileFetchOptions::default())
            .await
    }

    pub async fn add_profile_with_options(
        &self,
        mut dto: AddProfileDto,
        mut opts: ProfileFetchOptions,
    ) -> Result<ProfileItem> {
        let id = uuid::Uuid::new_v4().to_string();
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs() as i64;
        tokio::fs::create_dir_all(self.data_dir.join("profiles")).await?;

        // Unwrap clash:// deep link if passed as URL
        if let Some(ref raw_url) = dto.url {
            if let Some((extracted_url, extracted_name)) = parse_clash_deep_link(raw_url) {
                dto.url = Some(extracted_url);
                if dto
                    .name
                    .as_deref()
                    .map(|s| s.trim().is_empty())
                    .unwrap_or(true)
                {
                    dto.name = extracted_name;
                }
            }
        }

        if let Some(sh) = dto.send_hwid {
            opts.send_hwid = sh;
        }
        if let Some(uvp) = dto.update_via_proxy {
            opts.update_via_proxy = uvp;
        }
        if dto.custom_ua.is_some() {
            opts.custom_ua = dto.custom_ua.clone();
        }

        let mut meta = SubscriptionMetadata::default();
        let final_content = if dto.profile_type == "remote" {
            let url = dto
                .url
                .as_ref()
                .context("URL is required for remote profile")?;
            let (content, fetched_meta) = self.fetch_remote_subscription(url, &opts).await?;
            meta = fetched_meta;
            content
        } else if dto.profile_type == "local" {
            let raw = dto.content.unwrap_or_default();
            if raw.trim().is_empty() {
                "proxies: []\nproxy-groups:\n  - name: PROXY\n    type: select\n    proxies:\n      - DIRECT\nrules:\n  - MATCH,DIRECT\n".to_string()
            } else {
                convert_subscription(&raw)?
            }
        } else {
            bail!("Unsupported profile type: {}", dto.profile_type);
        };

        let explicit_name = dto
            .name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);

        let (name, name_source) = if let Some(n) = explicit_name {
            (n, Some("manual".to_string()))
        } else if let Some(n) = meta.provider_name.clone() {
            (n, Some("subscription".to_string()))
        } else if let Some(n) = extract_yaml_comment_title(&final_content) {
            (n, Some("subscription".to_string()))
        } else {
            let fallback = if let Some(ref u) = dto.url {
                Url::parse(u)
                    .ok()
                    .and_then(|parsed| parsed.host_str().map(String::from))
                    .unwrap_or_else(|| "Remote Subscription".to_string())
            } else {
                "Local Profile".to_string()
            };
            (fallback, Some("fallback".to_string()))
        };

        let item = ProfileItem {
            id: id.clone(),
            name,
            name_source,
            profile_type: dto.profile_type,
            url: dto.url,
            updated_at: now,
            extra: meta.user_info,
            home_url: None,
            update_interval: None,
            server_interval: meta.server_interval,
            send_hwid: Some(opts.send_hwid),
            update_via_proxy: Some(opts.update_via_proxy),
            auto_update: Some(true),
            custom_ua: dto.custom_ua,
            logo: meta.profile_logo,
            background: meta.profile_background,
            announce: meta.announce,
            support_url: meta.support_url,
            display_mode: meta.display_mode,
            protocols_hidden: meta.protocols_hidden,
            device_status: meta.device_status,
            custom_rules: Vec::new(),
        };

        let mut lock = self.profiles.lock().await;
        let mut active_lock = self.active_id.lock().await;
        let mut next = lock.clone();
        next.push(item.clone());
        self.save_profile_pair(&next, &id, &final_content).await?;
        *lock = next;
        if active_lock.is_none() {
            *active_lock = Some(id);
        }

        info!("Profile added successfully: {}", item.name);
        Ok(item)
    }

    pub async fn update_profile(&self, id: &str) -> Result<ProfileItem> {
        self.update_profile_with_options(id, ProfileFetchOptions::default())
            .await
    }

    pub async fn update_profile_with_options(
        &self,
        id: &str,
        opts: ProfileFetchOptions,
    ) -> Result<ProfileItem> {
        let (item, _) = self
            .update_profile_with_validator(id, opts, |_, _| async { Ok(()) })
            .await?;
        Ok(item)
    }

    /// Fetch, validate (`validate_yaml` + caller `validate` hook) **outside** the profiles lock,
    /// verify the profile snapshot was not concurrently modified, and atomically commit YAML + metadata.
    pub async fn update_profile_with_validator<V, Fut>(
        &self,
        id: &str,
        opts: ProfileFetchOptions,
        validate: V,
    ) -> Result<(ProfileItem, String)>
    where
        V: FnOnce(String, Vec<CustomRuleItem>) -> Fut,
        Fut: Future<Output = Result<()>>,
    {
        self.update_profile_inner(
            id,
            opts,
            |url, fetch_opts| async move {
                self.fetch_remote_subscription(&url, &fetch_opts).await
            },
            validate,
        )
        .await
    }

    async fn update_profile_inner<F, FFut, V, VFut>(
        &self,
        id: &str,
        mut opts: ProfileFetchOptions,
        fetch: F,
        validate: V,
    ) -> Result<(ProfileItem, String)>
    where
        F: FnOnce(String, ProfileFetchOptions) -> FFut,
        FFut: Future<Output = Result<(String, SubscriptionMetadata)>>,
        V: FnOnce(String, Vec<CustomRuleItem>) -> VFut,
        VFut: Future<Output = Result<()>>,
    {
        ensure_safe_identifier(id)?;

        // Per-profile in-flight deduplication (std::sync::Mutex so Drop guard never fails)
        {
            let mut inflight = self.updating_ids.lock().unwrap_or_else(|e| e.into_inner());
            if !inflight.insert(id.to_string()) {
                bail!("Profile {} is already updating", id);
            }
        }
        let guard_ids = self.updating_ids.clone();
        let guard_id = id.to_string();
        let _cleanup = scopeguard(move || {
            let mut g = guard_ids.lock().unwrap_or_else(|e| e.into_inner());
            g.remove(&guard_id);
        });

        // Snapshot metadata BEFORE releasing the lock for network I/O and semantic validation!
        let (url, orig_send_hwid, orig_update_via_proxy, orig_custom_ua, orig_custom_rules) = {
            let lock = self.profiles.lock().await;
            let profile = lock
                .iter()
                .find(|p| p.id == id)
                .context("Profile not found")?;
            if profile.profile_type != "remote" {
                bail!("Only remote profiles can be updated via URL");
            }
            if let Some(sh) = profile.send_hwid {
                opts.send_hwid = sh;
            }
            if let Some(uvp) = profile.update_via_proxy {
                opts.update_via_proxy = uvp;
            }
            if opts.custom_ua.is_none() {
                opts.custom_ua = profile.custom_ua.clone();
            }
            (
                profile.url.clone().context("Profile URL is missing")?,
                profile.send_hwid,
                profile.update_via_proxy,
                profile.custom_ua.clone(),
                profile.custom_rules.clone(),
            )
        };

        // Perform network I/O and semantic validation without holding `self.profiles` lock!
        let (content, meta) = fetch(url.clone(), opts).await?;
        let yaml_check = content.clone();
        tokio::task::spawn_blocking(move || validate_yaml(&yaml_check))
            .await
            .context("Profile YAML validation task panicked")??;
        validate(content.clone(), orig_custom_rules.clone()).await?;

        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs() as i64;
        let mut lock = self.profiles.lock().await;
        let mut next = lock.clone();
        let profile = next
            .iter_mut()
            .find(|p| p.id == id)
            .context("Profile was deleted during update")?;
        if profile.url.as_deref() != Some(url.as_str())
            || profile.profile_type != "remote"
            || profile.send_hwid != orig_send_hwid
            || profile.update_via_proxy != orig_update_via_proxy
            || profile.custom_ua != orig_custom_ua
            || profile.custom_rules != orig_custom_rules
        {
            bail!("Subscription changed during update");
        }
        profile.updated_at = now;
        apply_remote_title_if_not_manual(profile, meta.provider_name, &content);
        if meta.user_info.is_some() {
            profile.extra = meta.user_info;
        }
        profile.server_interval = meta.server_interval;
        profile.logo = meta.profile_logo;
        profile.background = meta.profile_background;
        profile.announce = meta.announce;
        profile.support_url = meta.support_url;
        if meta.display_mode.is_some() && profile.display_mode.is_none() {
            profile.display_mode = meta.display_mode;
        }
        if meta.protocols_hidden.is_some() && profile.protocols_hidden.is_none() {
            profile.protocols_hidden = meta.protocols_hidden;
        }
        profile.device_status = meta.device_status;

        let updated_item = profile.clone();
        self.save_profile_pair(&next, id, &content).await?;
        *lock = next;
        drop(lock);

        info!("Profile updated successfully: {}", updated_item.name);
        Ok((updated_item, content))
    }

    pub async fn update_all_remote_profiles(
        &self,
        opts: ProfileFetchOptions,
    ) -> Vec<(String, Result<ProfileItem>)> {
        self.update_all_remote_profiles_with_validator(opts, |_, _| async { Ok(()) })
            .await
    }

    pub async fn update_all_remote_profiles_with_validator<V, Fut>(
        &self,
        opts: ProfileFetchOptions,
        validate: V,
    ) -> Vec<(String, Result<ProfileItem>)>
    where
        V: Fn(String, Vec<CustomRuleItem>) -> Fut + Clone,
        Fut: Future<Output = Result<()>>,
    {
        let remote_ids: Vec<String> = self
            .get_profiles()
            .await
            .into_iter()
            .filter(|p| p.profile_type == "remote")
            .map(|p| p.id)
            .collect();
        self.update_profiles_concurrent_with_validator(remote_ids, opts, validate)
            .await
    }

    /// Update only remote profiles eligible for background auto-update (`auto_update != Some(false)`
    /// and stale relative to their per-profile interval or `global_interval_mins`).
    pub async fn update_stale_auto_remote_profiles(
        &self,
        global_interval_mins: Option<u32>,
        opts: ProfileFetchOptions,
    ) -> Vec<(String, Result<ProfileItem>)> {
        self.update_stale_auto_remote_profiles_with_validator(
            global_interval_mins,
            opts,
            |_, _| async { Ok(()) },
        )
        .await
    }

    pub async fn update_stale_auto_remote_profiles_with_validator<V, Fut>(
        &self,
        global_interval_mins: Option<u32>,
        opts: ProfileFetchOptions,
        validate: V,
    ) -> Vec<(String, Result<ProfileItem>)>
    where
        V: Fn(String, Vec<CustomRuleItem>) -> Fut + Clone,
        Fut: Future<Output = Result<()>>,
    {
        let now_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let stale_ids: Vec<String> = self
            .get_profiles()
            .await
            .into_iter()
            .filter(|p| is_profile_due_for_auto_update(p, global_interval_mins, now_unix))
            .map(|p| p.id)
            .collect();
        self.update_profiles_concurrent_with_validator(stale_ids, opts, validate)
            .await
    }

    /// Update only remote profiles eligible for startup refresh whose age meets `max_age_secs`.
    pub async fn update_startup_stale_remote_profiles_with_validator<V, Fut>(
        &self,
        max_age_secs: i64,
        opts: ProfileFetchOptions,
        validate: V,
    ) -> Vec<(String, Result<ProfileItem>)>
    where
        V: Fn(String, Vec<CustomRuleItem>) -> Fut + Clone,
        Fut: Future<Output = Result<()>>,
    {
        let now_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let stale_ids: Vec<String> = self
            .get_profiles()
            .await
            .into_iter()
            .filter(|p| is_profile_stale_for_startup(p, max_age_secs, now_unix))
            .map(|p| p.id)
            .collect();
        self.update_profiles_concurrent_with_validator(stale_ids, opts, validate)
            .await
    }

    async fn update_profiles_concurrent_with_validator<V, Fut>(
        &self,
        remote_ids: Vec<String>,
        opts: ProfileFetchOptions,
        validate: V,
    ) -> Vec<(String, Result<ProfileItem>)>
    where
        V: Fn(String, Vec<CustomRuleItem>) -> Fut + Clone,
        Fut: Future<Output = Result<()>>,
    {
        if remote_ids.is_empty() {
            return Vec::new();
        }
        stream::iter(remote_ids)
            .map(|id| {
                let opts_c = opts.clone();
                let validate_c = validate.clone();
                async move {
                    let res = self
                        .update_profile_with_validator(&id, opts_c, validate_c)
                        .await
                        .map(|(item, _)| item);
                    (id, res)
                }
            })
            .buffer_unordered(4)
            .collect()
            .await
    }

    async fn mutate_profile<F>(&self, id: &str, mutator: F) -> Result<ProfileItem>
    where
        F: FnOnce(&mut ProfileItem),
    {
        ensure_safe_identifier(id)?;
        let mut lock = self.profiles.lock().await;
        let mut next = lock.clone();
        let profile = next
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or_else(|| anyhow::anyhow!("Profile not found: {}", id))?;
        mutator(profile);
        let cloned = profile.clone();
        self.save_profiles_locked(&next).await?;
        *lock = next;
        Ok(cloned)
    }

    pub async fn update_profile_item(&self, mut updated: ProfileItem) -> Result<ProfileItem> {
        if !matches!(updated.profile_type.as_str(), "remote" | "local") {
            bail!("Unsupported profile type: {}", updated.profile_type);
        }
        if updated.profile_type == "remote" {
            if let Some(ref url) = updated.url {
                let parsed = reqwest::Url::parse(url.trim()).context("Invalid profile URL")?;
                if !matches!(parsed.scheme(), "http" | "https")
                    || !parsed.username().is_empty()
                    || parsed.password().is_some()
                {
                    bail!("Profile URL must be http:// or https:// without embedded credentials");
                }
            }
        }
        if let Some(ref s) = updated.support_url {
            if !s.trim().is_empty() {
                crate::net::validate_external_open_url(s)?;
            }
        }
        if let Some(ref h) = updated.home_url {
            if !h.trim().is_empty() {
                crate::net::validate_external_open_url(h)?;
            }
        }
        let id = updated.id.clone();
        self.mutate_profile(&id, move |profile| {
            if updated.name != profile.name && updated.name_source == profile.name_source {
                updated.name_source = Some("manual".to_string());
            }
            *profile = updated;
        })
        .await
    }

    pub async fn save_custom_rules(
        &self,
        id: &str,
        rules: Vec<CustomRuleItem>,
    ) -> Result<ProfileItem> {
        self.mutate_custom_rules(id, |existing| {
            *existing = rules;
        })
        .await
    }

    /// Atomically read-modify-write a profile's `custom_rules` under the profiles mutex.
    pub async fn mutate_custom_rules<F>(&self, id: &str, mutator: F) -> Result<ProfileItem>
    where
        F: FnOnce(&mut Vec<CustomRuleItem>),
    {
        self.mutate_profile(id, |profile| mutator(&mut profile.custom_rules))
            .await
    }

    pub async fn delete_profile(&self, id: &str) -> Result<()> {
        ensure_safe_identifier(id)?;
        let mut lock = self.profiles.lock().await;
        if let Some(pos) = lock.iter().position(|p| p.id == id) {
            let mut active_lock = self.active_id.lock().await;
            let mut next = lock.clone();
            next.remove(pos);
            self.save_profiles_locked(&next).await?;
            *lock = next;

            let yaml_path = self.profile_yaml_path(id);
            let bak_path = yaml_path.with_file_name(format!("{}.yaml.bak", id));
            let _ = tokio::task::spawn_blocking(move || {
                let _ = fs::remove_file(&yaml_path);
                let _ = fs::remove_file(&bak_path);
            })
            .await;

            let active_dangling = active_lock
                .as_deref()
                .is_some_and(|aid| !lock.iter().any(|p| p.id == aid));
            if active_lock.as_deref() == Some(id) || active_dangling {
                *active_lock = lock.first().map(|p| p.id.clone());
            }
        }
        Ok(())
    }

    pub async fn replace_all_profiles(
        &self,
        list: Vec<ProfileItem>,
        contents: &std::collections::HashMap<String, String>,
    ) -> Result<()> {
        let mut lock = self.profiles.lock().await;
        let mut active = self.active_id.lock().await;
        let data_dir = self.data_dir.clone();
        let profiles_file = self.profiles_file.clone();
        let contents_owned = contents.clone();
        let list = tokio::task::spawn_blocking(move || -> Result<Vec<ProfileItem>> {
            let mut batch = WriteBatch::default();
            stage_profiles_in(
                &data_dir,
                &profiles_file,
                &mut batch,
                &list,
                &contents_owned,
            )?;
            batch.commit()?;
            // Clean up orphaned `.yaml` / `.yaml.bak` files removed by replacement so stale
            // VPN credentials do not remain on disk (case-insensitive for Windows NTFS).
            let keep_ids: std::collections::HashSet<String> =
                list.iter().map(|p| p.id.to_ascii_lowercase()).collect();
            let profiles_dir = data_dir.join("profiles");
            if let Ok(entries) = std::fs::read_dir(&profiles_dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                        continue;
                    };
                    let stem = name
                        .strip_suffix(".yaml.bak")
                        .or_else(|| name.strip_suffix(".yaml"));
                    if let Some(id_stem) = stem {
                        if !keep_ids.contains(&id_stem.to_ascii_lowercase()) {
                            let _ = std::fs::remove_file(&path);
                        }
                    }
                }
            }
            Ok(list)
        })
        .await
        .context("Replace profiles task panicked")??;
        if selected_profile(&list, active.as_deref()).is_none() || active.is_none() {
            *active = list.first().map(|p| p.id.clone());
        }
        *lock = list;
        Ok(())
    }

    async fn save_profile_pair(&self, list: &[ProfileItem], id: &str, yaml: &str) -> Result<()> {
        validate_yaml(yaml)?;
        let yaml_path = self.profile_yaml_path(id);
        let profiles_file = self.profiles_file.clone();
        let yaml_bytes = yaml.as_bytes().to_vec();
        let list_bytes = serde_json::to_vec_pretty(list)?;
        tokio::task::spawn_blocking(move || {
            let mut batch = WriteBatch::default();
            batch.add(&yaml_path, &yaml_bytes, true)?;
            batch.add(&profiles_file, &list_bytes, true)?;
            batch.commit()
        })
        .await
        .context("Profile pair save task panicked")?
    }

    async fn fetch_remote_subscription(
        &self,
        url_str: &str,
        opts: &ProfileFetchOptions,
    ) -> Result<(String, SubscriptionMetadata)> {
        fetch_remote_subscription_with_salt(url_str, opts, Some(self.machine_salt.as_str())).await
    }

    async fn save_profiles_locked(&self, list: &[ProfileItem]) -> Result<()> {
        let serialized = serde_json::to_vec_pretty(list)?;
        let path = self.profiles_file.clone();
        tokio::task::spawn_blocking(move || {
            write_atomic_checked(&path, &serialized, true, |bytes| {
                std::str::from_utf8(bytes)
                    .ok()
                    .map(|s| s.strip_prefix('\u{feff}').unwrap_or(s))
                    .and_then(|s| serde_json::from_str::<Vec<ProfileItem>>(s).ok())
                    .is_some_and(|profiles| validate_profile_ids(&profiles).is_ok())
            })
        })
        .await
        .context("Profiles save task panicked")?
    }
}
