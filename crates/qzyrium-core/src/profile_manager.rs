use super::converter::{convert_subscription, parse_metadata, SubscriptionMetadata};
use super::models::{AddProfileDto, ProfileItem};
use anyhow::{bail, Context, Result};
use reqwest::header::USER_AGENT;
use reqwest::Client;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::Mutex;
use tracing::info;

pub struct ProfileManager {
    data_dir: PathBuf,
    profiles_file: PathBuf,
    profiles: Arc<Mutex<Vec<ProfileItem>>>,
    active_id: Arc<Mutex<Option<String>>>,
    client: Client,
}

impl ProfileManager {
    pub fn new(data_dir: &Path) -> Self {
        let profiles_file = data_dir.join("profiles.json");
        let client = Client::builder()
            .timeout(Duration::from_secs(20))
            .build()
            .unwrap_or_default();

        let initial_profiles = if profiles_file.exists() {
            fs::read_to_string(&profiles_file)
                .ok()
                .and_then(|data| serde_json::from_str::<Vec<ProfileItem>>(&data).ok())
                .unwrap_or_default()
        } else {
            Vec::new()
        };

        Self {
            data_dir: data_dir.to_path_buf(),
            profiles_file,
            profiles: Arc::new(Mutex::new(initial_profiles)),
            active_id: Arc::new(Mutex::new(None)),
            client,
        }
    }

    pub async fn get_profiles(&self) -> Vec<ProfileItem> {
        self.profiles.lock().await.clone()
    }

    pub async fn get_profile_by_id(&self, id: &str) -> Option<ProfileItem> {
        self.profiles.lock().await.iter().find(|p| p.id == id).cloned()
    }

    pub async fn get_profile_content(&self, id: &str) -> Result<String> {
        let path = self.profile_yaml_path(id);
        if path.exists() {
            fs::read_to_string(&path)
                .with_context(|| format!("Failed to read profile yaml at {:?}", path))
        } else {
            Ok(String::new())
        }
    }

    pub async fn save_profile_content(&self, id: &str, content: &str) -> Result<()> {
        let path = self.profile_yaml_path(id);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&path, content)?;
        Ok(())
    }

    pub async fn get_active_profile_id(&self) -> Option<String> {
        self.active_id.lock().await.clone()
    }

    pub async fn set_active_profile_id(&self, id: Option<String>) {
        *self.active_id.lock().await = id;
    }

    pub async fn get_active_profile_content(&self) -> Result<String> {
        let active_id = self.get_active_profile_id().await;
        let profiles = self.get_profiles().await;

        let target_profile = if let Some(ref id) = active_id {
            profiles.into_iter().find(|p| p.id == *id)
        } else {
            profiles.into_iter().next()
        };

        if let Some(profile) = target_profile {
            let path = self.profile_yaml_path(&profile.id);
            if path.exists() {
                return fs::read_to_string(&path)
                    .with_context(|| format!("Failed to read profile yaml at {:?}", path));
            }
        }

        // Fallback default profile
        Ok("proxies:\n  - name: DIRECT\n    type: direct\nrules:\n  - MATCH,DIRECT\n".to_string())
    }

    pub fn profile_yaml_path(&self, id: &str) -> PathBuf {
        self.data_dir.join("profiles").join(format!("{}.yaml", id))
    }

    pub async fn add_profile(&self, dto: AddProfileDto) -> Result<ProfileItem> {
        let id = uuid_v4_simple();
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs() as i64;
        let profile_dir = self.data_dir.join("profiles");
        fs::create_dir_all(&profile_dir)?;

        let mut user_info = None;
        let final_content = if dto.profile_type == "remote" {
            let url = dto.url.as_ref().context("URL is required for remote profile")?;
            let (content, meta) = self.fetch_remote_subscription(url).await?;
            user_info = meta.user_info;
            content
        } else {
            let raw = dto.content.unwrap_or_default();
            convert_subscription(&raw)?
        };

        let file_path = self.profile_yaml_path(&id);
        fs::write(&file_path, &final_content)
            .with_context(|| format!("Failed to write profile content to {:?}", file_path))?;

        let name = dto.name.unwrap_or_else(|| {
            if let Some(ref u) = dto.url {
                reqwest::Url::parse(u)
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
            extra: user_info,
            home_url: None,
            update_interval: Some(86400),
            send_hwid: Some(false),
            update_via_proxy: Some(false),
            auto_update: Some(true),
        };

        let mut lock = self.profiles.lock().await;
        lock.push(item.clone());
        self.save_profiles_locked(&lock)?;

        let mut active_lock = self.active_id.lock().await;
        if active_lock.is_none() {
            *active_lock = Some(id);
        }

        info!("Profile added successfully: {}", item.name);
        Ok(item)
    }

    pub async fn update_profile(&self, id: &str) -> Result<ProfileItem> {
        let mut lock = self.profiles.lock().await;
        let pos = lock.iter().position(|p| p.id == id).context("Profile not found")?;
        let profile = &mut lock[pos];

        if profile.profile_type != "remote" {
            bail!("Only remote profiles can be updated via URL");
        }

        let url = profile.url.as_ref().context("Profile URL is missing")?;
        let (content, meta) = self.fetch_remote_subscription(url).await?;

        let file_path = self.profile_yaml_path(id);
        fs::write(&file_path, &content)?;

        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs() as i64;
        profile.updated_at = now;
        if meta.user_info.is_some() {
            profile.extra = meta.user_info;
        }

        let updated_item = profile.clone();
        self.save_profiles_locked(&lock)?;

        info!("Profile updated successfully: {}", updated_item.name);
        Ok(updated_item)
    }

    pub async fn update_profile_item(&self, updated: ProfileItem) -> Result<ProfileItem> {
        let mut lock = self.profiles.lock().await;
        let profile = lock
            .iter_mut()
            .find(|p| p.id == updated.id)
            .ok_or_else(|| anyhow::anyhow!("Profile not found: {}", updated.id))?;
        *profile = updated.clone();
        self.save_profiles_locked(&lock)?;
        Ok(updated)
    }

    pub async fn delete_profile(&self, id: &str) -> Result<()> {
        let mut lock = self.profiles.lock().await;
        if let Some(pos) = lock.iter().position(|p| p.id == id) {
            lock.remove(pos);
            self.save_profiles_locked(&lock)?;

            let yaml_path = self.profile_yaml_path(id);
            let _ = fs::remove_file(yaml_path);

            let mut active_lock = self.active_id.lock().await;
            if active_lock.as_deref() == Some(id) {
                *active_lock = lock.first().map(|p| p.id.clone());
            }
        }
        Ok(())
    }

    async fn fetch_remote_subscription(&self, url: &str) -> Result<(String, SubscriptionMetadata)> {
        info!("Fetching remote subscription: {}", url);
        let resp = self
            .client
            .get(url)
            .header(USER_AGENT, "ClashMeta/1.18.0 Qzyrium/0.4.0")
            .send()
            .await?
            .error_for_status()?;

        let headers = resp.headers().clone();
        let metadata = parse_metadata(&headers);
        let raw_text = resp.text().await?;

        let converted = convert_subscription(&raw_text)
            .with_context(|| "Failed to parse and convert subscription content")?;

        Ok((converted, metadata))
    }

    fn save_profiles_locked(&self, list: &[ProfileItem]) -> Result<()> {
        if let Some(parent) = self.profiles_file.parent() {
            fs::create_dir_all(parent)?;
        }
        let serialized = serde_json::to_string_pretty(list)?;
        fs::write(&self.profiles_file, serialized)?;
        Ok(())
    }
}

fn uuid_v4_simple() -> String {
    use std::time::SystemTime;
    let nanos = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("{:016x}{:016x}", nanos, std::process::id())
}
