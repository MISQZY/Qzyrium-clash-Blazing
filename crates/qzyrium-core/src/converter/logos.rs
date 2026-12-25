use super::decode_base64_bytes;
use crate::atomic::{sha256_short_16, write_atomic};
use crate::net::{
    fetch_external_safe, read_response_capped, validate_external_url, SafeFetchOpts, APP_USER_AGENT,
};
use anyhow::{bail, Context, Result};
use reqwest::header::HeaderMap;
use reqwest::Url;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

/// Deterministic local cache path for a subscription logo URL (e.g. `<logos_dir>/<sha256_16>.<ext>`).
pub fn logo_cache_path(url: &str, logos_dir: &Path) -> PathBuf {
    let short = sha256_short_16(url.as_bytes());
    let lower = url.to_ascii_lowercase();
    let ext = if lower.starts_with("data:image/svg") || lower.contains(".svg") {
        "svg"
    } else if lower.starts_with("data:image/webp") || lower.contains(".webp") {
        "webp"
    } else if lower.starts_with("data:image/jpeg")
        || lower.starts_with("data:image/jpg")
        || lower.contains(".jpg")
        || lower.contains(".jpeg")
    {
        "jpg"
    } else if lower.starts_with("data:image/gif") || lower.contains(".gif") {
        "gif"
    } else {
        "png"
    };
    logos_dir.join(format!("{}.{}", short, ext))
}

pub(crate) fn validate_svg_payload(bytes: &[u8]) -> Result<()> {
    static RE_EVENT_HANDLER: OnceLock<regex::Regex> = OnceLock::new();
    static RE_HREF: OnceLock<regex::Regex> = OnceLock::new();
    static RE_URL_FUNC: OnceLock<regex::Regex> = OnceLock::new();
    static RE_CSS_UNSAFE: OnceLock<regex::Regex> = OnceLock::new();

    if bytes.is_empty() {
        bail!("Empty SVG payload");
    }
    let text = std::str::from_utf8(bytes).context("SVG payload is not valid UTF-8")?;
    let lower = text.to_ascii_lowercase();
    if !lower.contains("<svg")
        || lower.contains("<script")
        || lower.contains("@import")
        || lower.contains("javascript:")
        || lower.contains("<foreignobject")
        || lower.contains("<use")
        || lower.contains("<image")
        || lower.contains("<animate")
        || lower.contains("<set")
        || lower.contains("<!entity")
        || lower.contains("<iframe")
        || lower.contains("<object")
        || lower.contains("<embed")
        || lower.contains("<link")
        || lower.contains("<meta")
        || lower.contains("<handler")
        || lower.contains("&#")
        || lower.contains("href=")
        || lower.contains("xlink:href")
        || lower.contains("data:")
    {
        bail!("Rejected unsafe SVG payload");
    }
    let re_css_unsafe = RE_CSS_UNSAFE.get_or_init(|| {
        regex::Regex::new(r"(?i)(?:expression\s*\(|behavior\s*:|-moz-binding\s*:)").unwrap()
    });
    if re_css_unsafe.is_match(&lower) {
        bail!("Rejected unsafe SVG payload");
    }
    // Allow internal fragment-only `url(#id)` references (gradients, masks, clip-paths)
    // while rejecting any external/scheme/unclosed `url(...)`.
    let re_url_func = RE_URL_FUNC.get_or_init(|| regex::Regex::new(r"(?i)\burl\s*\(").unwrap());
    for m in re_url_func.find_iter(&lower) {
        let rest = &lower[m.end()..];
        let Some(close_idx) = rest.find(')') else {
            bail!("Rejected unsafe SVG payload");
        };
        let mut arg = rest[..close_idx].trim();
        if let Some(stripped) = arg
            .strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))
            .or_else(|| arg.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
        {
            arg = stripped.trim();
        }
        let Some(frag) = arg.strip_prefix('#') else {
            bail!("Rejected unsafe SVG payload");
        };
        if frag.is_empty()
            || !frag
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b':'))
        {
            bail!("Rejected unsafe SVG payload");
        }
    }
    let re_event = RE_EVENT_HANDLER
        .get_or_init(|| regex::Regex::new(r"(?i)\b(?:on[a-z]+|src)\s*=").unwrap());
    let re_href = RE_HREF
        .get_or_init(|| regex::Regex::new(r"(?i)\b(?:xlink:)?href\s*=").unwrap());
    if re_event.is_match(&lower) || re_href.is_match(&lower) {
        bail!("Rejected unsafe SVG payload");
    }
    Ok(())
}

fn payload_looks_like_svg(bytes: &[u8]) -> bool {
    let stripped = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    let trimmed = stripped
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        .map(|i| &stripped[i..])
        .unwrap_or(&[]);
    let head = std::str::from_utf8(&trimmed[..trimmed.len().min(64)])
        .unwrap_or("")
        .to_ascii_lowercase();
    head.starts_with("<svg") || head.starts_with("<?xml") || head.starts_with("<!doctype svg")
}

fn validate_logo_payload(bytes: &[u8], is_svg: bool) -> Result<()> {
    if bytes.is_empty() {
        bail!("Empty profile logo payload");
    }
    if is_svg || payload_looks_like_svg(bytes) {
        return validate_svg_payload(bytes);
    }
    let valid_magic = bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A])
        || bytes.starts_with(&[0xFF, 0xD8, 0xFF])
        || bytes.starts_with(b"GIF87a")
        || bytes.starts_with(b"GIF89a")
        || (bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP")
        || bytes.starts_with(&[0x00, 0x00, 0x01, 0x00]);
    if !valid_magic {
        bail!("Unsupported or invalid image format for profile logo");
    }
    Ok(())
}

/// Download and atomically cache a subscription logo (`https://` or `data:image/...;base64,...`).
pub async fn download_profile_logo(url: &str, logos_dir: &Path) -> Result<PathBuf> {
    const MAX_LOGO_BYTES: usize = 4 * 1024 * 1024;
    let trimmed = url.trim();
    if trimmed.is_empty() {
        bail!("Empty profile logo URL");
    }
    let dest = logo_cache_path(trimmed, logos_dir);
    if dest.exists() {
        if let Ok(meta) = std::fs::metadata(&dest) {
            if meta.len() > 0 {
                return Ok(dest);
            }
        }
    }
    let _ = std::fs::create_dir_all(logos_dir);
    let is_svg = dest
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("svg"));

    let trimmed_lower = trimmed.to_ascii_lowercase();
    let bytes: Vec<u8> = if trimmed_lower.starts_with("data:image/") {
        let rest = &trimmed["data:image/".len()..];
        let rest_lower = rest.to_ascii_lowercase();
        let Some(pos) = rest_lower.find("base64,") else {
            bail!("Unsupported data:image URI");
        };
        let b64 = &rest[pos + "base64,".len()..];
        // Reject oversized base64 payloads BEFORE allocating or decoding
        let max_b64_len = (MAX_LOGO_BYTES / 3 + 2) * 4;
        if b64.len() > max_b64_len.saturating_mul(2)
            || b64.chars().filter(|c| !c.is_whitespace()).count() > max_b64_len
        {
            bail!("Inline profile logo exceeds 4 MiB limit");
        }
        let decoded =
            decode_base64_bytes(b64).context("Invalid base64 payload in inline profile logo")?;
        if decoded.len() > MAX_LOGO_BYTES {
            bail!("Inline profile logo exceeds 4 MiB limit");
        }
        decoded
    } else if trimmed_lower.starts_with("https://") {
        let initial_url = Url::parse(trimmed).context("Invalid profile logo URL")?;
        let resp = fetch_external_safe(
            &initial_url,
            SafeFetchOpts {
                allow_http: false,
                max_redirects: 5,
                timeout: Duration::from_secs(10),
                proxy_url: None,
                user_agent: Some(APP_USER_AGENT),
            },
            |u| validate_external_url(u, false),
            |_| HeaderMap::new(),
        )
        .await?
        .error_for_status()?;
        let raw = read_response_capped(resp, MAX_LOGO_BYTES).await?;
        if raw.is_empty() {
            bail!("Profile logo size out of bounds");
        }
        raw
    } else {
        bail!("Unsupported profile logo URL scheme (only https:// and data:image/ are allowed)");
    };

    validate_logo_payload(&bytes, is_svg)?;
    let final_dest = if !is_svg && payload_looks_like_svg(&bytes) {
        dest.with_extension("svg")
    } else {
        dest
    };
    let dest_clone = final_dest.clone();
    tokio::task::spawn_blocking(move || write_atomic(&dest_clone, &bytes, false))
        .await
        .context("Logo write task panicked")??;
    Ok(final_dest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_logo_payload_blocks_malicious_svg_even_without_svg_extension() {
        let safe_svg = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M0 0h24v24H0z"/></svg>"#;
        assert!(validate_logo_payload(safe_svg, true).is_ok());
        assert!(validate_logo_payload(safe_svg, false).is_ok());

        for bad in [
            r#"<svg><use href="https://evil/a.svg#x"/></svg>"#,
            r#"<svg><image xlink:href="https://evil/a.png"/></svg>"#,
            r#"<svg><animate attributeName="href" to="javascript:alert(1)"/></svg>"#,
            r#"<svg><set attributeName="onmouseover" to="alert(1)"/></svg>"#,
            r#"<?xml version="1.0"?><!DOCTYPE svg [<!ENTITY xxe SYSTEM "file:///etc/passwd">]><svg>&xxe;</svg>"#,
            r#"<svg onmouseover = "alert(1)"><rect width="10" height="10"/></svg>"#,
            r#"<svg><a href = "https://evil.example">x</a></svg>"#,
            r#"<svg><feImage result="data:image/png;base64,AAAA"/></svg>"#,
            r#"<svg><style>@import url(https://evil.example/x.css);</style></svg>"#,
            r#"<svg><rect fill="url(https://evil.example/grad.svg#g)"/></svg>"#,
            r#"<svg><rect fill="url(javascript:alert(1))"/></svg>"#,
            r#"<svg><rect fill="url(#broken"/></svg>"#,
            r#"<svg><style>.a{width:expression(alert(1))}</style></svg>"#,
            r#"<svg><script>alert(1)</script></svg>"#,
        ] {
            assert!(
                validate_logo_payload(bad.as_bytes(), true).is_err(),
                "expected SVG to be rejected (hint=true): {bad}"
            );
            assert!(
                validate_logo_payload(bad.as_bytes(), false).is_err(),
                "expected SVG to be rejected via content sniffing (hint=false): {bad}"
            );
        }

        let figma_svg = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><style>.cls-1{fill:#fff;}</style><defs><linearGradient id="paint0_linear"><stop offset="0" stop-color="#000"/></linearGradient><clipPath id="clip0"><rect width="24" height="24"/></clipPath></defs><g clip-path="url(#clip0)"><path class="cls-1" fill="url(#paint0_linear)" d="M0 0h24v24H0z"/></g></svg>"##;
        assert!(validate_logo_payload(figma_svg, true).is_ok());
        assert!(validate_logo_payload(figma_svg, false).is_ok());
    }

    #[tokio::test]
    async fn download_profile_logo_rejects_plain_http() {
        let dir = tempfile::tempdir().unwrap();
        let err = download_profile_logo("http://example.com/logo.png", dir.path())
            .await
            .unwrap_err();
        assert!(err.to_string().contains("scheme"), "{err}");
    }

    #[tokio::test]
    async fn download_profile_logo_decodes_binary_png_and_svg_data_uris() {
        let dir = tempfile::tempdir().unwrap();
        // Minimal 1x1 transparent PNG with embedded whitespace and standard padding
        let png_uri = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAAB\nCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=";
        let png_path = download_profile_logo(png_uri, dir.path()).await.unwrap();
        assert!(png_path.is_file());
        let png_bytes = std::fs::read(&png_path).unwrap();
        assert!(png_bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]));

        // Safe SVG data URI without padding
        let svg_uri = "data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciPjwvc3ZnPg";
        let svg_path = download_profile_logo(svg_uri, dir.path()).await.unwrap();
        assert!(svg_path.is_file());
        assert_eq!(
            std::fs::read_to_string(&svg_path).unwrap(),
            r#"<svg xmlns="http://www.w3.org/2000/svg"></svg>"#
        );
    }
}
