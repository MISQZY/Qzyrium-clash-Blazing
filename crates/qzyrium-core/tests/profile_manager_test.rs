use qzyrium_core::{AddProfileDto, ProfileManager};
use tempfile::tempdir;

#[tokio::test]
async fn test_profile_manager_lifecycle() {
    let tmp = tempdir().expect("create tempdir");
    let mgr = ProfileManager::new(tmp.path());

    let dto = AddProfileDto {
        name: Some("My Custom Profile".into()),
        url: None,
        profile_type: "local".into(),
        content: Some("proxies:\n  - name: TestProxy\n    type: ss\n    server: 1.1.1.1\n    port: 8388\n    cipher: aes-128-gcm\n    password: pass\nrules:\n  - MATCH,TestProxy\n".into()),
        ..Default::default()
    };

    let item = mgr.add_profile(dto).await.expect("add profile");
    assert_eq!(item.name, "My Custom Profile");

    let profiles = mgr.get_profiles().await;
    assert_eq!(profiles.len(), 1);

    let content = mgr
        .get_active_profile_content()
        .await
        .expect("read active profile");
    assert!(content.contains("TestProxy"));

    mgr.delete_profile(&item.id).await.expect("delete profile");
    let profiles_after = mgr.get_profiles().await;
    assert_eq!(profiles_after.len(), 0);
}
