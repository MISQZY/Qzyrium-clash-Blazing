use crate::atomic::{ensure_safe_identifier, read_checked, write_atomic, WriteBatch};
use crate::converter::{
    compute_hwid_header, convert_subscription, extract_yaml_comment_title, parse_clash_deep_link,
    parse_metadata, SubscriptionMetadata,
};
use crate::models::{AddProfileDto, CustomRuleItem, ProfileItem};
use crate::settings::{subscription_user_agent, DEFAULT_SUBSCRIPTION_TIMEOUT_SECONDS};
use anyhow::{bail, Context, Result};
use reqwest::header::{HeaderMap, HeaderValue, USER_AGENT};
use reqwest::{Client, Proxy, Url};
use std::collections::HashSet;
use std::fs;
use std::net::IpAddr;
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
        self.read_profile(id)
    }

    pub(crate) fn read_profile(&self, id: &str) -> Result<String> {
        ensure_safe_identifier(id)?;
        let path = self.profile_yaml_path(id);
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

    pub async fn save_profile_content(&self, id: &str, content: &str) -> Result<()> {
        ensure_safe_identifier(id)?;
        validate_yaml(content)?;
        let guard = self.profiles.lock().await;
        if !guard.iter().any(|item| item.id == id) {
            bail!("Profile not found");
        }
        write_atomic(&self.profile_yaml_path(id), content.as_bytes(), true)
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
        let profile =
            selected_profile(&profiles, active.as_deref()).context("No active profile")?;
        Ok((profile.clone(), self.read_profile(&profile.id)?))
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
        fs::create_dir_all(self.data_dir.join("profiles"))?;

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

        let name = explicit_name
            .or_else(|| meta.provider_name.clone())
            .or_else(|| extract_yaml_comment_title(&final_content))
            .unwrap_or_else(|| {
                if let Some(ref u) = dto.url {
                    Url::parse(u)
                        .ok()
                        .and_then(|parsed| parsed.host_str().map(String::from))
                        .unwrap_or_else(|| "Remote Subscription".to_string())
                } else {
                    "Local Profile".to_string()
                }
            });

        let item = ProfileItem {
            id: id.clone(),
            name,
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
        self.save_profile_pair(&next, &id, &final_content)?;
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
        self.save_profile_pair(&next, id, &content)?;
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

        let mut results = Vec::with_capacity(remote_ids.len());
        for id in remote_ids {
            let res = self.update_profile_with_options(&id, opts.clone()).await;
            results.push((id, res));
        }
        results
    }

    pub async fn update_profile_item(&self, updated: ProfileItem) -> Result<ProfileItem> {
        ensure_safe_identifier(&updated.id)?;
        let mut lock = self.profiles.lock().await;
        let mut next = lock.clone();
        let profile = next
            .iter_mut()
            .find(|p| p.id == updated.id)
            .ok_or_else(|| anyhow::anyhow!("Profile not found: {}", updated.id))?;
        *profile = updated.clone();
        self.save_profiles_locked(&next)?;
        *lock = next;
        Ok(updated)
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
        ensure_safe_identifier(id)?;
        let mut lock = self.profiles.lock().await;
        let mut next = lock.clone();
        let profile = next
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or_else(|| anyhow::anyhow!("Profile not found: {}", id))?;
        mutator(&mut profile.custom_rules);
        let cloned = profile.clone();
        self.save_profiles_locked(&next)?;
        *lock = next;
        Ok(cloned)
    }

    pub async fn delete_profile(&self, id: &str) -> Result<()> {
        ensure_safe_identifier(id)?;
        let mut lock = self.profiles.lock().await;
        if let Some(pos) = lock.iter().position(|p| p.id == id) {
            let mut active_lock = self.active_id.lock().await;
            let mut next = lock.clone();
            next.remove(pos);
            self.save_profiles_locked(&next)?;
            *lock = next;

            let yaml_path = self.profile_yaml_path(id);
            let _ = fs::remove_file(&yaml_path);
            let bak_path = yaml_path.with_file_name(format!("{}.yaml.bak", id));
            let _ = fs::remove_file(&bak_path);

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
        let mut batch = WriteBatch::default();
        self.stage_profiles(&mut batch, &list, contents)?;
        batch.commit()?;
        if selected_profile(&list, active.as_deref()).is_none() || active.is_none() {
            *active = list.first().map(|p| p.id.clone());
        }
        *lock = list;
        Ok(())
    }

    pub(crate) fn stage_profiles(
        &self,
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
            batch.add(&self.profile_yaml_path(&item.id), yaml.as_bytes(), true)?;
        }
        batch.add(&self.profiles_file, &serde_json::to_vec_pretty(list)?, true)
    }

    fn save_profile_pair(&self, list: &[ProfileItem], id: &str, yaml: &str) -> Result<()> {
        validate_yaml(yaml)?;
        let mut batch = WriteBatch::default();
        batch.add(&self.profile_yaml_path(id), yaml.as_bytes(), true)?;
        batch.add(&self.profiles_file, &serde_json::to_vec_pretty(list)?, true)?;
        batch.commit()
    }

    async fn fetch_remote_subscription(
        &self,
        url_str: &str,
        opts: &ProfileFetchOptions,
    ) -> Result<(String, SubscriptionMetadata)> {
        let initial_url = Url::parse(url_str).context("Invalid subscription URL")?;
        validate_subscription_url(&initial_url)?;

        let timeout = Duration::from_secs(
            opts.timeout_secs
                .unwrap_or(DEFAULT_SUBSCRIPTION_TIMEOUT_SECONDS)
                .clamp(5, 300),
        );

        let mut builder = Client::builder()
            .timeout(timeout)
            .redirect(reqwest::redirect::Policy::none());
        if opts.update_via_proxy {
            let Some(port) = opts.proxy_port else {
                bail!("Proxy update requested but local proxy port is unavailable");
            };
            let proxy_url = format!("http://127.0.0.1:{}", port);
            let proxy = Proxy::all(&proxy_url).context("Invalid local proxy URL")?;
            builder = builder.proxy(proxy);
        } else {
            builder = builder.no_proxy();
        }
        let client = builder.build().context("Failed to create HTTP client")?;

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

        let mut current_url = initial_url.clone();
        let mut resp = None;
        info!(
            "Fetching remote subscription: {}",
            sanitize_url_for_log(&current_url)
        );

        for hop in 0..=8 {
            let req_client = if opts.update_via_proxy {
                client.clone()
            } else {
                let addrs = resolve_and_validate_external_url(&current_url, true).await?;
                let mut hop_builder = Client::builder()
                    .timeout(timeout)
                    .redirect(reqwest::redirect::Policy::none())
                    .no_proxy();
                if let Some(host) = current_url.host_str() {
                    if host.trim_matches(['[', ']']).parse::<IpAddr>().is_err() {
                        hop_builder = hop_builder.resolve_to_addrs(host, &addrs);
                    }
                }
                hop_builder
                    .build()
                    .context("Failed to create validated HTTP client")?
            };
            let mut headers = HeaderMap::new();
            headers.insert(
                USER_AGENT,
                HeaderValue::from_str(&ua)
                    .unwrap_or_else(|_| HeaderValue::from_static("clash.meta/qzyrium")),
            );
            // Send HWID headers only to the original origin (never leak across cross-origin redirects)
            if opts.send_hwid && current_url.origin() == initial_url.origin() {
                let hwid = compute_hwid_header(url_str, &self.machine_salt);
                if let Ok(v) = HeaderValue::from_str(&hwid) {
                    headers.insert("x-hwid", v);
                }
                headers.insert("x-device-os", HeaderValue::from_static(device_os));
            }

            let response = req_client
                .get(current_url.clone())
                .headers(headers)
                .send()
                .await?;
            if response.status().is_redirection() {
                if hop == 8 {
                    bail!("Too many redirects while fetching subscription");
                }
                let Some(loc) = response
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|v| v.to_str().ok())
                else {
                    resp = Some(response);
                    break;
                };
                let next_url = current_url
                    .join(loc)
                    .context("Invalid redirect URL in subscription response")?;
                if initial_url.scheme() == "https" && next_url.scheme() == "http" {
                    bail!("Refused insecure HTTPS to HTTP redirect");
                }
                validate_subscription_url(&next_url)?;
                current_url = next_url;
                continue;
            }
            resp = Some(response);
            break;
        }

        let mut resp = resp.context("Missing HTTP response")?;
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
        if let Some(cl) = resp.content_length() {
            if cl as usize > MAX_SUBSCRIPTION_BYTES {
                bail!("Subscription response exceeds 15 MiB limit");
            }
        }
        let mut buf = Vec::with_capacity(
            resp.content_length()
                .map(|n| (n as usize).min(MAX_SUBSCRIPTION_BYTES))
                .unwrap_or(64 * 1024),
        );
        while let Some(chunk) = resp.chunk().await? {
            if buf.len().saturating_add(chunk.len()) > MAX_SUBSCRIPTION_BYTES {
                bail!("Subscription response exceeds 15 MiB limit");
            }
            buf.extend_from_slice(&chunk);
        }
        let raw_text = String::from_utf8(buf).context("Subscription body is not valid UTF-8")?;

        let converted = convert_subscription(&raw_text)
            .with_context(|| "Failed to parse and convert subscription content")?;

        Ok((converted, metadata))
    }

    fn save_profiles_locked(&self, list: &[ProfileItem]) -> Result<()> {
        let serialized = serde_json::to_string_pretty(list)?;
        write_atomic(&self.profiles_file, serialized.as_bytes(), true)?;
        Ok(())
    }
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
    let generated = format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    let _ = write_atomic(&seed_path, generated.as_bytes(), false);
    generated
}

pub(crate) fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            let is_cgnat = a == 100 && (64..=127).contains(&b);
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
                || is_cgnat
        }
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_blocked_ip(IpAddr::V4(mapped));
            }
            let segs = v6.segments();
            // IPv4-compatible IPv6 (::a.b.c.d)
            if segs[0..6] == [0, 0, 0, 0, 0, 0] && (segs[6] != 0 || segs[7] > 1) {
                let v4 = std::net::Ipv4Addr::new(
                    (segs[6] >> 8) as u8,
                    (segs[6] & 0xff) as u8,
                    (segs[7] >> 8) as u8,
                    (segs[7] & 0xff) as u8,
                );
                return is_blocked_ip(IpAddr::V4(v4));
            }
            let seg0 = segs[0];
            let is_link_local = (seg0 & 0xffc0) == 0xfe80;
            let is_ula = (seg0 & 0xfe00) == 0xfc00;
            v6.is_loopback() || v6.is_unspecified() || v6.is_multicast() || is_link_local || is_ula
        }
    }
}

pub(crate) fn validate_external_url(url: &Url, allow_http: bool) -> Result<()> {
    let scheme_ok = if allow_http {
        matches!(url.scheme(), "http" | "https")
    } else {
        url.scheme() == "https"
    };
    if !scheme_ok {
        bail!(
            "URL must use {}",
            if allow_http { "http or https" } else { "https" }
        );
    }
    let Some(host) = url.host_str() else {
        bail!("URL is missing hostname");
    };
    let h = host.trim_end_matches('.').to_ascii_lowercase();
    if h.is_empty()
        || h == "localhost"
        || h.ends_with(".localhost")
        || h.ends_with(".local")
        || h == "ip6-localhost"
        || h == "ip6-loopback"
    {
        bail!("Localhost URLs are blocked");
    }
    if let Ok(ip) = h.trim_matches(['[', ']']).parse::<IpAddr>() {
        if is_blocked_ip(ip) {
            bail!("Loopback, private, or link-local IP URLs are blocked");
        }
    }
    Ok(())
}

pub(crate) async fn resolve_and_validate_external_url(
    url: &Url,
    allow_http: bool,
) -> Result<Vec<std::net::SocketAddr>> {
    validate_external_url(url, allow_http)?;
    let host = url.host_str().context("URL is missing hostname")?;
    let port = url.port_or_known_default().unwrap_or(443);
    if let Ok(ip) = host.trim_matches(['[', ']']).parse::<IpAddr>() {
        if is_blocked_ip(ip) {
            bail!("Loopback, private, or link-local IP URLs are blocked");
        }
        return Ok(vec![std::net::SocketAddr::new(ip, port)]);
    }
    let clean_host = host.trim_end_matches('.');
    let resolved: Vec<std::net::SocketAddr> = tokio::net::lookup_host((clean_host, port))
        .await
        .with_context(|| format!("DNS lookup failed for {}", clean_host))?
        .collect();
    if resolved.is_empty() {
        bail!("DNS lookup returned no addresses for {}", clean_host);
    }
    for addr in &resolved {
        if is_blocked_ip(addr.ip()) {
            bail!(
                "Resolved IP {} for {} is blocked (loopback/private/link-local)",
                addr.ip(),
                clean_host
            );
        }
    }
    Ok(resolved)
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

fn validate_profile_ids(list: &[ProfileItem]) -> Result<()> {
    let mut ids = HashSet::new();
    for p in list {
        ensure_safe_identifier(&p.id)?;
        if !ids.insert(p.id.to_ascii_lowercase()) {
            bail!("Duplicate profile id");
        }
    }
    Ok(())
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
