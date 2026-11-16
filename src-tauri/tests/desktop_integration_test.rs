use qzyrium_clash_lib::sys::deeplink::*;
use qzyrium_clash_lib::sys::power::*;
use qzyrium_clash_lib::sys::shortcuts::*;

#[test]
fn deeplink_url_extraction_and_parsing() {
    assert_eq!(
        extract_protocol_url("clash://install-config?url=https%3A%2F%2Fexample.com%2Fsub&name=MySub"),
        Some("clash://install-config?url=https%3A%2F%2Fexample.com%2Fsub&name=MySub".to_string())
    );
    assert_eq!(
        extract_protocol_url("QZYRIUM://install-config?url=https%3A%2F%2Fexample.com%2Fsub"),
        Some("QZYRIUM://install-config?url=https%3A%2F%2Fexample.com%2Fsub".to_string())
    );
    assert_eq!(
        extract_protocol_url("mihomo://install-config?url=https%3A%2F%2Fexample.com"),
        Some("mihomo://install-config?url=https%3A%2F%2Fexample.com".to_string())
    );
    assert_eq!(extract_protocol_url("--silent"), None);
    assert_eq!(extract_protocol_url("https://example.com"), None);

    let parsed = parse_subscription_import_url("clash://install-config?url=https%3A%2F%2Fsub.example.com%2Fapi%3Ftoken%3D123&name=Provider%20One").unwrap();
    assert_eq!(parsed.url, "https://sub.example.com/api?token=123");
    assert_eq!(parsed.name, Some("Provider One".to_string()));
    assert!(!parsed.id.is_empty());

    let parsed_no_name = parse_subscription_import_url("qzyrium://install-config?url=https%3A%2F%2Fother.example.com").unwrap();
    assert_eq!(parsed_no_name.url, "https://other.example.com");
    assert_eq!(parsed_no_name.name, None);

    assert_eq!(parse_subscription_import_url("not-a-protocol"), None);
    assert_eq!(parse_subscription_import_url("clash://install-config"), None);
}

#[tokio::test]
async fn shortcut_manager_recording_and_configuration() {
    let mgr = ShortcutManager::new();
    assert!(!mgr.is_recording());

    mgr.set_recording(true);
    assert!(mgr.is_recording());

    mgr.set_recording(false);
    assert!(!mgr.is_recording());

    let mut map = std::collections::HashMap::<String, String>::new();
    map.insert("showWindow".into(), "Ctrl+Alt+S".into());
    let parsed = parse_shortcuts(&serde_json::to_value(map).unwrap()).unwrap();
    assert_eq!(parsed["showWindow"], "Ctrl+Alt+S");
}

#[tokio::test]
async fn power_manager_suspend_and_desired_state() {
    let pm = PowerManager::new();
    assert!(!pm.is_desired_running());

    pm.set_desired_running(true);
    assert!(pm.is_desired_running());

    // Suspend while core is running
    pm.on_suspend(true).await;

    // Desired running stays true
    assert!(pm.is_desired_running());

    pm.set_desired_running(false);
    assert!(!pm.is_desired_running());
}
