use crate::profile::models::{AddProfileDto, CustomRuleItem, ProfileInfoPatch, ProfileItem};
use crate::profile::subscription::SubscriptionResolver;
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::Mutex;
use tracing::info;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct ProfilesMetadata {
    pub active_id: Option<String>,
    pub items: Vec<ProfileItem>,
}

pub struct ProfileRepository {
    storage_dir: PathBuf,
    metadata: Arc<Mutex<ProfilesMetadata>>,
    subscription_resolver: SubscriptionResolver,
}

impl ProfileRepository {
    pub fn new(storage_dir: PathBuf) -> Self {
        let meta_file = storage_dir.join("profiles.json");
        let metadata = if meta_file.exists() {
            fs::read_to_string(&meta_file)
                .ok()
                .and_then(|data| serde_json::from_str::<ProfilesMetadata>(&data).ok())
                .unwrap_or_default()
        } else {
            ProfilesMetadata::default()
        };

        Self {
            storage_dir,
            metadata: Arc::new(Mutex::new(metadata)),
            subscription_resolver: SubscriptionResolver::new(None),
        }
    }

    fn save_metadata(&self, meta: &ProfilesMetadata) -> Result<()> {
        fs::create_dir_all(&self.storage_dir)?;
        let meta_file = self.storage_dir.join("profiles.json");
        let json = serde_json::to_string_pretty(meta)?;
        let temp_file = meta_file.with_extension(format!("tmp.{}", uuid::Uuid::new_v4()));
        fs::write(&temp_file, json)?;
        fs::rename(&temp_file, &meta_file)?;
        Ok(())
    }

    pub async fn get_list(&self) -> Vec<ProfileItem> {
        self.metadata.lock().await.items.clone()
    }

    pub async fn get_active(&self) -> Option<ProfileItem> {
        let meta = self.metadata.lock().await;
        let active_id = meta.active_id.as_ref()?;
        meta.items.iter().find(|p| &p.id == active_id).cloned()
    }

    pub async fn set_active(&self, id: &str) -> Result<()> {
        let mut meta = self.metadata.lock().await;
        if !meta.items.iter().any(|p| p.id == id) {
            bail!("Profile {} not found", id);
        }
        meta.active_id = Some(id.to_string());
        self.save_metadata(&meta)?;
        info!("Set active profile to: {}", id);
        Ok(())
    }

    pub async fn add(&self, dto: AddProfileDto) -> Result<ProfileItem> {
        let id = uuid::Uuid::new_v4().to_string();
        let now = chrono::Utc::now().timestamp_millis();
        let name = dto.name.unwrap_or_else(|| "Imported Profile".to_string());

        let (content, userinfo) = if dto.profile_type == "remote" {
            let url = dto.url.clone().context("Remote profile URL is required")?;
            let (body, info) = self.subscription_resolver.fetch(&url).await?;
            (body, info)
        } else {
            (dto.content.unwrap_or_default(), None)
        };

        // Write raw YAML config file
        self.save_raw_config(&id, &content).await?;

        let item = ProfileItem {
            id: id.clone(),
            name,
            profile_type: dto.profile_type,
            url: dto.url,
            updated_at: now,
            extra: userinfo,
            home_url: None,
            update_interval: Some(86400),
            send_hwid: dto.send_hwid,
            update_via_proxy: dto.update_via_proxy,
        };

        let mut meta = self.metadata.lock().await;
        meta.items.push(item.clone());
        if meta.active_id.is_none() {
            meta.active_id = Some(id);
        }
        self.save_metadata(&meta)?;

        Ok(item)
    }

    pub async fn delete(&self, id: &str) -> Result<()> {
        validate_id(id)?;
        let mut meta = self.metadata.lock().await;
        meta.items.retain(|p| p.id != id);
        if meta.active_id.as_deref() == Some(id) {
            meta.active_id = meta.items.first().map(|p| p.id.clone());
        }
        self.save_metadata(&meta)?;

        let config_file = self.storage_dir.join(format!("{}.yaml", id));
        let _ = fs::remove_file(config_file);

        let rules_file = self.storage_dir.join(format!("{}.rules.json", id));
        let _ = fs::remove_file(rules_file);

        info!("Deleted profile {}", id);
        Ok(())
    }

    pub async fn update(&self, id: &str) -> Result<()> {
        let profile = {
            let meta = self.metadata.lock().await;
            meta.items.iter().find(|p| p.id == id).cloned()
        };

        let profile = match profile {
            Some(p) => p,
            None => bail!("Profile {} not found", id),
        };

        if profile.profile_type != "remote" {
            bail!("Only remote profiles can be updated");
        }

        let url = profile.url.context("Profile URL missing")?;
        let (body, userinfo) = self.subscription_resolver.fetch(&url).await?;
        self.save_raw_config(id, &body).await?;

        let mut meta = self.metadata.lock().await;
        if let Some(target) = meta.items.iter_mut().find(|p| p.id == id) {
            target.updated_at = chrono::Utc::now().timestamp_millis();
            if userinfo.is_some() {
                target.extra = userinfo;
            }
        }
        self.save_metadata(&meta)?;
        info!("Updated remote profile {}", id);
        Ok(())
    }

    pub async fn update_info(&self, id: &str, patch: ProfileInfoPatch) -> Result<ProfileItem> {
        let mut meta = self.metadata.lock().await;
        let item = meta.items.iter_mut().find(|p| p.id == id).context("Profile not found")?;

        if let Some(name) = patch.name { item.name = name; }
        if let Some(url) = patch.url { item.url = Some(url); }
        if let Some(interval) = patch.update_interval { item.update_interval = Some(interval); }
        if let Some(home) = patch.home_url { item.home_url = Some(home); }
        if let Some(hwid) = patch.send_hwid { item.send_hwid = Some(hwid); }
        if let Some(proxy) = patch.update_via_proxy { item.update_via_proxy = Some(proxy); }

        let updated = item.clone();
        self.save_metadata(&meta)?;
        Ok(updated)
    }

    pub async fn get_raw_config(&self, id: &str) -> Result<Option<String>> {
        validate_id(id)?;
        let path = self.storage_dir.join(format!("{}.yaml", id));
        if !path.exists() {
            return Ok(None);
        }
        let content = fs::read_to_string(path)?;
        Ok(Some(content))
    }

    pub async fn save_raw_config(&self, id: &str, content: &str) -> Result<()> {
        validate_id(id)?;
        fs::create_dir_all(&self.storage_dir)?;
        let path = self.storage_dir.join(format!("{}.yaml", id));
        let temp_path = path.with_extension(format!("tmp.{}", uuid::Uuid::new_v4()));
        fs::write(&temp_path, content)?;
        fs::rename(&temp_path, &path)?;
        Ok(())
    }

    pub async fn get_custom_rules(&self, id: &str) -> Result<Vec<CustomRuleItem>> {
        validate_id(id)?;
        let path = self.storage_dir.join(format!("{}.rules.json", id));
        if !path.exists() {
            return Ok(Vec::new());
        }
        let content = fs::read_to_string(path)?;
        let rules: Vec<CustomRuleItem> = serde_json::from_str(&content).context("Invalid stored custom rules")?;
        Ok(rules)
    }

    pub async fn save_custom_rules(&self, id: &str, rules: Vec<CustomRuleItem>) -> Result<()> {
        validate_id(id)?;
        fs::create_dir_all(&self.storage_dir)?;
        let path = self.storage_dir.join(format!("{}.rules.json", id));
        let json = serde_json::to_string_pretty(&rules)?;
        let temp = path.with_extension(format!("tmp.{}", uuid::Uuid::new_v4()));
        let result = fs::write(&temp, json).and_then(|_| fs::rename(&temp, &path));
        if result.is_err() { let _ = fs::remove_file(&temp); }
        result.context("Failed to save custom rules")?;
        Ok(())
    }
}

fn validate_id(id: &str) -> Result<()> {
    if id.is_empty() || id.len() > 128 || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
        bail!("Invalid profile ID");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[tokio::test]
    async fn profile_files_cannot_escape_storage_and_corrupt_rules_are_reported() {
        let dir = tempdir().unwrap();
        let storage = dir.path().join("profiles");
        let repo = ProfileRepository::new(storage.clone());
        let outside = dir.path().join("settings.yaml");
        fs::write(&outside, "preserve me").unwrap();
        for id in ["../settings", "..\\settings", "C:\\settings", "", "a/b"] {
            assert!(repo.get_raw_config(id).await.is_err());
            assert!(repo.save_raw_config(id, "overwrite").await.is_err());
            assert!(repo.get_custom_rules(id).await.is_err());
            assert!(repo.save_custom_rules(id, Vec::new()).await.is_err());
            assert!(repo.delete(id).await.is_err());
            assert_eq!(fs::read_to_string(&outside).unwrap(), "preserve me");
        }
        fs::create_dir_all(&storage).unwrap();
        fs::write(storage.join("safe.rules.json"), "invalid JSON").unwrap();
        assert!(repo.get_custom_rules("safe").await.is_err());
        assert_eq!(fs::read_to_string(storage.join("safe.rules.json")).unwrap(), "invalid JSON");
    }

    #[tokio::test]
    async fn test_profile_repository_lifecycle() {
        let dir = tempdir().unwrap();
        let repo = ProfileRepository::new(dir.path().to_path_buf());

        assert!(repo.get_list().await.is_empty());
        assert!(repo.get_active().await.is_none());

        let added = repo.add(AddProfileDto {
            name: Some("Test Profile".to_string()),
            profile_type: "local".to_string(),
            url: None,
            content: Some("mode: rule\nproxies: []".to_string()),
            send_hwid: None,
            update_via_proxy: None,
        }).await.expect("add local profile");

        assert_eq!(added.name, "Test Profile");
        assert_eq!(repo.get_list().await.len(), 1);

        let active = repo.get_active().await.expect("active profile present");
        assert_eq!(active.id, added.id);

        let raw_cfg = repo.get_raw_config(&added.id).await.expect("get raw config");
        assert_eq!(raw_cfg.as_deref(), Some("mode: rule\nproxies: []"));

        // Delete profile
        repo.delete(&added.id).await.expect("delete profile");
        assert!(repo.get_list().await.is_empty());
        assert!(repo.get_active().await.is_none());
    }
}

