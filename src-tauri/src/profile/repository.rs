use crate::profile::models::{AddProfileDto, CustomRuleItem, ProfileInfoPatch, ProfileItem};
use crate::profile::subscription::{DownloadOptions, SubscriptionResolver};
use crate::profile::subscription_converter::convert_subscription;
use crate::profile::subscription_metadata::SubscriptionMetadata;
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, fs, path::{Path, PathBuf}, sync::Arc};
use tokio::sync::{Mutex, OwnedMutexGuard};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct ProfilesMetadata {
    pub active_id: Option<String>,
    pub items: Vec<ProfileItem>,
}

pub struct SubscriptionRuntime {
    pub settings: Arc<crate::settings::SettingService>,
    pub process: Arc<crate::core::MihomoProcessManager>,
    pub api: Arc<Mutex<crate::core::MihomoApiClient>>,
    pub bundled_binary: PathBuf,
    pub data_dir: PathBuf,
}

pub struct ProfileRepository {
    storage_dir: PathBuf,
    load_error: Option<String>,
    metadata: Arc<Mutex<ProfilesMetadata>>,
    subscription_resolver: SubscriptionResolver,
    runtime: Option<SubscriptionRuntime>,
    operations: std::sync::Mutex<HashMap<String, Arc<Mutex<()>>>>,
}

impl ProfileRepository {
    pub fn new(storage_dir: PathBuf) -> Self {
        let loaded = load_metadata(&storage_dir.join("profiles.json"));
        let (metadata, load_error) = match loaded {
            Ok(metadata) => (metadata, None),
            Err(error) => (ProfilesMetadata::default(), Some(format!("Cannot load profiles metadata: {error:#}"))),
        };
        let data_dir = if storage_dir.file_name().is_some_and(|name| name == "profiles") {
            storage_dir.parent().unwrap_or(&storage_dir).to_path_buf()
        } else { storage_dir.clone() };
        Self { storage_dir, load_error, metadata: Arc::new(Mutex::new(metadata)),
            subscription_resolver: SubscriptionResolver::new(None).with_data_dir(data_dir),
            runtime: None, operations: std::sync::Mutex::new(HashMap::new()) }
    }

    pub fn with_runtime(mut self, runtime: SubscriptionRuntime) -> Self { self.runtime = Some(runtime); self }

    fn operation(&self, id: &str) -> Arc<Mutex<()>> {
        self.operations.lock().unwrap().entry(id.into()).or_insert_with(|| Arc::new(Mutex::new(()))).clone()
    }

    pub async fn profile_guard(&self, id: &str) -> Result<OwnedMutexGuard<()>> {
        validate_id(id)?;
        Ok(self.operation(id).lock_owned().await)
    }

    pub fn check_storage(&self) -> Result<()> {
        if let Some(error) = &self.load_error { bail!("{}", error); }
        Ok(())
    }

    async fn save_metadata(&self, metadata: &ProfilesMetadata) -> Result<()> {
        self.check_storage()?;
        let path = self.storage_dir.join("profiles.json");
        let metadata = metadata.clone();
        tokio::task::spawn_blocking(move || atomic_write(&path, &serde_json::to_vec_pretty(&metadata)?)).await?
    }

    pub async fn get_list(&self) -> Vec<ProfileItem> { self.metadata.lock().await.items.clone() }
    pub async fn get_active(&self) -> Option<ProfileItem> {
        let metadata = self.metadata.lock().await;
        metadata.items.iter().find(|profile| Some(&profile.id) == metadata.active_id.as_ref()).cloned()
    }

    pub async fn set_active(&self, id: &str) -> Result<()> {
        let mut metadata = self.metadata.lock().await;
        if !metadata.items.iter().any(|profile| profile.id == id) { bail!("Profile not found"); }
        let mut next = metadata.clone(); next.active_id = Some(id.into());
        self.save_metadata(&next).await?; *metadata = next; Ok(())
    }

    async fn download_options(&self, custom_ua: Option<String>, via_proxy: bool, send_hwid: bool) -> Result<DownloadOptions> {
        let mut options = DownloadOptions { user_agent: custom_ua, send_hwid, ..Default::default() };
        if let Some(runtime) = &self.runtime {
            let settings = runtime.settings.get_value().await;
            if options.user_agent.is_none() { options.user_agent = settings["general"]["userAgent"].as_str().map(str::to_string); }
            let (_, controller, secret, _) = crate::settings::SettingService::extract_ports(&settings);
            options.controller = Some((controller, secret));
            if via_proxy {
                if runtime.process.get_state().await != crate::core::CoreState::Running { bail!("Start the VPN core before updating a subscription through proxy"); }
                let client = runtime.api.lock().await.clone();
                let config = client.get_configs().await.map_err(|_| anyhow::anyhow!("Cannot determine running core proxy port"))?;
                let port = config["mixed-port"].as_u64().filter(|port| (1..=65535).contains(port)).context("Invalid running core proxy port")?;
                options.proxy_port = Some(port as u16);
            }
        } else if via_proxy { bail!("Start the VPN core before updating a subscription through proxy"); }
        Ok(options)
    }

    async fn prepare(&self, id: &str, content: &str) -> Result<(String, Vec<CustomRuleItem>)> {
        let content = convert_subscription(content)?;
        let rules = self.get_custom_rules(id).await?;
        let checked = if let Some(runtime) = &self.runtime {
            let settings = runtime.settings.get_value().await;
            let binary = crate::core::resources::resolve_installed_core(&runtime.data_dir,
                settings["kernel"]["channel"].as_str().unwrap_or("stable"), &runtime.bundled_binary);
            let builder = crate::core::ActiveConfigBuilder::from_settings(settings);
            crate::core::rule_validation::validate_rules(&builder, &content, rules, &binary, &runtime.data_dir).await?
        } else { rules };
        Ok((content, checked))
    }

    // Keep metadata and memory unchanged if any part of a profile save fails.
    async fn commit_content(&self, metadata: &ProfilesMetadata, id: &str, content: &str, rules: &[CustomRuleItem]) -> Result<()> {
        self.check_storage()?;
        let storage = self.storage_dir.clone();
        let metadata = metadata.clone();
        let id = id.to_string();
        let content = content.to_string();
        let rules = rules.to_vec();
        tokio::task::spawn_blocking(move || {
            let raw_path = storage.join(format!("{id}.yaml"));
            let rules_path = storage.join(format!("{id}.rules.json"));
            let previous_raw = optional_bytes(&raw_path)?;
            let previous_rules = optional_bytes(&rules_path)?;
            let result = (|| -> Result<()> {
                atomic_write(&raw_path, content.as_bytes())?;
                atomic_write(&rules_path, &serde_json::to_vec_pretty(&rules)?)?;
                atomic_write(&storage.join("profiles.json"), &serde_json::to_vec_pretty(&metadata)?)
            })();
            if let Err(error) = result {
                restore_file(&raw_path, previous_raw.as_deref()).context("Failed to roll back profile content")?;
                restore_file(&rules_path, previous_rules.as_deref()).context("Failed to roll back profile rules")?;
                return Err(error);
            }
            Ok(())
        }).await?
    }

    pub async fn add(&self, dto: AddProfileDto) -> Result<ProfileItem> {
        self.check_storage()?;
        if !["local", "remote"].contains(&dto.profile_type.as_str()) { bail!("Invalid profile type"); }
        let id = uuid::Uuid::new_v4().to_string();
        let now = chrono::Utc::now().timestamp_millis();
        let manual_name = dto.name.as_deref().map(str::trim).filter(|name| !name.is_empty());
        let mut details = SubscriptionMetadata::default();
        let mut send_hwid = dto.send_hwid;
        let url = dto.url.as_deref().map(str::trim).filter(|url| !url.is_empty()).map(str::to_string);
        let content = if dto.profile_type == "remote" {
            let options = self.download_options(None, dto.update_via_proxy.unwrap_or(false), dto.send_hwid.unwrap_or(false)).await?;
            let downloaded = self.subscription_resolver.download(url.as_deref().context("Remote profile URL is required")?, options).await?;
            if let Some(status) = &downloaded.metadata.device_status { bail!("Subscription device status: {}",status); }
            if downloaded.send_hwid { send_hwid = Some(true); }
            details = downloaded.metadata; downloaded.content
        } else { dto.content.filter(|content| !content.trim().is_empty()).unwrap_or_else(|| "proxies: []\nrules: [\"MATCH,DIRECT\"]\n".into()) };
        let (content,rules) = self.prepare(&id, &content).await?;
        let item = ProfileItem {
            id: id.clone(), name: manual_name.map(str::to_string).or(details.provider_name.clone()).unwrap_or_else(|| "Untitled".into()),
            name_source: Some(if manual_name.is_some(){"manual"}else if details.provider_name.is_some(){"subscription"}else{"fallback"}.into()),
            profile_type: dto.profile_type.clone(), url, updated_at: now,
            last_fetched_at: (dto.profile_type=="remote").then_some(now),
            extra: details.user_info, server_interval: details.server_interval, profile_logo: details.profile_logo,
            announce: details.announce, support_url: details.support_url,
            send_hwid, update_via_proxy: dto.update_via_proxy, ..Default::default()
        };
        let mut metadata = self.metadata.lock().await;
        let mut next = metadata.clone(); next.items.push(item.clone());
        if next.active_id.is_none() { next.active_id = Some(id.clone()); }
        self.commit_content(&next, &id, &content, &rules).await?; *metadata = next;
        Ok(item)
    }

    pub async fn delete(&self, id: &str) -> Result<()> {
        let _operation = self.profile_guard(id).await?;
        let mut metadata = self.metadata.lock().await;
        let mut next = metadata.clone(); next.items.retain(|profile| profile.id != id);
        if next.active_id.as_deref()==Some(id) { next.active_id = next.items.first().map(|profile|profile.id.clone()); }
        self.save_metadata(&next).await?; *metadata = next;
        let _ = tokio::fs::remove_file(self.storage_dir.join(format!("{}.yaml",id))).await;
        let _ = tokio::fs::remove_file(self.storage_dir.join(format!("{}.rules.json",id))).await;
        self.operations.lock().unwrap().remove(id);
        Ok(())
    }

    pub async fn update(&self, id: &str) -> Result<bool> {
        validate_id(id)?;
        let Ok(_operation) = self.operation(id).try_lock_owned() else { return Ok(false); };
        let profile = self.metadata.lock().await.items.iter().find(|profile| profile.id==id).cloned().context("Profile not found")?;
        if profile.profile_type != "remote" { return Ok(false); }
        let options = self.download_options(profile.custom_ua.clone(), profile.update_via_proxy.unwrap_or(false), profile.send_hwid.unwrap_or(false)).await?;
        let downloaded = self.subscription_resolver.download(profile.url.as_deref().context("Profile URL is missing")?, options).await?;
        if let Some(status) = &downloaded.metadata.device_status {
            let mut metadata = self.metadata.lock().await; let mut next = metadata.clone();
            if let Some(item) = next.items.iter_mut().find(|item|item.id==id) {
                item.device_status = Some(status.clone());
                if downloaded.send_hwid { item.send_hwid=Some(true); }
                if downloaded.metadata.support_url.is_some() { item.support_url=downloaded.metadata.support_url; }
                if downloaded.metadata.announce.is_some() { item.announce=downloaded.metadata.announce; }
                self.save_metadata(&next).await?; *metadata=next;
            }
            bail!("Subscription device status: {}", status);
        }
        let (content,rules) = self.prepare(id,&downloaded.content).await?;
        let changed = self.get_raw_config(id).await?.as_deref()!=Some(content.as_str());
        let mut metadata = self.metadata.lock().await; let mut next=metadata.clone();
        let Some(item)=next.items.iter_mut().find(|item|item.id==id) else { return Ok(false); };
        if item.url!=profile.url { bail!("Subscription URL changed during update"); }
        let now=chrono::Utc::now().timestamp_millis();
        item.last_fetched_at=Some(now); if changed { item.updated_at=now; }
        if downloaded.metadata.user_info.is_some(){item.extra=downloaded.metadata.user_info;}
        item.profile_logo=downloaded.metadata.profile_logo; item.announce=downloaded.metadata.announce;
        item.support_url=downloaded.metadata.support_url; item.server_interval=downloaded.metadata.server_interval;
        item.device_status=None; if downloaded.send_hwid {item.send_hwid=Some(true);}
        if item.name_source.as_deref().is_some_and(|source|source!="manual") {
            if let Some(name)=downloaded.metadata.provider_name {item.name=name;item.name_source=Some("subscription".into());}
        }
        self.commit_content(&next,id,&content,&rules).await?; *metadata=next;
        Ok(changed)
    }

    pub async fn update_info(&self, id: &str, patch: ProfileInfoPatch) -> Result<ProfileItem> {
        let _operation = self.profile_guard(id).await?;
        let mut metadata=self.metadata.lock().await; let mut next=metadata.clone();
        let item=next.items.iter_mut().find(|profile|profile.id==id).context("Profile not found")?;
        if let Some(name)=patch.name {if name.trim().is_empty(){bail!("Profile name cannot be empty");}item.name=name.trim().into();item.name_source=Some("manual".into());}
        if let Some(url)=patch.url {let parsed=reqwest::Url::parse(url.trim()).map_err(|_|anyhow::anyhow!("Invalid subscription URL"))?;self.subscription_resolver.validate_url(&parsed)?;item.url=Some(url.trim().into());}
        if let Some(interval)=patch.update_interval {if interval.is_some_and(|value|!(1..=43200).contains(&value)){bail!("Invalid profile update interval");}item.update_interval=interval;}
        if let Some(home)=patch.home_url {item.home_url=Some(home);}
        if let Some(hwid)=patch.send_hwid {item.send_hwid=Some(hwid);}
        if let Some(proxy)=patch.update_via_proxy {item.update_via_proxy=Some(proxy);}
        if let Some(auto)=patch.auto_update {item.auto_update=Some(auto);}
        if let Some(ua)=patch.custom_ua {let ua=ua.trim();if ua.len()>1024 || reqwest::header::HeaderValue::from_str(ua).is_err(){bail!("Invalid subscription User-Agent");}item.custom_ua=(!ua.is_empty()).then(||ua.into());}
        item.updated_at=chrono::Utc::now().timestamp_millis();
        let updated=item.clone(); self.save_metadata(&next).await?; *metadata=next; Ok(updated)
    }

    pub async fn get_raw_config(&self, id: &str) -> Result<Option<String>> {
        validate_id(id)?;
        let path = self.storage_dir.join(format!("{}.yaml", id));
        match tokio::fs::read_to_string(path).await {
            Ok(content) => Ok(Some(content)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    pub async fn save_raw_config(&self, id: &str, content: &str) -> Result<()> {
        self.check_storage()?;
        validate_id(id)?;
        let path = self.storage_dir.join(format!("{id}.yaml"));
        let content = content.to_string();
        tokio::task::spawn_blocking(move || atomic_write(&path, content.as_bytes())).await?
    }

    /// Caller holds the profile guard across validation and this commit.
    pub async fn save_profile_content(&self, id: &str, content: &str, rules: &[CustomRuleItem]) -> Result<()> {
        validate_id(id)?;
        let metadata = self.metadata.lock().await;
        if !metadata.items.iter().any(|profile| profile.id == id) { bail!("Profile not found"); }
        self.commit_content(&metadata, id, content, rules).await
    }

    pub async fn get_custom_rules(&self, id: &str) -> Result<Vec<CustomRuleItem>> {
        validate_id(id)?;
        let path = self.storage_dir.join(format!("{}.rules.json", id));
        let content = match tokio::fs::read_to_string(path).await {
            Ok(content) => content,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error.into()),
        };
        serde_json::from_str(&content).context("Invalid stored custom rules")
    }

    pub async fn save_custom_rules(&self, id: &str, rules: Vec<CustomRuleItem>) -> Result<()> {
        self.check_storage()?;
        validate_id(id)?;
        let path = self.storage_dir.join(format!("{id}.rules.json"));
        tokio::task::spawn_blocking(move || atomic_write(&path, &serde_json::to_vec_pretty(&rules)?)).await?
    }

}

fn load_metadata(path: &Path) -> Result<ProfilesMetadata> {
    let data = match fs::read_to_string(path) {
        Ok(data) => data,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(ProfilesMetadata::default()),
        Err(error) => return Err(error.into()),
    };
    let mut value: serde_json::Value = serde_json::from_str(&data)?;
    if let Some(items) = value.get_mut("items").and_then(serde_json::Value::as_array_mut) {
        for item in items {
            if item.get("interval").is_none() {
                if let Some(seconds) = item.get("updateInterval").and_then(|value| value.as_u64()) {
                    item["interval"] = serde_json::json!((seconds / 60).clamp(1,43200));
                    item.as_object_mut().context("Invalid profile entry")?.remove("updateInterval");
                }
            }
        }
    }
    let metadata: ProfilesMetadata = serde_json::from_value(value)?;
    let mut ids = std::collections::HashSet::new();
    for item in &metadata.items {
        validate_id(&item.id)?;
        if !ids.insert(&item.id) { bail!("Duplicate profile ID"); }
    }
    if metadata.active_id.as_ref().is_some_and(|id| !ids.contains(id)) { bail!("Active profile is missing from metadata"); }
    Ok(metadata)
}

fn optional_bytes(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::read(path) { Ok(value)=>Ok(Some(value)), Err(error) if error.kind()==std::io::ErrorKind::NotFound=>Ok(None), Err(error)=>Err(error.into()) }
}
fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent)=path.parent(){fs::create_dir_all(parent)?;}
    let temp=path.with_extension(format!("tmp.{}",uuid::Uuid::new_v4()));
    let result=fs::write(&temp,bytes).and_then(|_|fs::rename(&temp,path));
    if result.is_err(){let _=fs::remove_file(&temp);} result.map_err(Into::into)
}
fn restore_file(path: &Path, bytes: Option<&[u8]>) -> Result<()> {
    if let Some(bytes)=bytes {atomic_write(path,bytes)} else {match fs::remove_file(path){Ok(())=>Ok(()),Err(error) if error.kind()==std::io::ErrorKind::NotFound=>Ok(()),Err(error)=>Err(error.into())}}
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

    async fn subscription_server(responses: Vec<(&'static str, &'static str, &'static str)>) -> (String, tokio::task::JoinHandle<()>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url=format!("http://{}/sub",listener.local_addr().unwrap());
        let task=tokio::spawn(async move {
            for (status,headers,body) in responses {
                let (mut socket,_)=listener.accept().await.unwrap();
                let mut request=vec![0;8192];let _=socket.read(&mut request).await.unwrap();
                let response=format!("HTTP/1.1 {}\r\n{}Content-Length: {}\r\nConnection: close\r\n\r\n{}",status,headers,body.len(),body);
                let _=socket.write_all(response.as_bytes()).await;
            }
        });
        (url,task)
    }

    fn test_repository(path: &Path) -> ProfileRepository {
        let mut repo=ProfileRepository::new(path.into());
        repo.subscription_resolver=SubscriptionResolver::new(None).with_data_dir(path.into()).allow_test_loopback();
        repo
    }

    #[tokio::test]
    async fn subscription_failures_preserve_profile_and_metadata_and_device_status_recovers() {
        let dir=tempdir().unwrap();
        let (url,server)=subscription_server(vec![
            ("200 OK","profile-title: Provider\r\nprofile-update-interval: 2\r\nsubscription-userinfo: total=4096; upload=1024\r\n","proxies: []\nrules: [\"MATCH,DIRECT\"]\n"),
            ("503 Unavailable","","<html>error</html>"),
            ("200 OK","","<html>not a configuration</html>"),
            ("429 Too Many Requests","x-hwid-limit: true\r\n","placeholder"),
            ("200 OK","profile-title: Provider Updated\r\n","proxies: []\nrules: [\"MATCH,DIRECT\"]\n"),
        ]).await;
        let repo=test_repository(dir.path());
        let item=repo.add(AddProfileDto{name:None,url:Some(url),profile_type:"remote".into(),content:None,send_hwid:None,update_via_proxy:None}).await.unwrap();
        assert_eq!(item.name,"Provider");assert_eq!(item.server_interval,Some(120));
        let wire=serde_json::to_value(&item).unwrap();assert_eq!(wire["userInfo"]["total"],4096);assert!(wire.get("extra").is_none());
        let before=repo.get_raw_config(&item.id).await.unwrap();
        let fetched=item.last_fetched_at;
        for _ in 0..2 {
            assert!(repo.update(&item.id).await.is_err());
            assert_eq!(repo.get_raw_config(&item.id).await.unwrap(),before);
            assert_eq!(repo.get_list().await[0].last_fetched_at,fetched);
        }
        assert!(repo.update(&item.id).await.is_err());
        assert_eq!(repo.get_list().await[0].device_status.as_deref(),Some("limit"));
        assert_eq!(repo.get_raw_config(&item.id).await.unwrap(),before);
        assert!(!repo.update(&item.id).await.unwrap(),"metadata-only updates do not restart the core");
        let saved=repo.get_list().await.remove(0);
        assert!(saved.device_status.is_none());assert_eq!(saved.name,"Provider Updated");
        assert_eq!(saved.extra.unwrap().total,Some(4096),"missing traffic header preserves previous accounting");
        server.await.unwrap();
    }

    #[tokio::test]
    async fn profile_preferences_and_legacy_metadata_roundtrip() {
        let dir=tempdir().unwrap();
        fs::write(dir.path().join("profiles.json"),r#"{"activeId":"legacy","items":[{"id":"legacy","name":"Old","type":"remote","url":"https://example.com/sub","updatedAt":1,"extra":{"total":1024},"updateInterval":86400}]}"#).unwrap();
        let repo=ProfileRepository::new(dir.path().into());
        let item=repo.get_list().await.remove(0);
        assert_eq!(item.update_interval,Some(1440));assert_eq!(item.extra.unwrap().total,Some(1024));
        let patch=serde_json::from_value(serde_json::json!({"name":"Manual","interval":30,"autoUpdate":false,"customUA":"Test/1.0"})).unwrap();
        let item=repo.update_info("legacy",patch).await.unwrap();
        assert_eq!(item.update_interval,Some(30));assert_eq!(item.auto_update,Some(false));assert_eq!(item.name_source.as_deref(),Some("manual"));
        let patch=serde_json::from_value(serde_json::json!({"interval":null})).unwrap();
        assert!(repo.update_info("legacy",patch).await.unwrap().update_interval.is_none());
        let reloaded=ProfileRepository::new(dir.path().into());
        let item=reloaded.get_list().await.remove(0);assert_eq!(item.custom_ua.as_deref(),Some("Test/1.0"));
        let patch=serde_json::from_value(serde_json::json!({"updateViaProxy":true})).unwrap();
        repo.update_info("legacy",patch).await.unwrap();
        assert!(repo.update("legacy").await.unwrap_err().to_string().contains("Start the VPN core"));
    }

    #[tokio::test]
    async fn editing_profile_rolls_back_yaml_and_rules_when_commit_fails() {
        let dir = tempdir().unwrap();
        let repo = test_repository(dir.path());
        let item = repo.add(AddProfileDto {
            name: Some("Test".into()), profile_type: "local".into(),
            content: Some("proxies: []".into()), url: None, send_hwid: None, update_via_proxy: None,
        }).await.unwrap();
        let before = repo.get_raw_config(&item.id).await.unwrap();
        let rules_before = fs::read(dir.path().join(format!("{}.rules.json", item.id))).unwrap();
        // Fail after both content files have been written.
        fs::remove_file(dir.path().join("profiles.json")).unwrap();
        fs::create_dir(dir.path().join("profiles.json")).unwrap();
        let rules = vec![CustomRuleItem { id: "new".into(), ..Default::default() }];
        assert!(repo.save_profile_content(&item.id, "proxies: []\nrules: []", &rules).await.is_err());
        assert_eq!(repo.get_raw_config(&item.id).await.unwrap(), before);
        assert_eq!(fs::read(dir.path().join(format!("{}.rules.json", item.id))).unwrap(), rules_before);
        fs::remove_dir(dir.path().join("profiles.json")).unwrap();
        repo.save_profile_content(&item.id, "proxies: []\nrules: []", &rules).await.unwrap();
        assert_eq!(repo.get_custom_rules(&item.id).await.unwrap()[0].id, "new");
        assert!(repo.save_profile_content("missing", "proxies: []", &[]).await.is_err());
    }

    #[tokio::test]
    async fn failed_metadata_write_rolls_back_new_files_and_memory() {
        let dir=tempdir().unwrap();
        fs::create_dir(dir.path().join("profiles.json")).unwrap();
        let repo=ProfileRepository::new(dir.path().into());
        let result=repo.add(AddProfileDto{name:Some("Test".into()),url:None,profile_type:"local".into(),content:Some("proxies: []".into()),send_hwid:None,update_via_proxy:None}).await;
        assert!(result.is_err());assert!(repo.get_list().await.is_empty());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(),1,"new config, rules and temporary files rolled back");
    }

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
    async fn corrupt_metadata_is_preserved_and_blocks_writes() {
        let dir = tempdir().unwrap();
        for corrupt in ["{broken", "null", "1", "[]", r#"{"activeId":"missing","items":[]}"#] {
            fs::write(dir.path().join("profiles.json"), corrupt).unwrap();
            let repo = ProfileRepository::new(dir.path().into());
            assert!(repo.check_storage().is_err());
            assert!(repo.save_raw_config("safe", "proxies: []").await.is_err());
            assert!(repo.save_custom_rules("safe", vec![]).await.is_err());
            assert!(repo.add(AddProfileDto { name: None, profile_type: "local".into(), url: None,
                content: None, send_hwid: None, update_via_proxy: None }).await.is_err());
            assert_eq!(fs::read_to_string(dir.path().join("profiles.json")).unwrap(), corrupt);
            assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        }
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

