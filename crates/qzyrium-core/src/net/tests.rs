use super::ssrf::is_blocked_resolved_ip;
use super::*;
use anyhow::{bail, Context};
use reqwest::header::HeaderMap;
use reqwest::Url;
use std::net::IpAddr;
use std::time::Duration;

#[test]
fn format_host_port_handles_ipv4_hostname_and_ipv6() {
    assert_eq!(format_host_port("127.0.0.1", 7890), "127.0.0.1:7890");
    assert_eq!(format_host_port("localhost", 9095), "localhost:9095");
    assert_eq!(
        format_host_port("proxy.example.com", 443),
        "proxy.example.com:443"
    );
    assert_eq!(format_host_port("::1", 7890), "[::1]:7890");
    assert_eq!(format_host_port("[::1]", 7890), "[::1]:7890");
    assert_eq!(
        format_host_port(" 2001:db8::1 ", 8080),
        "[2001:db8::1]:8080"
    );
    assert_eq!(
        format_host_port(" [2001:db8::1] ", 8080),
        "[2001:db8::1]:8080"
    );
}

#[tokio::test]
async fn with_proxy_fallback_never_retries_on_security_policy_error() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let calls = AtomicUsize::new(0);
    let err = with_proxy_fallback(Some("http://127.0.0.1:7895"), |proxy| {
        calls.fetch_add(1, Ordering::SeqCst);
        async move {
            assert!(
                proxy.is_none(),
                "proxy fallback must never be invoked after SecurityPolicyError"
            );
            let url = Url::parse("https://127.0.0.1/secret").unwrap();
            validate_external_url(&url, false)
        }
    })
    .await
    .unwrap_err();
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(err.downcast_ref::<SecurityPolicyError>().is_some());
    assert!(is_security_policy_error(&err));

    // Even when wrapped with anyhow context, SecurityPolicyError must block proxy retry
    let wrapped_calls = AtomicUsize::new(0);
    let wrapped_err = with_proxy_fallback(Some("http://127.0.0.1:7895"), |proxy| {
        wrapped_calls.fetch_add(1, Ordering::SeqCst);
        async move {
            assert!(proxy.is_none());
            let url = Url::parse("https://localhost./secret").unwrap();
            validate_external_url(&url, false).context("outer context")
        }
    })
    .await
    .unwrap_err();
    assert_eq!(wrapped_calls.load(Ordering::SeqCst), 1);
    assert!(is_security_policy_error(&wrapped_err));
}

#[tokio::test]
async fn with_proxy_fallback_retries_on_ordinary_network_error() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let calls = AtomicUsize::new(0);
    let res = with_proxy_fallback(Some("http://127.0.0.1:7895"), |proxy| {
        calls.fetch_add(1, Ordering::SeqCst);
        async move {
            if let Some(p) = proxy {
                assert_eq!(p, "http://127.0.0.1:7895");
                Ok("proxied-ok")
            } else {
                bail!("connection reset by peer")
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(res, "proxied-ok");
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn fetch_external_safe_blocks_plaintext_http_via_proxy() {
    let url = Url::parse("http://example.com/sub").unwrap();
    let err = fetch_external_safe(
        &url,
        SafeFetchOpts {
            allow_http: true,
            max_redirects: 4,
            timeout: Duration::from_secs(5),
            proxy_url: Some("http://127.0.0.1:7895"),
            user_agent: None,
        },
        |u| validate_external_url(u, true),
        |_| HeaderMap::new(),
    )
    .await
    .unwrap_err();
    assert!(is_security_policy_error(&err));
    assert!(err.to_string().contains("HTTPS required"));
}

#[test]
fn redirect_blocks_http_to_https_to_http_downgrade_with_security_policy_error() {
    let hop0 = Url::parse("http://example.com/start").unwrap();
    // Hop 1: http -> https upgrade is permitted
    let hop1 = resolve_redirect_url(&hop0, "https://example.com/secure").unwrap();
    assert_eq!(hop1.scheme(), "https");

    // Hop 2: https -> http downgrade must be rejected even though initial URL was http
    let err = resolve_redirect_url(&hop1, "http://example.com/downgrade").unwrap_err();
    assert!(err.downcast_ref::<SecurityPolicyError>().is_some());
    assert!(is_security_policy_error(&err));
    assert!(err.to_string().contains("HTTPS to HTTP"));
}

#[test]
fn content_length_cap_checks_u64_and_bounds_initial_capacity() {
    // Exceeding max_bytes (including u64::MAX) is rejected without truncation
    assert!(initial_response_capacity(Some(1025), 1024).is_err());
    assert!(initial_response_capacity(Some(u64::MAX), 1024).is_err());

    // Huge spoofed Content-Length within max_bytes is capped at 1 MiB initial allocation
    let cap = initial_response_capacity(Some(250 * 1024 * 1024), 250 * 1024 * 1024).unwrap();
    assert_eq!(cap, MAX_INITIAL_RESPONSE_CAPACITY);

    // Smaller values allocate exact expected size
    assert_eq!(
        initial_response_capacity(Some(4096), 1024 * 1024).unwrap(),
        4096
    );
    assert_eq!(initial_response_capacity(None, 4096).unwrap(), 4096);
    assert_eq!(
        initial_response_capacity(None, 1024 * 1024).unwrap(),
        64 * 1024
    );
}

#[tokio::test]
async fn read_response_capped_rejects_oversized_content_length_and_reads_within_cap() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let server = tokio::spawn(async move {
        for (cl, body) in [(1000usize, ""), (5usize, "hello")] {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut req_buf = [0u8; 512];
            let _ = sock.read(&mut req_buf).await;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {cl}\r\nConnection: close\r\n\r\n{body}"
            );
            let _ = sock.write_all(resp.as_bytes()).await;
            let _ = sock.shutdown().await;
        }
    });

    let client = build_client(HttpClientOpts {
        no_proxy: true,
        ..HttpClientOpts::default()
    })
    .unwrap();

    let resp1 = client
        .get(format!("http://{addr}/big"))
        .send()
        .await
        .unwrap();
    let err = read_response_capped(resp1, 100).await.unwrap_err();
    assert!(err.to_string().contains("100 bytes"));

    let resp2 = client
        .get(format!("http://{addr}/ok"))
        .send()
        .await
        .unwrap();
    let body = read_response_capped(resp2, 100).await.unwrap();
    assert_eq!(body, b"hello");

    server.await.unwrap();
}

#[test]
fn is_blocked_ip_covers_reserved_ipv4_and_transition_ipv6_ranges() {
    for blocked in [
        "0.0.0.0",
        "0.1.2.3",
        "240.0.0.1",
        "254.1.2.3",
        "255.255.255.255",
        "100.64.0.1",
        "127.0.0.1",
        "169.254.169.254",
        "192.0.2.1",
        "198.18.0.1",
        "198.19.255.254",
        "198.51.100.42",
        "203.0.113.99",
        "::1",
        "::ffff:127.0.0.1",
        "::ffff:198.18.0.1",
        "::ffff:0:127.0.0.1",
        "::ffff:0:10.0.0.1",
        "64:ff9b::127.0.0.1",
        "64:ff9b::8.8.8.8",
        "64:ff9b:1::1",
        "2002:7f00:0001::1",
        "2001:0000:4136:e378:8000:63bf:3fff:fdd2",
        "fec0::1",
        "fe80::1",
        "fc00::1",
    ] {
        let ip: IpAddr = blocked.parse().unwrap();
        assert!(is_blocked_ip(ip), "expected {blocked} to be blocked");
    }
    for allowed in [
        "1.1.1.1",
        "8.8.8.8",
        "93.184.216.34",
        "192.0.3.1",
        "198.17.0.1",
        "198.20.0.1",
        "2606:4700:4700::1111",
    ] {
        let ip: IpAddr = allowed.parse().unwrap();
        assert!(!is_blocked_ip(ip), "expected {allowed} to be allowed");
    }
}

#[test]
fn fake_ip_pools_allowed_only_for_resolved_hostnames_not_literals() {
    for fake in [
        "198.18.0.1",
        "198.18.0.8",
        "198.19.255.254",
        "::ffff:198.18.0.8",
        "fc00::1",
        "fc00:3fff::1",
    ] {
        let ip: IpAddr = fake.parse().unwrap();
        assert!(is_fake_ip(ip), "expected {fake} to be detected as fake-ip");
        assert!(is_blocked_ip(ip), "expected literal {fake} to stay blocked");
        assert!(
            !is_blocked_resolved_ip(ip),
            "expected resolved fake-ip {fake} to be allowed for validated hostname"
        );
    }

    for non_fake in [
        "198.17.0.1",
        "198.20.0.1",
        "127.0.0.1",
        "10.0.0.1",
        "fc00:4000::1",
        "fd00::1",
        "fc01::1",
    ] {
        let ip: IpAddr = non_fake.parse().unwrap();
        assert!(!is_fake_ip(ip), "expected {non_fake} not to be fake-ip");
    }

    for still_blocked in [
        "127.0.0.1",
        "10.0.0.1",
        "169.254.169.254",
        "192.168.1.1",
        "fc00:4000::1",
        "fd00::1",
        "::1",
    ] {
        let ip: IpAddr = still_blocked.parse().unwrap();
        assert!(
            is_blocked_resolved_ip(ip),
            "expected resolved {still_blocked} to remain blocked"
        );
    }

    for literal in ["https://198.18.0.8/sub", "https://[fc00::1]/sub"] {
        let url = Url::parse(literal).unwrap();
        let err = validate_external_url(&url, false).unwrap_err();
        assert!(
            is_security_policy_error(&err),
            "expected SecurityPolicyError for literal {literal}, got {err:#}"
        );
    }
}

#[tokio::test]
async fn fetch_external_safe_fails_closed_on_blocked_ip_even_with_proxy() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use tokio::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let proxy_addr = listener.local_addr().unwrap();
    let proxy_hits = Arc::new(AtomicUsize::new(0));
    let hits_bg = proxy_hits.clone();
    let proxy_task = tokio::spawn(async move {
        while let Ok((_sock, _)) = listener.accept().await {
            hits_bg.fetch_add(1, Ordering::SeqCst);
        }
    });
    let proxy_url = format!("http://{proxy_addr}");

    for blocked in [
        "https://127.0.0.1/secret",
        "https://0.1.2.3/secret",
        "https://240.0.0.1/secret",
        "https://198.18.0.8/secret",
        "https://[fc00::1]/secret",
        "https://[64:ff9b::127.0.0.1]/secret",
        "https://[2002:7f00:1::1]/secret",
        "https://localhost/secret",
    ] {
        let url = Url::parse(blocked).unwrap();
        let err = fetch_external_safe(
            &url,
            SafeFetchOpts {
                allow_http: false,
                max_redirects: 3,
                timeout: Duration::from_secs(2),
                proxy_url: Some(&proxy_url),
                user_agent: Some(APP_USER_AGENT),
            },
            |_| Ok(()),
            |_| HeaderMap::new(),
        )
        .await
        .unwrap_err();
        assert!(
            is_security_policy_error(&err),
            "expected SecurityPolicyError for {blocked}, got {err:#}"
        );
    }

    assert_eq!(
        proxy_hits.load(Ordering::SeqCst),
        0,
        "proxy must never be contacted for blocked IPs"
    );
    proxy_task.abort();
}

#[test]
fn validate_external_open_url_allows_safe_schemes_and_blocks_dangerous_ones() {
    for ok in [
        "https://example.com/support",
        "http://example.com/docs",
        "tg://resolve?domain=qzyrium",
    ] {
        assert!(
            validate_external_open_url(ok).is_ok(),
            "expected {ok:?} to be allowed"
        );
    }
    for bad in [
        "",
        "file:///C:/Windows/System32/cmd.exe",
        r"\\attacker\share\payload.exe",
        "//attacker/share/payload.exe",
        "javascript:alert(1)",
        "ms-msdt:/id PCWDiagnostic",
        "https://user:pass@example.com/",
        "https://example.com/\r\nInjected: 1",
        "https://",
        "tg://resolve?domain=foo bar",
        "tg://resolve?domain=foo\"bar",
        "tg://resolve?domain=foo'bar",
    ] {
        assert!(
            validate_external_open_url(bad).is_err(),
            "expected {bad:?} to be rejected"
        );
    }
    assert_eq!(
        validate_external_open_url("https://EXAMPLE.COM/support").unwrap(),
        "https://example.com/support"
    );
}

#[test]
fn extract_domain_suffix_handles_standard_and_two_level_public_suffixes() {
    assert_eq!(extract_domain_suffix("sub.api.example.com"), "example.com");
    assert_eq!(extract_domain_suffix("www.bbc.co.uk"), "bbc.co.uk");
    assert_eq!(extract_domain_suffix("cdn.news.com.au"), "news.com.au");
    assert_eq!(extract_domain_suffix("sub.site.spb.ru."), "site.spb.ru");
    assert_eq!(extract_domain_suffix("localhost"), "localhost");
}
