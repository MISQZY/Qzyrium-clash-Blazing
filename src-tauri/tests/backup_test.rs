use qzyrium_clash_lib::maintenance::backup::{
    apply_pending_backup, parse_backup, stage_backup_restore, Backup, BackupProfile,
};
use qzyrium_clash_lib::profile::models::ProfileItem;
use serde_json::json;
use std::fs;
use tempfile::tempdir;

fn fresh_backup() -> Backup {
    Backup {
        format: "qzyrium-backup".into(),
        version: 1,
        created_at: chrono::Utc::now().to_rfc3339(),
        settings: json!({
            "general": { "language": "en" },
            "kernel": { "mixedPort": 7890 },
            "sysProxy": { "enable": false },
            "activeProfileId": "sample"
        }),
        profiles: vec![BackupProfile {
            profile: ProfileItem {
                id: "sample".into(),
                name: "Sample".into(),
                profile_type: "local".into(),
                updated_at: 1,
                ..Default::default()
            },
            content: "proxies: []\nrules: []\n".into(),
        }],
        themes: vec![],
    }
}

#[test]
fn backup_validation_accepts_valid_and_rejects_malformed_formats() {
    let backup = fresh_backup();
    let json_str = serde_json::to_string(&backup).unwrap();
    assert_eq!(
        parse_backup(&json_str).unwrap().profiles[0].content,
        backup.profiles[0].content
    );

    let mut empty_profile = fresh_backup();
    empty_profile.profiles[0].content = String::new();
    assert_eq!(
        parse_backup(&serde_json::to_string(&empty_profile).unwrap())
            .unwrap()
            .profiles[0]
            .content,
        "",
        "empty local profiles remain portable"
    );

    // Malformed cases
    let mut bad_version = fresh_backup();
    bad_version.version = 2;
    assert!(parse_backup(&serde_json::to_string(&bad_version).unwrap()).is_err());

    let mut bad_id = fresh_backup();
    bad_id.profiles[0].profile.id = "../settings".into();
    assert!(parse_backup(&serde_json::to_string(&bad_id).unwrap()).is_err());

    let mut reserved_con = fresh_backup();
    reserved_con.profiles[0].profile.id = "CON".into();
    assert!(parse_backup(&serde_json::to_string(&reserved_con).unwrap()).is_err());

    let mut dup_id = fresh_backup();
    let mut p2 = dup_id.profiles[0].clone();
    p2.profile.id = "SAMPLE".into(); // case-insensitive duplicate
    dup_id.profiles.push(p2);
    assert!(parse_backup(&serde_json::to_string(&dup_id).unwrap()).is_err());

    let mut bad_port = fresh_backup();
    bad_port.settings["kernel"]["mixedPort"] = json!(-1);
    assert!(parse_backup(&serde_json::to_string(&bad_port).unwrap()).is_err());

    let mut missing_active = fresh_backup();
    missing_active.settings["activeProfileId"] = json!("missing-profile-id");
    assert!(parse_backup(&serde_json::to_string(&missing_active).unwrap()).is_err());

    let mut bad_yaml = fresh_backup();
    bad_yaml.profiles[0].content = "invalid: [".into();
    assert!(parse_backup(&serde_json::to_string(&bad_yaml).unwrap()).is_err());
}

#[test]
fn stage_and_apply_restore_lifecycle_with_atomicity_and_journal() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let profiles_dir = root.join("profiles");
    fs::create_dir_all(&profiles_dir).unwrap();

    fs::write(root.join("settings.json"), "previous settings").unwrap();
    fs::write(profiles_dir.join("previous.yaml"), "previous profile").unwrap();
    fs::write(profiles_dir.join("keep.txt"), "unrelated").unwrap();

    let backup = fresh_backup();
    stage_backup_restore(root, &backup).unwrap();

    assert_eq!(
        fs::read_to_string(root.join("settings.json")).unwrap(),
        "previous settings",
        "staging leaves running app files untouched"
    );

    assert_eq!(apply_pending_backup(root).unwrap(), true);

    let restored_settings: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(root.join("settings.json")).unwrap()).unwrap();
    assert_eq!(restored_settings["activeProfileId"], "sample");

    assert_eq!(
        fs::read_to_string(profiles_dir.join("sample.yaml")).unwrap(),
        backup.profiles[0].content
    );
    assert!(!profiles_dir.join("previous.yaml").exists());
    assert_eq!(
        fs::read_to_string(profiles_dir.join("keep.txt")).unwrap(),
        "unrelated"
    );

    assert_eq!(
        apply_pending_backup(root).unwrap(),
        false,
        "restore is consumed once"
    );

    // Simulate interrupted journal before commit
    let previous_settings = fs::read_to_string(root.join("settings.json")).unwrap();
    fs::write(root.join("settings.json"), "partially written corrupt data").unwrap();
    let journal_json = json!({
        "committed": false,
        "files": [{ "name": "settings.json", "content": previous_settings }]
    });
    fs::write(root.join("restore-journal.json"), serde_json::to_string(&journal_json).unwrap()).unwrap();

    apply_pending_backup(root).unwrap();
    assert_eq!(
        fs::read_to_string(root.join("settings.json")).unwrap(),
        previous_settings,
        "uncommitted journal rolls back previous data"
    );

    // Simulate journal with unsafe path
    let unsafe_journal = json!({
        "committed": false,
        "files": [{ "name": "../outside.txt", "content": "bad" }]
    });
    fs::write(root.join("restore-journal.json"), serde_json::to_string(&unsafe_journal).unwrap()).unwrap();
    assert!(apply_pending_backup(root).is_err(), "unsafe journal path is rejected");
}
