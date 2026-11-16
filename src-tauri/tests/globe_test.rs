use qzyrium_clash_lib::core::globe::{is_public_ip, GeoIpService, GeoLocation, GlobeResolver};

#[test]
fn test_is_public_ip_filtering() {
    // Private IPv4 ranges
    assert!(!is_public_ip("127.0.0.1"), "Loopback should not be public");
    assert!(!is_public_ip("10.0.4.1"), "10/8 should not be public");
    assert!(!is_public_ip("172.16.0.1"), "172.16/12 should not be public");
    assert!(!is_public_ip("172.31.255.254"), "172.16/12 upper should not be public");
    assert!(!is_public_ip("192.168.1.1"), "192.168/16 should not be public");
    assert!(!is_public_ip("169.254.10.20"), "Link-local should not be public");
    assert!(!is_public_ip("224.0.0.1"), "Multicast should not be public");
    assert!(!is_public_ip("255.255.255.255"), "Broadcast should not be public");
    assert!(!is_public_ip("0.0.0.0"), "Unspecified should not be public");

    // Public IPv4 addresses
    assert!(is_public_ip("1.1.1.1"), "Cloudflare DNS is public");
    assert!(is_public_ip("8.8.8.8"), "Google DNS is public");
    assert!(is_public_ip("104.21.5.12"), "Cloudflare edge is public");

    // IPv6 addresses
    assert!(!is_public_ip("::1"), "IPv6 loopback should not be public");
    assert!(!is_public_ip("fe80::1"), "IPv6 link-local should not be public");
    assert!(!is_public_ip("fc00::1"), "IPv6 unique local should not be public");
    assert!(is_public_ip("2606:4700:4700::1111"), "IPv6 public global unicast");

    // Invalid strings
    assert!(!is_public_ip("invalid-ip"));
    assert!(!is_public_ip(""));
}

#[tokio::test]
async fn test_geoip_service_cache() {
    let service = GeoIpService::new();
    let loc = GeoLocation {
        ip: "1.1.1.1".into(),
        longitude: -77.0364,
        latitude: 38.8951,
        city: "Washington".into(),
        country: "United States".into(),
        country_code: Some("US".into()),
        precision: Some("city".into()),
    };

    service.set_cached("1.1.1.1", loc.clone()).await;
    let cached = service.get_cached("1.1.1.1").await;
    assert_eq!(cached, Some(loc));
}

#[tokio::test]
async fn test_globe_resolver_initial_origin() {
    let resolver = GlobeResolver::new();
    let origin = resolver.geo_ip.get_origin().await;
    assert_eq!(origin, None);
}
