use qzyrium_clash_lib::sys::process_icon::{get_process_icon, resolve_executable_path, ProcessIconCache};

#[test]
fn test_process_icon_cache_insert_get_clear() {
    let cache = ProcessIconCache::new();
    assert_eq!(cache.get("test.exe"), None);

    cache.insert("test.exe".into(), "data:image/bmp;base64,AAA".into());
    assert_eq!(cache.get("test.exe"), Some("data:image/bmp;base64,AAA".into()));

    cache.clear();
    assert_eq!(cache.get("test.exe"), None);
}

#[test]
fn test_process_icon_cache_eviction_limit() {
    let cache = ProcessIconCache::new();
    for i in 0..100 {
        cache.insert(format!("proc_{}.exe", i), format!("icon_{}", i));
    }
    // Latest should always be present
    assert_eq!(cache.get("proc_99.exe"), Some("icon_99".into()));
}

#[test]
fn test_process_icon_unc_and_security_rejections() {
    let cache = ProcessIconCache::new();

    // UNC paths must be rejected without I/O
    assert_eq!(get_process_icon(&cache, r"\\10.0.0.1\share\app.exe"), None);
    assert_eq!(get_process_icon(&cache, "//server/share/app.exe"), None);
    assert_eq!(get_process_icon(&cache, r"\\?\C:\app.exe"), None);

    // Null-bytes / control sequences
    assert_eq!(get_process_icon(&cache, "cmd.exe\0evil"), None);
    assert_eq!(get_process_icon(&cache, "   "), None);
}

#[test]
fn test_resolve_executable_path_known_binaries() {
    #[cfg(windows)]
    {
        // System32 executables
        let cmd = resolve_executable_path("cmd.exe");
        assert!(cmd.is_some(), "Expected cmd.exe to resolve");
        assert!(cmd.unwrap().exists());

        // Self resolution
        let qzy = resolve_executable_path("qzyrium-clash.exe");
        assert!(qzy.is_some());
    }
}

#[test]
fn test_extract_icon_live_binary() {
    #[cfg(windows)]
    {
        let cache = ProcessIconCache::new();
        let icon = get_process_icon(&cache, "cmd.exe");
        assert!(icon.is_some(), "Expected icon data for cmd.exe");
        let data_url = icon.unwrap();
        assert!(data_url.starts_with("data:image/bmp;base64,"));
        assert!(data_url.len() > 100);

        // Second call hits cache
        let cached = get_process_icon(&cache, "cmd.exe");
        assert_eq!(cached, Some(data_url));
    }
}
