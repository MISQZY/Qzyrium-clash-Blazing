//! IP range classification, Fake-IP handling, URL validation, DNS SSRF checks,
//! and safe redirect resolution.

use super::SecurityPolicyError;
use anyhow::{bail, Context, Result};
use reqwest::Url;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

pub fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            let is_cgnat = a == 100 && (64..=127).contains(&b);
            let is_benchmarking = a == 198 && (b == 18 || b == 19);
            a == 0
                || a >= 240
                || v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
                || v4.is_documentation()
                || is_cgnat
                || is_benchmarking
        }
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_blocked_ip(IpAddr::V4(mapped));
            }
            let segs = v6.segments();
            // IPv4-compatible IPv6 (::a.b.c.d)
            if segs[0..6] == [0, 0, 0, 0, 0, 0] && (segs[6] != 0 || segs[7] > 1) {
                let v4 = Ipv4Addr::new(
                    (segs[6] >> 8) as u8,
                    (segs[6] & 0xff) as u8,
                    (segs[7] >> 8) as u8,
                    (segs[7] & 0xff) as u8,
                );
                return is_blocked_ip(IpAddr::V4(v4));
            }
            // IPv4-translated IPv6 (::ffff:0:a.b.c.d)
            if segs[0..4] == [0, 0, 0, 0] && segs[4] == 0xffff && segs[5] == 0 {
                let v4 = Ipv4Addr::new(
                    (segs[6] >> 8) as u8,
                    (segs[6] & 0xff) as u8,
                    (segs[7] >> 8) as u8,
                    (segs[7] & 0xff) as u8,
                );
                return is_blocked_ip(IpAddr::V4(v4));
            }
            let seg0 = segs[0];
            let is_link_local = (seg0 & 0xffc0) == 0xfe80;
            let is_site_local = (seg0 & 0xffc0) == 0xfec0;
            let is_ula = (seg0 & 0xfe00) == 0xfc00;
            let is_nat64_well_known =
                seg0 == 0x0064 && segs[1] == 0xff9b && segs[2..6] == [0, 0, 0, 0];
            let is_nat64_local = seg0 == 0x0064 && segs[1] == 0xff9b && segs[2] == 0x0001;
            let is_6to4 = seg0 == 0x2002;
            let is_teredo = seg0 == 0x2001 && segs[1] == 0x0000;
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || is_link_local
                || is_site_local
                || is_ula
                || is_nat64_well_known
                || is_nat64_local
                || is_6to4
                || is_teredo
        }
    }
}

/// Returns true for Mihomo/Clash TUN Fake-IP synthetic pools (`198.18.0.0/15` and `fc00::/18`).
///
/// Literal IP URLs in these ranges remain blocked by [`is_blocked_ip`] / [`validate_external_url`],
/// while DNS answers for validated external hostnames may legitimately return a Fake-IP when TUN
/// mode with `enhanced-mode: fake-ip` is active.
pub fn is_fake_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            a == 198 && (b == 18 || b == 19)
        }
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_fake_ip(IpAddr::V4(mapped));
            }
            let segs = v6.segments();
            // fc00::/18 -> first 16 bits == 0xfc00, top 2 bits of seg1 == 0
            segs[0] == 0xfc00 && (segs[1] & 0xc000) == 0
        }
    }
}

pub(super) fn is_blocked_resolved_ip(ip: IpAddr) -> bool {
    is_blocked_ip(ip) && !is_fake_ip(ip)
}

pub fn validate_external_url(url: &Url, allow_http: bool) -> Result<()> {
    let scheme_ok = if allow_http {
        matches!(url.scheme(), "http" | "https")
    } else {
        url.scheme() == "https"
    };
    if !scheme_ok {
        return Err(SecurityPolicyError::new(format!(
            "URL must use {}",
            if allow_http { "http or https" } else { "https" }
        ))
        .into());
    }
    let Some(host) = url.host_str() else {
        return Err(SecurityPolicyError::new("URL is missing hostname").into());
    };
    let h = host.trim_end_matches('.').to_ascii_lowercase();
    if h.is_empty()
        || h == "localhost"
        || h.ends_with(".localhost")
        || h.ends_with(".local")
        || h == "ip6-localhost"
        || h.ends_with(".ip6-localhost")
        || h == "ip6-loopback"
        || h.ends_with(".ip6-loopback")
    {
        return Err(SecurityPolicyError::new("Localhost URLs are blocked").into());
    }
    if let Ok(ip) = h.trim_matches(['[', ']']).parse::<IpAddr>() {
        if is_blocked_ip(ip) {
            return Err(SecurityPolicyError::new(
                "Loopback, private, or link-local IP URLs are blocked",
            )
            .into());
        }
    }
    Ok(())
}

/// Validate a user-clickable external URL before passing it to an OS shell handler.
/// Permits only `https`, `http`, and `tg` schemes with no control characters or credentials.
pub fn validate_external_open_url(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        bail!("Empty URL");
    }
    if trimmed.chars().any(char::is_control) {
        return Err(SecurityPolicyError::new("URL contains control characters").into());
    }
    if trimmed.starts_with(r"\\") || trimmed.starts_with("//") {
        return Err(SecurityPolicyError::new("Network/UNC paths are not allowed").into());
    }
    let parsed = Url::parse(trimmed)
        .map_err(|_| SecurityPolicyError::new("Invalid external URL"))?;
    let scheme = parsed.scheme();
    if !matches!(scheme, "https" | "http" | "tg") {
        return Err(
            SecurityPolicyError::new(format!("Disallowed URL scheme: {scheme}")).into(),
        );
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(SecurityPolicyError::new("URLs with embedded credentials are blocked").into());
    }
    if matches!(scheme, "https" | "http") && parsed.host_str().is_none_or(str::is_empty) {
        return Err(SecurityPolicyError::new("URL is missing hostname").into());
    }
    if scheme == "tg"
        && trimmed
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | '`'))
    {
        return Err(
            SecurityPolicyError::new("tg URL contains disallowed whitespace or quote characters")
                .into(),
        );
    }
    Ok(parsed.as_str().to_string())
}

pub async fn resolve_and_validate_external_url(
    url: &Url,
    allow_http: bool,
) -> Result<Vec<SocketAddr>> {
    validate_external_url(url, allow_http)?;
    let host = url
        .host_str()
        .ok_or_else(|| SecurityPolicyError::new("URL is missing hostname"))?;
    let port = url.port_or_known_default().unwrap_or(443);
    if let Ok(ip) = host.trim_matches(['[', ']']).parse::<IpAddr>() {
        if is_blocked_ip(ip) {
            return Err(SecurityPolicyError::new(
                "Loopback, private, or link-local IP URLs are blocked",
            )
            .into());
        }
        return Ok(vec![SocketAddr::new(ip, port)]);
    }
    let clean_host = host.trim_end_matches('.');
    let resolved: Vec<SocketAddr> = tokio::net::lookup_host((clean_host, port))
        .await
        .with_context(|| format!("DNS lookup failed for {}", clean_host))?
        .collect();
    if resolved.is_empty() {
        bail!("DNS lookup returned no addresses for {}", clean_host);
    }
    for addr in &resolved {
        if is_blocked_resolved_ip(addr.ip()) {
            return Err(SecurityPolicyError::new(format!(
                "Resolved IP {} for {} is blocked (loopback/private/link-local)",
                addr.ip(),
                clean_host
            ))
            .into());
        }
    }
    Ok(resolved)
}

pub(crate) fn resolve_redirect_url(current_url: &Url, location: &str) -> Result<Url> {
    let next_url = current_url
        .join(location)
        .context("Invalid redirect Location URL")?;
    if current_url.scheme() == "https" && next_url.scheme() == "http" {
        return Err(SecurityPolicyError::new("Refused insecure HTTPS to HTTP redirect").into());
    }
    Ok(next_url)
}
