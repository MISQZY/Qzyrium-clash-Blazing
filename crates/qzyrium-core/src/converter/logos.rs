use crate::atomic::{sha256_short_16, write_atomic};
use crate::net::{
    fetch_external_safe, read_response_capped, validate_external_url, SafeFetchOpts, APP_USER_AGENT,
};
use anyhow::{bail, Context, Result};
use base64::{engine::general_purpose, Engine};
use reqwest::header::HeaderMap;
use reqwest::Url;
use std::path::{Path, PathBuf};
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

fn validate_logo_payload(bytes: &[u8], is_svg: bool) -> Result<()> {
    if bytes.is_empty() {
        bail!("Empty profile logo payload");
    }
    if is_svg {
        let text = std::str::from_utf8(bytes).context("SVG profile logo is not valid UTF-8")?;
        let lower = text.to_ascii_lowercase();
        if !lower.contains("<svg")
            || lower.contains("<script")
            || lower.contains("javascript:")
            || lower.contains("<foreignobject")
            || lower.contains("onload=")
            || lower.contains("onerror=")
            || lower.contains("onclick=")
        {
            bail!("Rejected unsafe SVG profile logo");
        }
        return Ok(());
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

/// Download and atomically cache a subscription logo (`https://`, `http://`, or `data:image/...;base64,...`).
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

    let bytes: Vec<u8> = if let Some(rest) = trimmed.strip_prefix("data:image/") {
        let Some((_, b64)) = rest.split_once("base64,") else {
            bail!("Unsupported data:image URI");
        };
        // Reject oversized base64 payloads BEFORE allocating or decoding
        let max_b64_len = (MAX_LOGO_BYTES / 3 + 2) * 4;
        if b64.len() > max_b64_len.saturating_mul(2) {
            bail!("Inline profile logo exceeds 4 MiB limit");
        }
        let cleaned: String = b64.chars().filter(|c| !c.is_whitespace()).collect();
        if cleaned.len() > max_b64_len {
            bail!("Inline profile logo exceeds 4 MiB limit");
        }
        let decoded = general_purpose::STANDARD
            .decode(cleaned.as_bytes())
            .or_else(|_| {
                general_purpose::STANDARD_NO_PAD
                    .decode(cleaned.trim_end_matches('=').as_bytes())
            })?;
        if decoded.len() > MAX_LOGO_BYTES {
            bail!("Inline profile logo exceeds 4 MiB limit");
        }
        decoded
    } else if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
        let initial_url = Url::parse(trimmed).context("Invalid profile logo URL")?;
        let resp = fetch_external_safe(
            &initial_url,
            SafeFetchOpts {
                allow_http: true,
                max_redirects: 5,
                timeout: Duration::from_secs(10),
                proxy_url: None,
                user_agent: Some(APP_USER_AGENT),
            },
            |u| validate_external_url(u, true),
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
        bail!("Unsupported profile logo URL scheme");
    };

    validate_logo_payload(&bytes, is_svg)?;
    let dest_clone = dest.clone();
    tokio::task::spawn_blocking(move || write_atomic(&dest_clone, &bytes, false))
        .await
        .context("Logo write task panicked")??;
    Ok(dest)
}
