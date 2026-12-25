//! Shared HTTP client construction, SSRF-safe DNS-pinned fetching, capped response
//! streaming, and direct-then-proxy fallback helpers.

mod fetch;
mod ssrf;
#[cfg(test)]
mod tests;

pub use fetch::{fetch_external_safe, with_proxy_fallback, SafeFetchOpts};
pub(crate) use ssrf::resolve_redirect_url;
pub use ssrf::{
    is_blocked_ip, is_fake_ip, resolve_and_validate_external_url, validate_external_open_url,
    validate_external_url,
};

use anyhow::{bail, Result};
use reqwest::Client;
use std::net::{IpAddr, SocketAddr};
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
    match CLIENT.get_or_init(|| build_client(HttpClientOpts::default()).map_err(|e| e.to_string()))
    {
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

pub async fn read_response_capped(resp: reqwest::Response, max_bytes: usize) -> Result<Vec<u8>> {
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
            bail!(
                "Response exceeds {} size limit",
                format_byte_limit(max_bytes)
            );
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
            bail!(
                "Response exceeds {} size limit",
                format_byte_limit(max_bytes)
            );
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
        "co.uk", "org.uk", "ac.uk", "gov.uk", "me.uk", "com.au", "net.au", "org.au", "edu.au",
        "gov.au", "co.jp", "ne.jp", "or.jp", "ac.jp", "go.jp", "co.kr", "or.kr", "ne.kr", "com.cn",
        "net.cn", "org.cn", "gov.cn", "edu.cn", "com.br", "net.br", "org.br", "gov.br", "com.ua",
        "org.ua", "net.ua", "gov.ua", "com.tr", "org.tr", "net.tr", "gov.tr", "com.sg", "com.hk",
        "com.tw", "org.tw", "co.nz", "co.za", "co.in", "co.il", "com.mx", "com.ar", "spb.ru",
        "msk.ru",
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
