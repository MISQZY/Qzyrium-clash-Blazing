#[cfg(feature = "image-sanitize")]
use super::background_url_cache_path;
#[cfg(feature = "image-sanitize")]
use super::sanitize::sanitize_background_image_bytes;
#[cfg(feature = "image-sanitize")]
use super::MAX_BACKGROUND_BYTES;
#[cfg(feature = "image-sanitize")]
use crate::atomic::write_atomic;
#[cfg(feature = "image-sanitize")]
use crate::net::{
    fetch_external_safe, read_response_capped, with_proxy_fallback, SafeFetchOpts, APP_USER_AGENT,
};
use crate::net::{validate_external_url, SecurityPolicyError};
use anyhow::{bail, Context, Result};
#[cfg(feature = "image-sanitize")]
use reqwest::header::{HeaderMap, HeaderValue, ACCEPT};
use reqwest::Url;
#[cfg(feature = "image-sanitize")]
use std::path::{Path, PathBuf};
#[cfg(feature = "image-sanitize")]
use std::time::Duration;

const MAX_BACKGROUND_URL_LEN: usize = 2048;
#[cfg(feature = "image-sanitize")]
const MAX_REDIRECT_HOPS: usize = 5;

/// Strictly validate a remote background image URL (from subscription header or user input).
/// Only clean, public `https://` URLs with no control characters, injection characters, or credentials pass.
pub fn validate_background_url(raw: &str) -> Result<Url> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        bail!("Background URL is empty");
    }
    if trimmed.len() > MAX_BACKGROUND_URL_LEN {
        bail!("Background URL exceeds maximum length ({MAX_BACKGROUND_URL_LEN} bytes)");
    }
    // Reject any control chars (CRLF/NUL/tabs), whitespace, or HTML/CSS/shell injection metacharacters.
    if trimmed.bytes().any(|b| {
        b <= 0x20
            || b == 0x7F
            || matches!(b, b'<' | b'>' | b'"' | b'\'' | b'`' | b'\\' | b'{' | b'}')
    }) {
        return Err(SecurityPolicyError::new(
            "Background URL contains disallowed control or injection characters",
        )
        .into());
    }

    let parsed = Url::parse(trimmed).context("Invalid background image URL")?;
    if parsed.scheme() != "https" {
        return Err(SecurityPolicyError::new("Background image URL must use https://").into());
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(SecurityPolicyError::new(
            "Background image URL must not contain embedded credentials",
        )
        .into());
    }
    // Reject obvious SVG / script extensions early (actual bytes are still decoded & re-encoded).
    let path_lower = parsed.path().to_ascii_lowercase();
    if path_lower.ends_with(".svg")
        || path_lower.ends_with(".svgz")
        || path_lower.ends_with(".html")
        || path_lower.ends_with(".htm")
        || path_lower.ends_with(".js")
        || path_lower.ends_with(".xml")
    {
        return Err(SecurityPolicyError::new(
            "Unsupported background image format (only raster PNG, JPEG, WebP are allowed)",
        )
        .into());
    }

    // Block loopback, RFC1918 private, link-local / cloud metadata, CGNAT, multicast, .local/.internal.
    validate_external_url(&parsed, false)?;
    Ok(parsed)
}

#[cfg(feature = "image-sanitize")]
fn is_allowed_content_type(ct: &str) -> bool {
    let mime = ct
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    matches!(
        mime.as_str(),
        "image/png" | "image/jpeg" | "image/jpg" | "image/webp" | "application/octet-stream"
    )
}

/// Fetch a remote `https://` background image with DNS pinning, SSRF/redirect validation,
/// strict Content-Type & size checks, and full RGBA8 PNG re-encoding sanitization.
#[cfg(feature = "image-sanitize")]
pub async fn download_and_sanitize_background(
    url: &str,
    backgrounds_dir: &Path,
    fallback_proxy: Option<&str>,
) -> Result<PathBuf> {
    let initial_url = validate_background_url(url)?;
    let dest = background_url_cache_path(initial_url.as_str(), backgrounds_dir);
    if dest.exists() {
        if let Ok(meta) = std::fs::metadata(&dest) {
            if meta.is_file() && meta.len() > 0 && (meta.len() as usize) <= MAX_BACKGROUND_BYTES * 2
            {
                return Ok(dest);
            }
        }
    }

    let bytes = with_proxy_fallback(fallback_proxy, |proxy| {
        let url = initial_url.clone();
        async move { fetch_background_bytes(&url, proxy.as_deref()).await }
    })
    .await?;

    let dest_clone = dest.clone();
    let dir_clone = backgrounds_dir.to_path_buf();
    tokio::task::spawn_blocking(move || -> Result<PathBuf> {
        let clean_png = sanitize_background_image_bytes(&bytes)?;
        std::fs::create_dir_all(&dir_clone)?;
        write_atomic(&dest_clone, &clean_png, false)?;
        Ok(dest_clone)
    })
    .await
    .context("Background image sanitization task panicked")?
}

#[cfg(feature = "image-sanitize")]
async fn fetch_background_bytes(initial_url: &Url, proxy_url: Option<&str>) -> Result<Vec<u8>> {
    let resp = fetch_external_safe(
        initial_url,
        SafeFetchOpts {
            allow_http: false,
            max_redirects: MAX_REDIRECT_HOPS,
            timeout: Duration::from_secs(20),
            proxy_url,
            user_agent: Some(APP_USER_AGENT),
        },
        |u| validate_background_url(u.as_str()).map(|_| ()),
        |_| {
            let mut h = HeaderMap::new();
            h.insert(
                ACCEPT,
                HeaderValue::from_static("image/png, image/webp, image/jpeg"),
            );
            h
        },
    )
    .await?
    .error_for_status()?;

    if let Some(ct) = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
    {
        validate_background_content_type(ct)?;
    }
    read_response_capped(resp, MAX_BACKGROUND_BYTES).await
}

#[cfg(feature = "image-sanitize")]
fn validate_background_content_type(ct: &str) -> Result<()> {
    if !is_allowed_content_type(ct) {
        return Err(SecurityPolicyError::new(format!(
            "Rejected unsafe background Content-Type: {ct}"
        ))
        .into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_all_injection_and_ssrf_urls() {
        let bad_urls = [
            "",
            "   ",
            "http://example.com/bg.png",
            "javascript:alert(1)",
            "data:image/png;base64,iVBORw0KGgo=",
            "file:///C:/Windows/System32/cmd.exe",
            "https://example.com/bg.png\r\nX-Injected: true",
            "https://example.com/bg.png\nfoo",
            "https://example.com/bg.png\" onclick=\"alert(1)",
            "https://example.com/bg.png'><script>alert(1)</script>",
            "https://user:pass@example.com/bg.png",
            "https://example.com/evil.svg",
            "https://example.com/page.html",
            "https://127.0.0.1/bg.png",
            "https://localhost/bg.png",
            "https://169.254.169.254/latest/meta-data/",
            "https://192.168.1.1/bg.png",
            "https://10.0.0.1/bg.png",
            "https://[::1]/bg.png",
            "https://internal.local/bg.png",
        ];
        for url in bad_urls {
            assert!(
                validate_background_url(url).is_err(),
                "Expected URL to be rejected: {url:?}"
            );
        }

        assert!(validate_background_url("https://cdn.example.com/wallpapers/emerald.png").is_ok());
        assert!(validate_background_url("https://cdn.example.com/img?id=42&fmt=webp").is_ok());
    }

    #[test]
    fn policy_rejections_return_security_policy_error_to_prevent_proxy_retry() {
        use crate::net::is_security_policy_error;

        for url in [
            "http://example.com/bg.png",
            "https://user:pass@example.com/bg.png",
            "https://example.com/evil.svg",
            "https://example.com/page.html",
            "https://127.0.0.1/bg.png",
        ] {
            let err = validate_background_url(url).unwrap_err();
            assert!(
                is_security_policy_error(&err),
                "expected SecurityPolicyError for {url}, got {err:#}"
            );
        }

        #[cfg(feature = "image-sanitize")]
        {
            for ct in [
                "image/svg+xml",
                "text/html; charset=utf-8",
                "application/javascript",
            ] {
                let err = validate_background_content_type(ct).unwrap_err();
                assert!(
                    is_security_policy_error(&err),
                    "expected SecurityPolicyError for Content-Type {ct}, got {err:#}"
                );
            }
            assert!(validate_background_content_type("image/png").is_ok());
            assert!(validate_background_content_type("image/webp; charset=binary").is_ok());
        }
    }
}
