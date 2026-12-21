//! Shared HTTP client construction, SSRF-safe DNS-pinned fetching, capped response
//! streaming, and direct-then-proxy fallback helpers.

use anyhow::{bail, Context, Result};
use reqwest::header::HeaderMap;
use reqwest::{Client, Url};
use std::future::Future;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::OnceLock;
use std::time::Duration;

pub const APP_USER_AGENT: &str = concat!("Qzyrium-clash/", env!("CARGO_PKG_VERSION"));

/// Typed error for SSRF, blocked host/IP, disallowed scheme, or HTTPS-downgrade rejections.
/// [`with_proxy_fallback`] inspects the error chain for this type and refuses to bypass it via proxy.
#[derive(Debug, Clone)]
pub struct SecurityPolicyError(pub String);

impl SecurityPolicyError {
    pub fn new(msg: impl Into<String>) -> Self {
        Self(msg.into())
    }
}

impl std::fmt::Display for SecurityPolicyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SecurityPolicyError {}

pub fn is_security_policy_error(err: &anyhow::Error) -> bool {
    err.chain().any(|e| e.is::<SecurityPolicyError>())
}

#[derive(Debug, Clone)]
pub struct HttpClientOpts<'a> {
    pub user_agent: Option<&'a str>,
    pub timeout: Option<Duration>,
    pub proxy_url: Option<&'a str>,
    pub no_proxy: bool,
    pub follow_redirects: bool,
    pub allow_idle_pool: bool,
    pub resolve_override: Option<(&'a str, &'a [SocketAddr])>,
}

impl Default for HttpClientOpts<'_> {
    fn default() -> Self {
        Self {
            user_agent: Some(APP_USER_AGENT),
            timeout: None,
            proxy_url: None,
            no_proxy: false,
            follow_redirects: true,
            allow_idle_pool: true,
            resolve_override: None,
        }
    }
}

pub fn build_client(opts: HttpClientOpts<'_>) -> Result<Client> {
    let mut builder = Client::builder();
    if let Some(ua) = opts.user_agent {
        builder = builder.user_agent(ua);
    }
    if let Some(timeout) = opts.timeout {
        builder = builder.timeout(timeout);
    }
    if !opts.follow_redirects {
        builder = builder.redirect(reqwest::redirect::Policy::none());
    }
    if !opts.allow_idle_pool {
        builder = builder.pool_max_idle_per_host(0);
    }
    if let Some(proxy) = opts.proxy_url.map(str::trim).filter(|s| !s.is_empty()) {
        builder = builder.proxy(reqwest::Proxy::all(proxy)?);
    } else if opts.no_proxy {
        builder = builder.no_proxy();
    }
    if let Some((host, addrs)) = opts.resolve_override {
        if host.trim_matches(['[', ']']).parse::<IpAddr>().is_err() {
            builder = builder.resolve_to_addrs(host, addrs);
        }
    }
    Ok(builder.build()?)
}

pub fn shared_client() -> Result<&'static Client> {
    static CLIENT: OnceLock<std::result::Result<Client, String>> = OnceLock::new();
    match CLIENT.get_or_init(|| build_client(HttpClientOpts::default()).map_err(|e| e.to_string())) {
        Ok(c) => Ok(c),
        Err(msg) => bail!("Failed to create shared HTTP client: {}", msg),
    }
}

fn format_byte_limit(max_bytes: usize) -> String {
    const MIB: usize = 1024 * 1024;
    if max_bytes >= MIB && max_bytes.is_multiple_of(MIB) {
        format!("{} MiB", max_bytes / MIB)
    } else {
        format!("{} bytes", max_bytes)
    }
}

pub async fn read_response_capped(
    resp: reqwest::Response,
    max_bytes: usize,
) -> Result<Vec<u8>> {
    read_response_capped_with_progress(resp, max_bytes, None).await
}

/// Reads at most `max_bytes` from `resp`, truncating cleanly instead of failing on large pages
/// (used by HTML/service-check classifiers that inspect response prefixes).
pub async fn read_response_prefix(mut resp: reqwest::Response, max_bytes: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(max_bytes.min(64 * 1024));
    while let Ok(Some(chunk)) = resp.chunk().await {
        let rem = max_bytes.saturating_sub(out.len());
        if rem == 0 {
            break;
        }
        out.extend_from_slice(&chunk[..chunk.len().min(rem)]);
        if out.len() >= max_bytes {
            break;
        }
    }
    out
}

const MAX_INITIAL_RESPONSE_CAPACITY: usize = 1024 * 1024;

fn initial_response_capacity(content_length: Option<u64>, max_bytes: usize) -> Result<usize> {
    if let Some(cl) = content_length {
        if cl > max_bytes as u64 {
            bail!("Response exceeds {} size limit", format_byte_limit(max_bytes));
        }
    }
    Ok(content_length
        .map(|n| (n.min(max_bytes as u64) as usize).min(MAX_INITIAL_RESPONSE_CAPACITY))
        .unwrap_or_else(|| max_bytes.min(64 * 1024)))
}

pub async fn read_response_capped_with_progress(
    mut resp: reqwest::Response,
    max_bytes: usize,
    on_progress: Option<&(dyn Fn(u8) + Send + Sync)>,
) -> Result<Vec<u8>> {
    let total = resp.content_length();
    let mut out = Vec::with_capacity(initial_response_capacity(total, max_bytes)?);
    let mut last_pct: u8 = u8::MAX;
    while let Some(chunk) = resp.chunk().await? {
        if out.len().saturating_add(chunk.len()) > max_bytes {
            bail!("Response exceeds {} size limit", format_byte_limit(max_bytes));
        }
        out.extend_from_slice(&chunk);
        if let (Some(cb), Some(total)) = (on_progress, total) {
            if total > 0 {
                let pct = ((out.len() as u128 * 100) / total as u128).min(100) as u8;
                if pct != last_pct {
                    last_pct = pct;
                    cb(pct);
                }
            }
        }
    }
    Ok(out)
}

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

fn is_blocked_resolved_ip(ip: IpAddr) -> bool {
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

#[derive(Debug, Clone)]
pub struct SafeFetchOpts<'a> {
    pub allow_http: bool,
    pub max_redirects: usize,
    pub timeout: Duration,
    pub proxy_url: Option<&'a str>,
    pub user_agent: Option<&'a str>,
}

/// Fetch an external URL with SSRF validation, manual redirect chasing (blocking HTTPS -> HTTP
/// downgrades), and per-hop DNS pinning (with IP-literal guard) when connecting directly.
pub async fn fetch_external_safe<V, H>(
    initial_url: &Url,
    opts: SafeFetchOpts<'_>,
    mut validate_url: V,
    mut build_headers: H,
) -> Result<reqwest::Response>
where
    V: FnMut(&Url) -> Result<()>,
    H: FnMut(&Url) -> HeaderMap,
{
    validate_url(initial_url)?;
    let proxy_str = opts.proxy_url.map(str::trim).filter(|s| !s.is_empty());
    let proxied_client = if let Some(proxy) = proxy_str {
        Some(
            build_client(HttpClientOpts {
                user_agent: opts.user_agent,
                timeout: Some(opts.timeout),
                proxy_url: Some(proxy),
                no_proxy: false,
                follow_redirects: false,
                allow_idle_pool: true,
                resolve_override: None,
            })
            .context("Failed to create proxied HTTP client")?,
        )
    } else {
        None
    };

    let mut current_url = initial_url.clone();
    for hop in 0..=opts.max_redirects {
        // Always resolve and validate destination IPs BEFORE issuing any request,
        // even when forwarding through a proxy, so blocked IPs fail closed.
        let addrs = resolve_and_validate_external_url(&current_url, opts.allow_http).await?;
        let client = if let Some(ref c) = proxied_client {
            c.clone()
        } else {
            let host = current_url
                .host_str()
                .ok_or_else(|| SecurityPolicyError::new("URL is missing hostname"))?;
            build_client(HttpClientOpts {
                user_agent: opts.user_agent,
                timeout: Some(opts.timeout),
                proxy_url: None,
                no_proxy: true,
                follow_redirects: false,
                allow_idle_pool: false,
                resolve_override: Some((host, &addrs)),
            })
            .context("Failed to create validated HTTP client")?
        };

        let headers = build_headers(&current_url);
        let resp = client
            .get(current_url.clone())
            .headers(headers)
            .send()
            .await?;

        if resp.status().is_redirection() {
            if hop == opts.max_redirects {
                bail!("Too many redirects while fetching external URL");
            }
            let Some(loc) = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
            else {
                return Ok(resp);
            };
            let next_url = resolve_redirect_url(&current_url, loc)?;
            validate_url(&next_url)?;
            current_url = next_url;
            continue;
        }
        return Ok(resp);
    }

    bail!("External fetch produced no response")
}

/// Try `work(None)` directly first; on non-security error, if `fallback_proxy` is non-empty,
/// retry once with `work(Some(proxy))`, preserving the original direct error if fallback also fails.
/// Never retries via proxy when `work(None)` fails with a [`SecurityPolicyError`].
pub async fn with_proxy_fallback<T, F, Fut>(
    fallback_proxy: Option<&str>,
    mut work: F,
) -> Result<T>
where
    F: FnMut(Option<String>) -> Fut,
    Fut: Future<Output = Result<T>>,
{
    let direct_err = match work(None).await {
        Ok(val) => return Ok(val),
        Err(err) => err,
    };
    if is_security_policy_error(&direct_err) {
        return Err(direct_err);
    }
    if let Some(proxy) = fallback_proxy.map(str::trim).filter(|s| !s.is_empty()) {
        if let Ok(val) = work(Some(proxy.to_string())).await {
            return Ok(val);
        }
    }
    Err(direct_err)
}

/// Format `host` and `port` as `host:port`, bracketing bare IPv6 literals (e.g. `"::1"` ->
/// `"[::1]:7890"`) while preserving already-bracketed IPv6 literals, IPv4 addresses, and hostnames.
pub fn format_host_port(host: &str, port: u16) -> String {
    let h = host.trim();
    if h.starts_with('[') && h.ends_with(']') {
        format!("{h}:{port}")
    } else if h.contains(':') {
        format!("[{h}]:{port}")
    } else {
        format!("{h}:{port}")
    }
}

/// Extract the registrable domain suffix from a hostname, recognizing common two-level public suffixes.
pub fn extract_domain_suffix(host: &str) -> String {
    const TWO_LEVEL_SUFFIXES: &[&str] = &[
        "co.uk", "org.uk", "ac.uk", "gov.uk", "me.uk",
        "com.au", "net.au", "org.au", "edu.au", "gov.au",
        "co.jp", "ne.jp", "or.jp", "ac.jp", "go.jp",
        "co.kr", "or.kr", "ne.kr",
        "com.cn", "net.cn", "org.cn", "gov.cn", "edu.cn",
        "com.br", "net.br", "org.br", "gov.br",
        "com.ua", "org.ua", "net.ua", "gov.ua",
        "com.tr", "org.tr", "net.tr", "gov.tr",
        "com.sg", "com.hk", "com.tw", "org.tw",
        "co.nz", "co.za", "co.in", "co.il",
        "com.mx", "com.ar", "spb.ru", "msk.ru",
    ];
    let clean = host.trim().trim_end_matches('.');
    let parts: Vec<&str> = clean.split('.').filter(|s| !s.is_empty()).collect();
    if parts.len() >= 3 {
        let last_two = format!(
            "{}.{}",
            parts[parts.len() - 2].to_ascii_lowercase(),
            parts[parts.len() - 1].to_ascii_lowercase()
        );
        if TWO_LEVEL_SUFFIXES.contains(&last_two.as_str()) {
            return format!(
                "{}.{}.{}",
                parts[parts.len() - 3],
                parts[parts.len() - 2],
                parts[parts.len() - 1]
            );
        }
    }
    if parts.len() >= 2 {
        format!("{}.{}", parts[parts.len() - 2], parts[parts.len() - 1])
    } else {
        clean.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_host_port_handles_ipv4_hostname_and_ipv6() {
        assert_eq!(format_host_port("127.0.0.1", 7890), "127.0.0.1:7890");
        assert_eq!(format_host_port("localhost", 9095), "localhost:9095");
        assert_eq!(format_host_port("proxy.example.com", 443), "proxy.example.com:443");
        assert_eq!(format_host_port("::1", 7890), "[::1]:7890");
        assert_eq!(format_host_port("[::1]", 7890), "[::1]:7890");
        assert_eq!(format_host_port(" 2001:db8::1 ", 8080), "[2001:db8::1]:8080");
        assert_eq!(format_host_port(" [2001:db8::1] ", 8080), "[2001:db8::1]:8080");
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
        assert_eq!(initial_response_capacity(Some(4096), 1024 * 1024).unwrap(), 4096);
        assert_eq!(initial_response_capacity(None, 4096).unwrap(), 4096);
        assert_eq!(initial_response_capacity(None, 1024 * 1024).unwrap(), 64 * 1024);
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

        let resp1 = client.get(format!("http://{addr}/big")).send().await.unwrap();
        let err = read_response_capped(resp1, 100).await.unwrap_err();
        assert!(err.to_string().contains("100 bytes"));

        let resp2 = client.get(format!("http://{addr}/ok")).send().await.unwrap();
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
}
