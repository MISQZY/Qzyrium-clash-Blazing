use qzyrium_clash_lib::maintenance::backup::BackupProfile;
use qzyrium_clash_lib::maintenance::diagnostics::{
    create_diagnostics, redact_diagnostic_log, DiagnosticsInput,
};
use qzyrium_clash_lib::profile::models::ProfileItem;
use serde_json::json;
use std::{fs, io::Cursor};
use tempfile::tempdir;
use zip::ZipArchive;

#[test]
fn diagnostics_archive_redacts_credentials_paths_ips_and_retains_error_context() {
    let dir = tempdir().unwrap();
    let logs_dir = dir.path().to_path_buf();
    let app_logs = logs_dir.join("app");
    fs::create_dir_all(&app_logs).unwrap();

    let sample_log = "\
[2026-11-12T12:00:00.000Z] [ERROR] [app] timeout private-controller-secret private-node-password private-profile private-id private-node private-user:private-password 203.0.113.9 2001:db8::1 private-host.example private@example.com\n\
[2026-11-12T12:00:00.000Z] [WARNING] [app] failed C:\\Users\\private-name\\AppData\\settings.json\n\
[2026-11-12T12:00:00.000Z] [WARNING] [app] token=private-token username=\"private-login\" https://private-provider.example/subscription/private-token\n\
[2026-11-12T12:00:00.000Z] [INFO] [app] do not export ordinary activity\n";

    fs::write(app_logs.join("latest.log"), sample_log).unwrap();
    fs::write(
        app_logs.join("2026-11-11T00-00-00-000Z.log"),
        "[WARNING] previous session error\n",
    )
    .unwrap();

    let settings = json!({
        "general": { "language": "en" },
        "kernel": {
            "mode": "rule",
            "logLevel": "info",
            "mixedPort": 7890,
            "controllerPort": 9090,
            "controllerSecret": "private-controller-secret",
            "allowLan": false,
            "options": { "authentication": ["private-user:private-password"] }
        },
        "sysProxy": {
            "enable": false,
            "mode": "manual",
            "pacScript": "private PAC content"
        }
    });

    let profiles = vec![BackupProfile {
        profile: ProfileItem {
            id: "private-id".into(),
            name: "private-profile".into(),
            profile_type: "remote".into(),
            url: Some("https://private-provider.example/subscription/private-token".into()),
            updated_at: 1,
            ..Default::default()
        },
        content: "proxies:\n  - name: private-node\n    type: trojan\n    server: private-endpoint.example\n    password: private-node-password\n".into(),
    }];

    let input = DiagnosticsInput {
        app_version: "0.3.2".into(),
        core_version: "unknown".into(),
        core_status: "stopped".into(),
        settings: settings.clone(),
        profiles: profiles.clone(),
        logs_dir: logs_dir.clone(),
    };

    let zip_bytes = create_diagnostics(input).unwrap();
    let mut archive = ZipArchive::new(Cursor::new(zip_bytes)).unwrap();

    let file_names: Vec<String> = (0..archive.len())
        .map(|i| archive.by_index(i).unwrap().name().to_string())
        .collect();
    assert!(file_names.contains(&"report.json".to_string()));
    assert!(file_names.contains(&"logs/app.log".to_string()));

    let mut exported_text = String::new();
    for i in 0..archive.len() {
        let mut file = archive.by_index(i).unwrap();
        let mut text = String::new();
        std::io::Read::read_to_string(&mut file, &mut text).unwrap();
        exported_text.push_str(&text);
        exported_text.push('\n');
    }

    for secret in &[
        "private-controller-secret",
        "private-node-password",
        "private-profile",
        "private-id",
        "private-node",
        "private-user",
        "private-password",
        "203.0.113.9",
        "2001:db8::1",
        "private-host.example",
        "private@example.com",
        "private-name",
        "private-token",
        "private-login",
        "private PAC content",
        "private-provider.example",
    ] {
        assert!(
            !exported_text.contains(secret),
            "diagnostics must redact secret: {}",
            secret
        );
    }

    assert!(exported_text.contains("timeout"), "keeps failure context");
    assert!(
        exported_text.contains("previous session error"),
        "includes previous error"
    );
    assert!(
        !exported_text.contains("ordinary activity"),
        "excludes routine info"
    );

    // Redaction function tests
    assert_eq!(
        redact_diagnostic_log("password=pw pw x", &["pw".into()]),
        "password=[REDACTED] [REDACTED] x"
    );

    // Unparseable YAML omits logs safely
    let broken_input = DiagnosticsInput {
        app_version: "0.3.2".into(),
        core_version: "unknown".into(),
        core_status: "stopped".into(),
        settings,
        profiles: vec![BackupProfile {
            profile: profiles[0].profile.clone(),
            content: "invalid: [".into(),
        }],
        logs_dir,
    };
    let broken_zip = create_diagnostics(broken_input).unwrap();
    let mut broken_archive = ZipArchive::new(Cursor::new(broken_zip)).unwrap();
    let broken_names: Vec<String> = (0..broken_archive.len())
        .map(|i| broken_archive.by_index(i).unwrap().name().to_string())
        .collect();
    assert!(
        !broken_names.iter().any(|name| name.starts_with("logs/")),
        "logs are omitted when profile YAML cannot be parsed for secrets"
    );
}
