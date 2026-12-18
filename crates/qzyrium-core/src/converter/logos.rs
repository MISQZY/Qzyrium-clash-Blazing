use crate::atomic::write_atomic;
use anyhow::{bail, Context, Result};
use base64::{engine::general_purpose, Engine};
use reqwest::Url;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Deterministic local cache path for a subscription logo URL (e.g. `<logos_dir>/<sha256_16>.<ext>`).
pub fn logo_cache_path(url: &str, logos_dir: &Path) -> PathBuf {
    let mut hasher = Sha256::new();
    hasher.update(url.as_bytes());
    let hash = hex::encode(hasher.finalize());
    let short = &hash[..16];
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
        let mut current_url = initial_url.clone();
        let mut final_resp = None;
        for hop in 0..=5 {
            let addrs =
                crate::profile_manager::resolve_and_validate_external_url(&current_url, true)
                    .await?;
            let mut builder = reqwest::Client::builder()
                .timeout(Duration::from_secs(10))
                .redirect(reqwest::redirect::Policy::none())
                .no_proxy()
                .user_agent(format!("Qzyrium-clash/{}", env!("CARGO_PKG_VERSION")));
            if let Some(host) = current_url.host_str() {
                if host
                    .trim_matches(['[', ']'])
                    .parse::<std::net::IpAddr>()
                    .is_err()
                {
                    builder = builder.resolve_to_addrs(host, &addrs);
                }
            }
            let client = builder
                .build()
                .context("Failed to create profile logo HTTP client")?;
            let resp = client.get(current_url.clone()).send().await?;
            if resp.status().is_redirection() {
                if hop == 5 {
                    bail!("Too many redirects while fetching profile logo");
                }
                let Some(loc) = resp
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|v| v.to_str().ok())
                else {
                    final_resp = Some(resp);
                    break;
                };
                let next_url = current_url
                    .join(loc)
                    .context("Invalid redirect URL in profile logo response")?;
                if initial_url.scheme() == "https" && next_url.scheme() == "http" {
                    bail!("Refused insecure HTTPS to HTTP redirect for profile logo");
                }
                current_url = next_url;
                continue;
            }
            final_resp = Some(resp);
            break;
        }
        let mut resp = final_resp
            .context("Missing profile logo HTTP response")?
            .error_for_status()?;
        if resp
            .content_length()
            .is_some_and(|n| n as usize > MAX_LOGO_BYTES)
        {
            bail!("Profile logo size out of bounds");
        }
        let mut raw = Vec::new();
        while let Some(chunk) = resp.chunk().await? {
            if raw.len().saturating_add(chunk.len()) > MAX_LOGO_BYTES {
                bail!("Profile logo size out of bounds");
            }
            raw.extend_from_slice(&chunk);
        }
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
