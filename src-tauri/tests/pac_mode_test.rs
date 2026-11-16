use qzyrium_clash_lib::sys::pac::{generate_pac_script, PacServer};

#[test]
fn test_default_pac_script_generation() {
    let settings = serde_json::json!({
        "sysProxy": {
            "mode": "pac",
            "host": "127.0.0.1",
            "bypass": ["localhost", "127.*", "*.internal"]
        }
    });

    let script = generate_pac_script(&settings, 7890).unwrap();
    assert!(script.contains("function FindProxyForURL(url, host)"));
    assert!(script.contains("*.internal"));
    assert!(script.contains("PROXY 127.0.0.1:7890; SOCKS5 127.0.0.1:7890"));
}

#[test]
fn test_pac_script_ipv6_host_wrapping() {
    let settings = serde_json::json!({
        "sysProxy": {
            "mode": "pac",
            "host": "::1"
        }
    });

    let script = generate_pac_script(&settings, 7890).unwrap();
    assert!(script.contains("PROXY [::1]:7890; SOCKS5 [::1]:7890"));
}

#[test]
fn test_custom_pac_script_substitution_and_validation() {
    let valid_custom = serde_json::json!({
        "sysProxy": {
            "mode": "pac",
            "host": "10.0.0.1",
            "pacScript": "function FindProxyForURL(url, host) { return 'PROXY {{host}}:{{port}}'; }"
        }
    });

    let script = generate_pac_script(&valid_custom, 8080).unwrap();
    assert_eq!(
        script,
        "function FindProxyForURL(url, host) { return 'PROXY 10.0.0.1:8080'; }"
    );

    // Missing FindProxyForURL should be rejected
    let invalid_custom = serde_json::json!({
        "sysProxy": {
            "mode": "pac",
            "pacScript": "function MyProxy(url) { return 'DIRECT'; }"
        }
    });

    assert!(generate_pac_script(&invalid_custom, 8080).is_err());
}

#[tokio::test]
async fn test_pac_server_http_serving_and_live_updates() {
    let initial_content = "function FindProxyForURL(url, host) { return 'DIRECT'; }";
    let mut server = PacServer::start(initial_content.to_string())
        .await
        .expect("PAC server should start");

    let url = server.url();
    assert!(server.port() > 0);
    assert_eq!(url, format!("http://127.0.0.1:{}/proxy.pac", server.port()));

    let client = reqwest::Client::new();

    // 1. Fetch /proxy.pac
    let resp = client.get(&url).send().await.expect("Request should succeed");
    assert_eq!(resp.status(), reqwest::StatusCode::OK);
    let content_type = resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    assert!(content_type.contains("application/x-ns-proxy-autoconfig"));
    let body = resp.text().await.unwrap();
    assert_eq!(body, initial_content);

    // 2. Fetch non-pac path -> 404
    let not_found_url = format!("http://127.0.0.1:{}/other-path", server.port());
    let resp_404 = client.get(&not_found_url).send().await.expect("Request should succeed");
    assert_eq!(resp_404.status(), reqwest::StatusCode::NOT_FOUND);

    // 3. Dynamic in-place script update
    let updated_content = "function FindProxyForURL(url, host) { return 'PROXY 127.0.0.1:7890'; }";
    server.update_script(updated_content.to_string()).await;

    let resp_updated = client.get(&url).send().await.expect("Request should succeed");
    assert_eq!(resp_updated.status(), reqwest::StatusCode::OK);
    let body_updated = resp_updated.text().await.unwrap();
    assert_eq!(body_updated, updated_content);

    server.stop();
}
