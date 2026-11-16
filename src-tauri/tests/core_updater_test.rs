use qzyrium_clash_lib::core::updater::*;
use std::fs;
use tempfile::tempdir;

#[test]
fn channel_names_cannot_escape_core_storage() {
    let temp = tempdir().unwrap();
    for channel in ["", "beta", "../outside", "..\\outside", "C:\\outside", "/outside"] {
        assert!(CoreChannel::parse(channel).is_err());
        assert!(recover_installation(temp.path(), channel, &serde_json::Value::Null).is_err());
    }
    assert_eq!(CoreChannel::parse("stable").unwrap(), CoreChannel::Stable);
    assert_eq!(CoreChannel::parse("alpha").unwrap(), CoreChannel::Alpha);
    assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 0);
}

#[test]
fn asset_matching_across_platforms_and_architectures() {
    let assets = vec![
        GithubReleaseAsset {
            name: "checksums.txt".into(),
            digest: None,
            browser_download_url: "https://example/checksums.txt".into(),
            size: None,
        },
        GithubReleaseAsset {
            name: "version.txt".into(),
            digest: None,
            browser_download_url: "https://example/version.txt".into(),
            size: None,
        },
        GithubReleaseAsset {
            name: "mihomo-windows-386-alpha-3c0d10a.zip".into(),
            digest: None,
            browser_download_url: "https://example/win-386.zip".into(),
            size: None,
        },
        GithubReleaseAsset {
            name: "mihomo-windows-amd64-alpha-3c0d10a.zip".into(),
            digest: None,
            browser_download_url: "https://example/win-amd64.zip".into(),
            size: None,
        },
        GithubReleaseAsset {
            name: "mihomo-windows-amd64-v1-alpha-3c0d10a.zip".into(),
            digest: None,
            browser_download_url: "https://example/win-amd64-v1.zip".into(),
            size: None,
        },
        GithubReleaseAsset {
            name: "mihomo-windows-amd64-v1-go120-alpha-3c0d10a.zip".into(),
            digest: None,
            browser_download_url: "https://example/win-go120.zip".into(),
            size: None,
        },
        GithubReleaseAsset {
            name: "mihomo-windows-arm64-alpha-3c0d10a.zip".into(),
            digest: None,
            browser_download_url: "https://example/win-arm64.zip".into(),
            size: None,
        },
        GithubReleaseAsset {
            name: "mihomo-linux-amd64-v1-alpha-3c0d10a.deb".into(),
            digest: None,
            browser_download_url: "https://example/linux.deb".into(),
            size: None,
        },
        GithubReleaseAsset {
            name: "mihomo-linux-amd64-v1-alpha-3c0d10a.gz".into(),
            digest: None,
            browser_download_url: "https://example/linux-amd64-v1.gz".into(),
            size: None,
        },
        GithubReleaseAsset {
            name: "mihomo-linux-arm64-alpha-3c0d10a.gz".into(),
            digest: None,
            browser_download_url: "https://example/linux-arm64.gz".into(),
            size: None,
        },
        GithubReleaseAsset {
            name: "mihomo-darwin-amd64-v1-alpha-3c0d10a.gz".into(),
            digest: None,
            browser_download_url: "https://example/darwin-amd64-v1.gz".into(),
            size: None,
        },
        GithubReleaseAsset {
            name: "mihomo-darwin-arm64-alpha-3c0d10a.gz".into(),
            digest: None,
            browser_download_url: "https://example/darwin-arm64.gz".into(),
            size: None,
        },
    ];

    // Windows
    assert_eq!(
        match_mihomo_asset(&assets, "win32", "x64").unwrap().name,
        "mihomo-windows-amd64-v1-alpha-3c0d10a.zip"
    );
    assert_eq!(
        match_mihomo_asset(&assets, "win32", "ia32").unwrap().name,
        "mihomo-windows-386-alpha-3c0d10a.zip"
    );
    assert_eq!(
        match_mihomo_asset(&assets, "win32", "arm64").unwrap().name,
        "mihomo-windows-arm64-alpha-3c0d10a.zip"
    );

    // Linux
    assert_eq!(
        match_mihomo_asset(&assets, "linux", "x64").unwrap().name,
        "mihomo-linux-amd64-v1-alpha-3c0d10a.gz"
    );
    assert_eq!(
        match_mihomo_asset(&assets, "linux", "arm64").unwrap().name,
        "mihomo-linux-arm64-alpha-3c0d10a.gz"
    );

    // Darwin
    assert_eq!(
        match_mihomo_asset(&assets, "darwin", "x64").unwrap().name,
        "mihomo-darwin-amd64-v1-alpha-3c0d10a.gz"
    );
    assert_eq!(
        match_mihomo_asset(&assets, "darwin", "arm64").unwrap().name,
        "mihomo-darwin-arm64-alpha-3c0d10a.gz"
    );
}

#[test]
fn checksum_and_build_parsing() {
    let checksums_content = r#"
f3384b408d06a05024c8c90afa8577905189e6cb4351fb61e391ac455b59bde0  ./mihomo-android-386-alpha-3c0d10a.gz
a087ace56595d2a12f66518ab690fa9e563c129fe6583936cdd5f1f9b60a7a82  ./mihomo-windows-amd64-v1-alpha-3c0d10a.zip
"#;
    let map = parse_checksums_txt(checksums_content);
    assert_eq!(
        map.get("mihomo-windows-amd64-v1-alpha-3c0d10a.zip").unwrap(),
        "a087ace56595d2a12f66518ab690fa9e563c129fe6583936cdd5f1f9b60a7a82"
    );

    let release_body = r#"
* mihomo-windows-amd64-v1-v1.19.34.zip
  sha256:1234567890abcdef1234567890abcdef1234567890abcdef1234567890abcdef
"#;
    assert_eq!(
        parse_checksum_from_body(release_body, "mihomo-windows-amd64-v1-v1.19.34.zip").unwrap(),
        "1234567890abcdef1234567890abcdef1234567890abcdef1234567890abcdef"
    );

    assert_eq!(
        extract_build_identifier("alpha-3c0d10a", Some("mihomo-windows-amd64-v1-alpha-3c0d10a.zip")).unwrap(),
        "3c0d10a"
    );
    assert_eq!(
        extract_build_identifier("alpha-3c0d10a", None).unwrap(),
        "3c0d10a"
    );
    assert_eq!(
        extract_build_identifier("Mihomo Meta v1.19.33 windows amd64 with go1.26.10 Wed Oct 21 16:44:37 UTC 2026", None).unwrap(),
        "Oct 21 16:44:37 UTC 2026"
    );
}

#[test]
fn failed_recovery_retains_journal_until_metadata_can_be_restored() {
    let temp = tempdir().unwrap();
    let channel_dir = temp.path().join("cores/alpha");
    fs::create_dir_all(&channel_dir).unwrap();
    let binary = channel_dir.join(if cfg!(windows) { "mihomo.exe" } else { "mihomo" });
    let journal_file = channel_dir.join("installation.json");
    fs::write(&binary, "candidate").unwrap();
    fs::write(channel_dir.join("mihomo.backup"), "previous").unwrap();
    let metadata = CoresMetadata { active_channel: "stable".into(), ..Default::default() };
    fs::write(&journal_file, serde_json::to_vec(&InstallationJournal {
        previous_channel: "stable".into(), had_binary: true,
        metadata, committed: false,
    }).unwrap()).unwrap();
    let metadata_path = temp.path().join("cores/metadata.json");
    fs::create_dir(&metadata_path).unwrap();
    assert!(recover_installation(temp.path(), "alpha", &serde_json::Value::Null).is_err());
    assert!(journal_file.exists(), "recovery must remain retryable after an I/O error");
    assert_eq!(fs::read_to_string(&binary).unwrap(), "previous");
    fs::remove_dir(&metadata_path).unwrap();
    assert_eq!(recover_installation(temp.path(), "alpha", &serde_json::Value::Null).unwrap().as_deref(), Some("stable"));
    assert!(!journal_file.exists());
    assert_eq!(read_cores_metadata(temp.path()).active_channel, "stable");
}

#[test]
fn recovery_journal_restores_backup_on_interruption_and_cleans_on_commit() {
    let temp = tempdir().unwrap();
    let data_dir = temp.path();
    let channel_dir = data_dir.join("cores").join("alpha");
    fs::create_dir_all(&channel_dir).unwrap();

    let ext = if cfg!(windows) { ".exe" } else { "" };
    let binary = channel_dir.join(format!("mihomo{ext}"));
    let backup = channel_dir.join("mihomo.backup");
    let journal_file = channel_dir.join("installation.json");

    // Case 1: Interrupted installation (committed = false)
    fs::write(&binary, "candidate content").unwrap();
    fs::write(&backup, "previous stable content").unwrap();
    let journal = InstallationJournal {
        previous_channel: "stable".into(),
        had_binary: true,
        metadata: CoresMetadata {
            active_channel: "stable".into(),
            stable: None,
            alpha: None,
        },
        committed: false,
    };
    fs::write(&journal_file, serde_json::to_string(&journal).unwrap()).unwrap();

    let restored = recover_installation(data_dir, "alpha", &serde_json::Value::Null).unwrap();
    assert_eq!(restored, Some("stable".to_string()));
    assert_eq!(fs::read_to_string(&binary).unwrap(), "previous stable content");
    assert!(!backup.exists());
    assert!(!journal_file.exists());

    // Case 2: Committed installation (committed = true)
    fs::write(&binary, "new alpha content").unwrap();
    fs::write(&backup, "leftover backup").unwrap();
    let journal_committed = InstallationJournal {
        previous_channel: "stable".into(),
        had_binary: true,
        metadata: CoresMetadata {
            active_channel: "alpha".into(),
            stable: None,
            alpha: None,
        },
        committed: true,
    };
    fs::write(&journal_file, serde_json::to_string(&journal_committed).unwrap()).unwrap();

    let restored2 = recover_installation(data_dir, "alpha", &serde_json::Value::Null).unwrap();
    assert_eq!(restored2, None);
    assert_eq!(fs::read_to_string(&binary).unwrap(), "new alpha content");
    assert!(!backup.exists());
    assert!(!journal_file.exists());
}

#[test]
fn gzip_and_zip_archives_extract_real_executable_bytes_and_reject_corruption() {
    use std::io::Write;
    let dir = tempdir().unwrap();
    let archive = dir.path().join("core.gz");
    let target = dir.path().join("mihomo");
    let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    gzip.write_all(b"executable bytes").unwrap();
    fs::write(&archive, gzip.finish().unwrap()).unwrap();
    extract_core_archive(&archive, &target, "https://example.com/core.gz?token=x").unwrap();
    assert_eq!(fs::read(&target).unwrap(), b"executable bytes");
    #[cfg(unix)] {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(&target).unwrap().permissions().mode() & 0o777, 0o755);
    }
    fs::write(&archive, b"invalid gzip").unwrap();
    assert!(extract_core_archive(&archive, &target, "https://example.com/core.gz").is_err());
    assert!(!target.exists());
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    zip.start_file("bin/mihomo.exe", zip::write::SimpleFileOptions::default()).unwrap();
    zip.write_all(b"zip executable").unwrap();
    fs::write(&archive, zip.finish().unwrap().into_inner()).unwrap();
    extract_core_archive(&archive, &target, "https://example.com/core.zip").unwrap();
    assert_eq!(fs::read(&target).unwrap(), b"zip executable");
}

#[test]
fn core_resolution_follows_current_channel_and_platform() {
    use qzyrium_clash_lib::core::resources::{core_binary_name, resolve_installed_core};
    let dir = tempdir().unwrap();
    let bundled = dir.path().join(core_binary_name());
    let alpha = dir.path().join("cores/alpha").join(core_binary_name());
    fs::create_dir_all(alpha.parent().unwrap()).unwrap();
    fs::write(&alpha, "alpha").unwrap();
    assert_eq!(resolve_installed_core(dir.path(), "alpha", &bundled), alpha);
    assert_eq!(resolve_installed_core(dir.path(), "stable", &bundled), bundled);
    assert_eq!(resolve_installed_core(dir.path(), "../outside", &bundled), bundled);
}
