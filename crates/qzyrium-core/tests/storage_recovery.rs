use qzyrium_core::{
    backup::{export_backup_json, import_backup_json},
    ActiveConfigBuilder, AddProfileDto, ProfileManager, SettingService,
};
use serde_json::{json, Value};
use std::fs;
use tempfile::tempdir;

async fn add_local(profiles: &ProfileManager) -> String {
    profiles
        .add_profile(AddProfileDto {
            profile_type: "local".into(),
            ..Default::default()
        })
        .await
        .unwrap()
        .id
}

#[tokio::test]
async fn nonempty_invalid_json_recovers_previous_settings_and_profiles() {
    let dir = tempdir().unwrap();
    let settings = SettingService::new(dir.path());
    let profiles = ProfileManager::new(dir.path());
    let previous = settings
        .update_value(json!({"general":{"language":"en"}}))
        .await
        .unwrap();
    settings
        .update_value(json!({"general":{"language":"ru"}}))
        .await
        .unwrap();
    let id = add_local(&profiles).await;
    add_local(&profiles).await;
    fs::write(settings.config_path(), "{").unwrap();
    fs::write(dir.path().join("profiles.json"), "not-json").unwrap();
    let restored = SettingService::new(dir.path());
    assert_eq!(restored.get_value().await, previous);
    restored
        .update_value(json!({"general":{"language":"ru"}}))
        .await
        .unwrap();
    let backup: Value =
        serde_json::from_slice(&fs::read(dir.path().join("settings.json.bak")).unwrap()).unwrap();
    assert_eq!(backup, previous);
    let list = ProfileManager::new(dir.path()).get_profiles().await;
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].id, id);
}

#[tokio::test]
async fn failed_writes_do_not_update_live_state() {
    let dir = tempdir().unwrap();
    let settings = SettingService::new(dir.path());
    let old = settings.get_value().await;
    fs::create_dir(settings.config_path()).unwrap();
    assert!(settings
        .update_value(json!({"general":{"language":"de"}}))
        .await
        .is_err());
    assert!(settings
        .replace_all(json!({"general":{"language":"de"}}))
        .await
        .is_err());
    assert_eq!(settings.get_value().await, old);
    let profiles = ProfileManager::new(dir.path());
    let id = add_local(&profiles).await;
    let mut profile = profiles.get_active_profile().await.unwrap();
    let old_name = profile.name.clone();
    fs::create_dir(dir.path().join("profiles.json.bak")).unwrap();
    profile.name = "unsaved".into();
    assert!(profiles.update_profile_item(profile).await.is_err());
    assert!(profiles.delete_profile(&id).await.is_err());
    assert_eq!(profiles.get_active_profile().await.unwrap().name, old_name);
    assert!(profiles.profile_yaml_path(&id).is_file());
}

#[tokio::test]
async fn broken_active_profile_never_falls_back_to_direct() {
    let dir = tempdir().unwrap();
    let profiles = ProfileManager::new(dir.path());
    let settings = SettingService::new(dir.path());
    assert!(profiles.get_active_profile_content().await.is_err());
    let id = add_local(&profiles).await;
    let original = profiles.get_active_profile_content().await.unwrap();
    assert!(profiles.save_profile_content(&id, "  ").await.is_err());
    assert_eq!(
        profiles.get_active_profile_content().await.unwrap(),
        original
    );
    fs::remove_file(profiles.profile_yaml_path(&id)).unwrap();
    assert!(profiles.get_active_profile_content().await.is_err());
    assert!(
        export_backup_json(&settings, &profiles, dir.path(), "0.1.0")
            .await
            .is_err()
    );
    fs::write(profiles.profile_yaml_path(&id), "  ").unwrap();
    assert!(profiles.get_active_profile_content().await.is_err());
    assert!(ActiveConfigBuilder::new(7890, 9090, None, false)
        .render("")
        .is_err());
    profiles.save_profile_content(&id, &original).await.unwrap();
    assert_eq!(
        profiles.get_active_profile_content().await.unwrap(),
        original
    );
}

#[tokio::test]
async fn restore_validates_before_replacing_and_resets_stale_active_id() {
    let dir = tempdir().unwrap();
    let profiles = ProfileManager::new(dir.path());
    let settings = SettingService::new(dir.path());
    let id = add_local(&profiles).await;
    let old = settings.get_value().await;
    let json = export_backup_json(&settings, &profiles, dir.path(), "0.1.0")
        .await
        .unwrap();
    let mut archive: Value = serde_json::from_str(&json).unwrap();
    archive["settings"]["general"]["language"] = json!("de");
    for (field, invalid) in [
        ("profileContents", json!({})),
        ("themes", json!([{"id":"bad","name":"","tokens":{}}])),
    ] {
        let mut bad = archive.clone();
        bad[field] = invalid;
        assert!(
            import_backup_json(&bad.to_string(), &settings, &profiles, dir.path())
                .await
                .is_err()
        );
        assert_eq!(settings.get_value().await, old);
        assert!(!settings.config_path().exists());
    }
    profiles.set_active_profile_id(Some("old".into())).await;
    archive["settings"]["activeProfileId"] = Value::Null;
    let restored = import_backup_json(&archive.to_string(), &settings, &profiles, dir.path())
        .await
        .unwrap();
    assert_eq!(restored.settings["activeProfileId"], id);
    assert_eq!(profiles.get_active_profile_id().await, Some(id));
}
