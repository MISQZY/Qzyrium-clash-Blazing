use qzyrium_clash_lib::sys::linux_proxy::{
    apply_linux_startup, gnome_entries, kde_entries, to_gvariant_string, LinuxBackend,
    LinuxProxySettings, LinuxProxySnapshot, LinuxSnapshotEntry,
};

#[test]
fn test_gvariant_string_escaping() {
    assert_eq!(to_gvariant_string("localhost"), "'localhost'");
    assert_eq!(to_gvariant_string("test'quote"), "'test\\'quote'");
    assert_eq!(to_gvariant_string(r"back\slash"), r"'back\\slash'");
}

#[test]
fn test_entries_contract() {
    let gnome = gnome_entries();
    assert_eq!(gnome.len(), 9);
    assert_eq!(gnome[0], ("org.gnome.system.proxy.http", "host"));
    assert_eq!(gnome[8], ("org.gnome.system.proxy", "mode"));

    let kde = kde_entries();
    assert_eq!(kde.len(), 6);
    assert_eq!(kde[0], "httpProxy");
    assert_eq!(kde[5], "ProxyType");
}

#[test]
fn test_linux_proxy_snapshot_serialization_roundtrip() {
    let temp_dir = tempfile::tempdir().unwrap();
    let recovery_path = temp_dir.path().join("linux-proxy-recovery.json");

    let snapshot = LinuxProxySnapshot {
        version: 1,
        backend: LinuxBackend::Gnome,
        binary: "gsettings".to_string(),
        values: vec![
            LinuxSnapshotEntry {
                schema: "org.gnome.system.proxy".into(),
                key: "mode".into(),
                value: Some("'none'".into()),
            },
            LinuxSnapshotEntry {
                schema: "org.gnome.system.proxy.http".into(),
                key: "host".into(),
                value: Some("''".into()),
            },
        ],
    };

    LinuxProxySettings::write_snapshot(&recovery_path, &snapshot).unwrap();
    assert!(recovery_path.exists());

    let restored = LinuxProxySettings::read_snapshot(&recovery_path).unwrap();
    assert!(restored.is_some());
    let restored = restored.unwrap();
    assert_eq!(restored.version, 1);
    assert_eq!(restored.backend, LinuxBackend::Gnome);
    assert_eq!(restored.binary, "gsettings");
    assert_eq!(restored.values.len(), 2);
    assert_eq!(restored.values[0].key, "mode");
    assert_eq!(restored.values[0].value, Some("'none'".into()));
}

#[test]
fn test_linux_startup_desktop_entry_creation_and_removal() {
    let temp_dir = tempfile::tempdir().unwrap();
    let old_home = std::env::var("HOME").ok();
    std::env::set_var("HOME", temp_dir.path().to_string_lossy().to_string());

    let desktop_file = temp_dir.path().join(".config").join("autostart").join("qzyrium-clash.desktop");

    // Enable
    apply_linux_startup(true).unwrap();
    assert!(desktop_file.exists());
    let content = std::fs::read_to_string(&desktop_file).unwrap();
    assert!(content.contains("[Desktop Entry]"));
    assert!(content.contains("Name=Qzyrium Clash"));
    assert!(content.contains("--silent"));

    // Disable
    apply_linux_startup(false).unwrap();
    assert!(!desktop_file.exists());

    if let Some(h) = old_home {
        std::env::set_var("HOME", h);
    }
}

#[test]
fn reading_inactive_proxy_status_does_not_capture_or_create_recovery_state() {
    let dir = tempfile::tempdir().unwrap();
    let recovery = dir.path().join("proxy.json");
    let service = qzyrium_clash_lib::sys::linux_proxy::LinuxProxySettings::new(recovery.clone());
    assert!(!service.get_status().unwrap());
    assert!(!recovery.exists());
}
