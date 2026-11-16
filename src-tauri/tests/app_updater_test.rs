use qzyrium_clash_lib::maintenance::app_updater::*;
use std::cmp::Ordering;
use std::fs;
use tempfile::tempdir;

#[test]
fn version_comparison_and_stability_checks() {
    assert_eq!(compare_versions("0.3.0", "0.4.0"), Ordering::Less);
    assert_eq!(compare_versions("0.4.0", "0.3.0"), Ordering::Greater);
    assert_eq!(compare_versions("0.3.0", "0.3.0"), Ordering::Equal);
    assert_eq!(compare_versions("v0.3.2", "0.3.2"), Ordering::Equal);
    assert_eq!(compare_versions("v0.3.2", "v0.3.1"), Ordering::Greater);
    assert_eq!(compare_versions("1.0.0", "0.9.9"), Ordering::Greater);

    assert!(is_stable_version("0.3.2"));
    assert!(is_stable_version("v1.0.0"));
    assert!(!is_stable_version("0.4.0-beta.1"));
    assert!(!is_stable_version("alpha-3c0d10a"));
    assert!(!is_stable_version("v1.2.3.4"));
}

#[tokio::test]
async fn whats_new_version_tracking_lifecycle() {
    let temp = tempdir().unwrap();
    let data_dir = temp.path();
    let mgr = AppUpdateManager::new();

    // 1. First launch: no app-version.json exists
    let notes = mgr.get_whats_new(data_dir, "0.3.2").await;
    assert!(notes.is_none(), "First launch skips release notes");

    let version_file = data_dir.join("app-version.json");
    assert!(version_file.exists());
    let saved: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&version_file).unwrap()).unwrap();
    assert_eq!(saved["lastSeenVersion"], "0.3.2");

    // 2. Subsequent launch with same version: must return None
    let mgr2 = AppUpdateManager::new();
    let notes_same = mgr2.get_whats_new(data_dir, "0.3.2").await;
    assert!(notes_same.is_none(), "Same version launch returns None");

    // 3. Downgrade launch: must return None
    let mgr3 = AppUpdateManager::new();
    let notes_downgrade = mgr3.get_whats_new(data_dir, "0.3.1").await;
    assert!(notes_downgrade.is_none(), "Downgrade returns None");
}
