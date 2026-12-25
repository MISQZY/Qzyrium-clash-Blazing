//! SSRF-safe DNS-pinned HTTP fetching and direct-then-proxy fallback helpers.

use super::ssrf::{is_blocked_resolved_ip, resolve_redirect_url, validate_external_url};
use super::{
    build_client, is_security_policy_error, HttpClientOpts, SecurityPolicyError, APP_USER_AGENT,
};
use anyhow::{bail, Context, Result};
use reqwest::header::HeaderMap;
use reqwest::{Client, Url};
use std::future::Future;
use std::net::SocketAddr;
use std::sync::OnceLock;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct SafeFetchOpts<'a> {
    pub allow_http: bool,
    pub max_redirects: usize,
    pub timeout: Duration,
    pub proxy_url: Option<&'a str>,
    pub user_agent: Option<&'a str>,
}

/// Custom DNS resolver rejecting loopback, private, and link-local resolved IPs so a single
/// reusable `reqwest::Client` can enforce SSRF checks on every hop without rebuilding TLS state.
struct SsrfSafeResolver;

impl reqwest::dns::Resolve for SsrfSafeResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let host = name.as_str().trim_end_matches('.').to_string();
        Box::pin(async move {
            let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), 0))
                .await
                .map_err(|e| Box::new(e) as Box<dyn std::error::Error + Send + Sync>)?
                .collect();
            if addrs.is_empty() {
                return Err(Box::new(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    format!("DNS lookup returned no addresses for {host}"),
                ))
                    as Box<dyn std::error::Error + Send + Sync>);
            }
            for addr in &addrs {
                if is_blocked_resolved_ip(addr.ip()) {
                    return Err(Box::new(SecurityPolicyError::new(format!(
                        "Resolved IP {} for {} is blocked (loopback/private/link-local)",
                        addr.ip(),
                        host
                    )))
                        as Box<dyn std::error::Error + Send + Sync>);
                }
            }
            Ok(Box::new(addrs.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

fn shared_ssrf_safe_client(timeout: Duration, user_agent: Option<&str>) -> Result<Client> {
    if user_agent.is_none() || user_agent == Some(APP_USER_AGENT) {
        static CLIENT: OnceLock<std::result::Result<Client, String>> = OnceLock::new();
        let base = CLIENT.get_or_init(|| {
            Client::builder()
                .user_agent(APP_USER_AGENT)
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .dns_resolver(std::sync::Arc::new(SsrfSafeResolver))
                .build()
                .map_err(|e| e.to_string())
        });
        return match base {
            Ok(c) => Ok(c.clone()),
            Err(msg) => bail!("Failed to create SSRF-safe HTTP client: {msg}"),
        };
    }
    let mut builder = Client::builder()
        .timeout(timeout)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .dns_resolver(std::sync::Arc::new(SsrfSafeResolver));
    if let Some(ua) = user_agent {
        builder = builder.user_agent(ua);
    }
    Ok(builder.build()?)
}

/// Fetch an external URL with SSRF validation, manual redirect chasing (blocking HTTPS -> HTTP
/// downgrades), and per-hop DNS validation (via a shared `SsrfSafeResolver` when direct).
/// When `proxy_url` is set, strict lexical/IP-literal/scheme checks still apply, but local DNS
/// lookup is skipped so ISP DNS poisoning does not break proxy fallback.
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
    let direct_client = if proxied_client.is_none() {
        Some(
            shared_ssrf_safe_client(opts.timeout, opts.user_agent)
                .context("Failed to create validated HTTP client")?,
        )
    } else {
        None
    };

    let mut current_url = initial_url.clone();
    for hop in 0..=opts.max_redirects {
        // Always enforce scheme/host/IP-literal SSRF rules even when forwarding through a proxy.
        validate_external_url(&current_url, opts.allow_http)?;
        // Never forward plaintext HTTP through a local proxy: proxy-side DNS skips
        // `SsrfSafeResolver`, and without HTTPS TLS certificate verification a DNS-rebinding
        // host could reach local loopback/metadata/LAN HTTP services.
        if proxied_client.is_some() && !current_url.scheme().eq_ignore_ascii_case("https") {
            return Err(SecurityPolicyError::new(
                "Plaintext HTTP requests are blocked when routing through a proxy (HTTPS required)",
            )
            .into());
        }
        let client = if let Some(ref c) = proxied_client {
            c
        } else {
            direct_client.as_ref().expect("direct client initialized")
        };

        let headers = build_headers(&current_url);
        let send_res = client
            .get(current_url.clone())
            .timeout(opts.timeout)
            .headers(headers)
            .send()
            .await;
        let resp = match send_res {
            Ok(r) => r,
            Err(err) => {
                // Preserve typed SecurityPolicyError emitted by SsrfSafeResolver so proxy fallback fails closed.
                let mut cur: Option<&(dyn std::error::Error + 'static)> = Some(&err);
                while let Some(e) = cur {
                    if let Some(sec) = e.downcast_ref::<SecurityPolicyError>() {
                        return Err(sec.clone().into());
                    }
                    cur = e.source();
                }
                return Err(err.into());
            }
        };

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
pub async fn with_proxy_fallback<T, F, Fut>(fallback_proxy: Option<&str>, mut work: F) -> Result<T>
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
