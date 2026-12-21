use crate::atomic::{ensure_safe_identifier, read_checked, write_atomic, write_atomic_checked, WriteBatch};
use crate::converter::{
    compute_hwid_header, convert_subscription, extract_yaml_comment_title, parse_clash_deep_link,
    parse_metadata, SubscriptionMetadata,
};
use crate::models::{AddProfileDto, CustomRuleItem, ProfileItem};
use crate::net::{
    fetch_external_safe, read_response_capped, validate_external_url, SafeFetchOpts,
};
use crate::settings::{
    generate_controller_secret, subscription_user_agent, DEFAULT_SUBSCRIPTION_TIMEOUT_SECONDS,
    DEFAULT_SUBSCRIPTION_USER_AGENT,
};
use anyhow::{bail, Context, Result};
use reqwest::header::{HeaderMap, HeaderValue, USER_AGENT};
use reqwest::Url;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::Mutex;
use tracing::info;

const MAX_SUBSCRIPTION_BYTES: usize = 15 * 1024 * 1024; // 15 MiB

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
        tokio::task::spawn_blocking(move || write_atomic(&path, &bytes, true))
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
        } else {
            let raw = dto.content.unwrap_or_default();
            if raw.trim().is_empty() {
                "proxies: []\nproxy-groups:\n  - name: PROXY\n    type: select\n    proxies:\n      - DIRECT\nrules:\n  - MATCH,DIRECT\n".to_string()
            } else {
                convert_subscription(&raw)?
            }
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
            update_interval: meta.server_interval.or(Some(1440)),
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
        mut opts: ProfileFetchOptions,
    ) -> Result<ProfileItem> {
        ensure_safe_identifier(id)?;

        // Per-profile in-flight deduplication (std::sync::Mutex so Drop guard never fails)
        {
            let mut inflight = self
                .updating_ids
                .lock()
                .unwrap_or_else(|e| e.into_inner());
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

        // Snapshot metadata BEFORE releasing the lock for network I/O!
        let (url, orig_send_hwid, orig_update_via_proxy, orig_custom_ua) = {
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
            )
        };

        // Perform network I/O without holding `self.profiles` lock!
        let (content, meta) = self.fetch_remote_subscription(&url, &opts).await?;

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
        Ok(updated_item)
    }

    pub async fn update_all_remote_profiles(
        &self,
        opts: ProfileFetchOptions,
    ) -> Vec<(String, Result<ProfileItem>)> {
        let remote_ids: Vec<String> = self
            .get_profiles()
            .await
            .into_iter()
            .filter(|p| p.profile_type == "remote")
            .map(|p| p.id)
            .collect();
        self.update_profiles_concurrent(remote_ids, opts).await
    }

    /// Update only remote profiles eligible for background auto-update (`auto_update != Some(false)`
    /// and stale relative to their per-profile interval or `global_interval_mins`).
    pub async fn update_stale_auto_remote_profiles(
        &self,
        global_interval_mins: Option<u32>,
        opts: ProfileFetchOptions,
    ) -> Vec<(String, Result<ProfileItem>)> {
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
        self.update_profiles_concurrent(stale_ids, opts).await
    }

    async fn update_profiles_concurrent(
        &self,
        remote_ids: Vec<String>,
        opts: ProfileFetchOptions,
    ) -> Vec<(String, Result<ProfileItem>)> {
        use tokio::sync::Semaphore;

        if remote_ids.is_empty() {
            return Vec::new();
        }
        let sem = Arc::new(Semaphore::new(4));
        let mut results = Vec::with_capacity(remote_ids.len());
        let mut futs = Vec::with_capacity(remote_ids.len());
        for id in remote_ids {
            let sem_c = sem.clone();
            let opts_c = opts.clone();
            futs.push(async move {
                let _permit = sem_c.acquire().await.ok();
                let res = self.update_profile_with_options(&id, opts_c).await;
                (id, res)
            });
        }
        // Run up to 4 subscription refreshes concurrently per wave without requiring extra crates.
        let mut iter = futs.into_iter();
        while let Some(f1) = iter.next() {
            match (iter.next(), iter.next(), iter.next()) {
                (Some(f2), Some(f3), Some(f4)) => {
                    let (r1, r2, r3, r4) = tokio::join!(f1, f2, f3, f4);
                    results.extend([r1, r2, r3, r4]);
                }
                (Some(f2), Some(f3), None) => {
                    let (r1, r2, r3) = tokio::join!(f1, f2, f3);
                    results.extend([r1, r2, r3]);
                }
                (Some(f2), None, None) => {
                    let (r1, r2) = tokio::join!(f1, f2);
                    results.extend([r1, r2]);
                }
                (None, None, None) => results.push(f1.await),
                _ => unreachable!(),
            }
        }
        results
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

            if active_lock.as_deref() == Some(id) {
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
            stage_profiles_in(&data_dir, &profiles_file, &mut batch, &list, &contents_owned)?;
            batch.commit()?;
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

/// Fetch and convert a remote subscription using the shared SSRF-safe HTTP client,
/// redirect validation, 15 MiB size cap, and User-Agent handling.
///
/// For requests that also need origin-scoped `x-hwid` headers derived from a persistent device
/// seed, use [`fetch_remote_subscription_with_salt`] or [`ProfileManager`].
pub async fn fetch_remote_subscription(
    url: &str,
    opts: &ProfileFetchOptions,
) -> Result<(String, SubscriptionMetadata)> {
    fetch_remote_subscription_with_salt(url, opts, None).await
}

/// Same as [`fetch_remote_subscription`], additionally sending origin-scoped `x-hwid` and
/// `x-device-os` headers when `opts.send_hwid` is true and a non-empty `machine_salt` is provided.
pub async fn fetch_remote_subscription_with_salt(
    url_str: &str,
    opts: &ProfileFetchOptions,
    machine_salt: Option<&str>,
) -> Result<(String, SubscriptionMetadata)> {
    let initial_url = Url::parse(url_str).context("Invalid subscription URL")?;
    validate_subscription_url(&initial_url)?;

    let timeout = Duration::from_secs(
        opts.timeout_secs
            .unwrap_or(DEFAULT_SUBSCRIPTION_TIMEOUT_SECONDS)
            .clamp(5, 300),
    );

    let proxy_url = if opts.update_via_proxy {
        let Some(port) = opts.proxy_port else {
            bail!("Proxy update requested but local proxy port is unavailable");
        };
        Some(format!("http://127.0.0.1:{}", port))
    } else {
        None
    };

    let ua = subscription_user_agent(
        opts.custom_ua
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .or(opts.default_ua.as_deref()),
    );

    let device_os = match std::env::consts::OS {
        "windows" => "Windows",
        "macos" => "macOS",
        "linux" => "Linux",
        "android" => "Android",
        "ios" => "iOS",
        other => other,
    };

    info!(
        "Fetching remote subscription: {}",
        sanitize_url_for_log(&initial_url)
    );

    let salt = machine_salt.map(str::trim).filter(|s| !s.is_empty());
    let resp = fetch_external_safe(
        &initial_url,
        SafeFetchOpts {
            allow_http: true,
            max_redirects: 8,
            timeout,
            proxy_url: proxy_url.as_deref(),
            user_agent: None,
        },
        validate_subscription_url,
        |current_url| {
            let mut headers = HeaderMap::new();
            headers.insert(
                USER_AGENT,
                HeaderValue::from_str(&ua)
                    .unwrap_or_else(|_| HeaderValue::from_static(DEFAULT_SUBSCRIPTION_USER_AGENT)),
            );
            // Send HWID headers only to the original origin (never leak across cross-origin redirects)
            if opts.send_hwid && current_url.origin() == initial_url.origin() {
                if let Some(s) = salt {
                    let hwid = compute_hwid_header(url_str, s);
                    if let Ok(v) = HeaderValue::from_str(&hwid) {
                        headers.insert("x-hwid", v);
                    }
                    headers.insert("x-device-os", HeaderValue::from_static(device_os));
                }
            }
            headers
        },
    )
    .await?;

    let resp_headers = resp.headers().clone();
    let metadata = parse_metadata(&resp_headers);

    if let Err(status_err) = resp.error_for_status_ref() {
        if let Some(ref dev_status) = metadata.device_status {
            bail!(
                "Subscription rejected (device status: {}): {}",
                dev_status,
                status_err
            );
        }
        return Err(status_err.into());
    }

    // Stream response with strict 15 MiB ceiling before buffering
    let buf = read_response_capped(resp, MAX_SUBSCRIPTION_BYTES).await?;
    let raw_text = String::from_utf8(buf).context("Subscription body is not valid UTF-8")?;

    let converted = convert_subscription(&raw_text)
        .with_context(|| "Failed to parse and convert subscription content")?;

    Ok((converted, metadata))
}

pub(crate) fn read_profile_raw_in(data_dir: &Path, id: &str) -> Result<String> {
    ensure_safe_identifier(id)?;
    let path = data_dir.join("profiles").join(format!("{}.yaml", id));
    read_checked(&path, |text| {
        if text.trim().is_empty() {
            return None;
        }
        Some(text.to_string())
    })
    .with_context(|| format!("Failed to read profile YAML at {}", path.display()))
}

pub(crate) fn read_profile_in(data_dir: &Path, id: &str) -> Result<String> {
    ensure_safe_identifier(id)?;
    let path = data_dir.join("profiles").join(format!("{}.yaml", id));
    read_checked(&path, |text| {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return None;
        }
        validate_yaml(text).ok()?;
        Some(text.to_string())
    })
    .with_context(|| format!("Failed to read valid profile YAML at {}", path.display()))
}

pub(crate) fn stage_profiles_in(
    data_dir: &Path,
    profiles_file: &Path,
    batch: &mut WriteBatch,
    list: &[ProfileItem],
    contents: &std::collections::HashMap<String, String>,
) -> Result<()> {
    validate_profile_ids(list)?;
    if contents.len() != list.len() {
        bail!("Profile content count mismatch");
    }
    for item in list {
        let yaml = contents.get(&item.id).context("Missing profile content")?;
        validate_yaml(yaml)?;
        let path = data_dir.join("profiles").join(format!("{}.yaml", item.id));
        batch.add(&path, yaml.as_bytes(), true)?;
    }
    batch.add(profiles_file, &serde_json::to_vec_pretty(list)?, true)
}

fn sanitize_url_for_log(url: &Url) -> String {
    match (url.host_str(), url.port()) {
        (Some(host), Some(port)) => format!("{}://{}:{}/***", url.scheme(), host, port),
        (Some(host), None) => format!("{}://{}/***", url.scheme(), host),
        _ => format!("{}://***", url.scheme()),
    }
}

fn load_or_create_device_seed(data_dir: &Path) -> String {
    let seed_path = data_dir.join("subscription-device-id");
    if let Ok(existing) = fs::read_to_string(&seed_path) {
        let trimmed = existing.trim();
        if trimmed.len() >= 16 {
            return trimmed.to_string();
        }
    }
    let generated = generate_controller_secret();
    let _ = write_atomic(&seed_path, generated.as_bytes(), false);
    generated
}

fn validate_subscription_url(url: &Url) -> Result<()> {
    validate_external_url(url, true)
}

struct ScopeGuard<F: FnOnce()>(Option<F>);
impl<F: FnOnce()> Drop for ScopeGuard<F> {
    fn drop(&mut self) {
        if let Some(f) = self.0.take() {
            f();
        }
    }
}
fn scopeguard<F: FnOnce()>(f: F) -> ScopeGuard<F> {
    ScopeGuard(Some(f))
}

fn selected_profile<'a>(list: &'a [ProfileItem], id: Option<&str>) -> Option<&'a ProfileItem> {
    match id {
        Some(id) => list.iter().find(|p| p.id == id),
        None => list.first(),
    }
}

pub(crate) fn validate_profile_ids(list: &[ProfileItem]) -> Result<()> {
    let mut ids = HashSet::new();
    for p in list {
        ensure_safe_identifier(&p.id)?;
        if !ids.insert(p.id.to_ascii_lowercase()) {
            bail!("Duplicate profile id");
        }
    }
    Ok(())
}

fn apply_remote_title_if_not_manual(
    profile: &mut ProfileItem,
    provider_name: Option<String>,
    content: &str,
) {
    if profile.name_source.as_deref() == Some("manual") {
        return;
    }
    let next_name = provider_name
        .or_else(|| extract_yaml_comment_title(content))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    if let Some(next) = next_name {
        profile.name = next;
        profile.name_source = Some("subscription".to_string());
    }
}

pub(crate) fn validate_yaml(text: &str) -> Result<()> {
    let cleaned = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut doc: serde_yaml::Value =
        serde_yaml::from_str(cleaned).context("Invalid profile YAML")?;
    doc.apply_merge().context("Invalid profile YAML")?;
    if !doc.is_mapping() {
        bail!("Profile YAML must be a non-empty document with a mapping");
    }
    Ok(())
}

/// Returns true if a remote profile is eligible for automatic background refresh at `now_unix`.
pub fn is_profile_due_for_auto_update(
    profile: &ProfileItem,
    global_interval_mins: Option<u32>,
    now_unix: i64,
) -> bool {
    if profile.profile_type != "remote" {
        return false;
    }
    if profile.url.as_deref().is_none_or(|u| u.trim().is_empty()) {
        return false;
    }
    if profile.auto_update == Some(false) {
        return false;
    }
    let interval_mins = profile
        .update_interval
        .filter(|&m| m > 0)
        .or_else(|| profile.server_interval.filter(|&m| m > 0))
        .or_else(|| global_interval_mins.filter(|&m| m > 0))
        .unwrap_or(1440);
    let updated_secs = if profile.updated_at > 10_000_000_000 {
        profile.updated_at / 1000
    } else {
        profile.updated_at
    };
    updated_secs <= 0 || now_unix.saturating_sub(updated_secs) >= i64::from(interval_mins) * 60
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_title_updates_non_manual_profiles_and_preserves_manual() {
        // Legacy profile (name_source == None) updates from provider_name header.
        let mut legacy = ProfileItem {
            name: "old.example.com".to_string(),
            name_source: None,
            ..Default::default()
        };
        apply_remote_title_if_not_manual(&mut legacy, Some("Provider A".to_string()), "");
        assert_eq!(legacy.name, "Provider A");
        assert_eq!(legacy.name_source.as_deref(), Some("subscription"));

        // Fallback profile updates from YAML `#profile-title:` when header is missing.
        let mut fallback = ProfileItem {
            name: "sub.example.com".to_string(),
            name_source: Some("fallback".to_string()),
            ..Default::default()
        };
        apply_remote_title_if_not_manual(
            &mut fallback,
            None,
            "#profile-title: From YAML\nproxies: []\n",
        );
        assert_eq!(fallback.name, "From YAML");
        assert_eq!(fallback.name_source.as_deref(), Some("subscription"));

        // Subscription-named profile updates when provider renames it.
        let mut sub = ProfileItem {
            name: "Old Brand".to_string(),
            name_source: Some("subscription".to_string()),
            ..Default::default()
        };
        apply_remote_title_if_not_manual(&mut sub, Some("New Brand".to_string()), "");
        assert_eq!(sub.name, "New Brand");
        assert_eq!(sub.name_source.as_deref(), Some("subscription"));

        // Manually named profile is never overwritten.
        let mut manual = ProfileItem {
            name: "My Custom Name".to_string(),
            name_source: Some("manual".to_string()),
            ..Default::default()
        };
        apply_remote_title_if_not_manual(
            &mut manual,
            Some("Provider Override".to_string()),
            "#profile-title: YAML Override\n",
        );
        assert_eq!(manual.name, "My Custom Name");
        assert_eq!(manual.name_source.as_deref(), Some("manual"));
    }

    #[test]
    fn auto_update_eligibility_respects_flag_and_per_profile_interval() {
        let now = 1_700_000_000i64;
        let disabled = ProfileItem {
            profile_type: "remote".into(),
            url: Some("https://example.com/sub".into()),
            auto_update: Some(false),
            updated_at: 0,
            ..Default::default()
        };
        assert!(!is_profile_due_for_auto_update(&disabled, Some(60), now));

        let fresh = ProfileItem {
            profile_type: "remote".into(),
            url: Some("https://example.com/sub".into()),
            auto_update: Some(true),
            update_interval: Some(120),
            updated_at: now - 60 * 60, // 60m old < 120m
            ..Default::default()
        };
        assert!(!is_profile_due_for_auto_update(&fresh, Some(30), now));

        let stale = ProfileItem {
            updated_at: now - 121 * 60, // 121m old >= 120m
            ..fresh.clone()
        };
        assert!(is_profile_due_for_auto_update(&stale, Some(30), now));

        let local = ProfileItem {
            profile_type: "local".into(),
            url: Some("https://example.com/sub".into()),
            updated_at: 0,
            ..Default::default()
        };
        assert!(!is_profile_due_for_auto_update(&local, Some(30), now));
    }
}
