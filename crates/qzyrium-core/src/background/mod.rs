//! Hardened custom & subscription-header page background image validation, fetching, and sanitization.
//!
//! Security guarantees:
//! - Strict `https://` URL validation: rejects control characters (CRLF/NUL), quotes, angle brackets,
//!   backslashes, credentials, `javascript:`, `data:`, `file://`, `http://`, and >2048-char URLs.
//! - Full SSRF & DNS-rebinding protection via `resolve_and_validate_external_url` + pinned `SocketAddr`
//!   on every manual redirect hop (up to 5 redirects; no automatic redirect following).
//! - Rejects SVG / HTML / XML / script / text payloads completely (raster PNG, JPEG, WebP only).
//! - Enforces 10 MiB raw payload cap, 4096x4096 max dimensions, and 64 MiB pixel allocation cap to
//!   prevent decompression / image bombs.
//! - Decodes to raw RGBA8 pixels (preserving alpha transparency for semi-transparent backgrounds)
//!   and re-encodes as a clean, metadata-free PNG written atomically to a deterministic hex filename,
//!   eliminating polyglots, EXIF/ICC/chunk injections, and path traversal.

#[cfg(feature = "image-sanitize")]
mod blur;
mod fetch;
#[cfg(feature = "image-sanitize")]
mod sanitize;

#[cfg(feature = "image-sanitize")]
pub use blur::{
    blurred_background_cache_path, clear_background_memory_cache, render_background_bgra,
    MAX_BACKGROUND_BLUR,
};
#[cfg(feature = "image-sanitize")]
pub use fetch::download_and_sanitize_background;
pub use fetch::validate_background_url;
#[cfg(feature = "image-sanitize")]
pub use sanitize::{
    import_local_background_file_cropped, prepare_local_background_crop,
    sanitize_background_image_bytes, sanitize_background_image_bytes_cropped,
};

use crate::atomic::sha256_short_16;
use std::path::{Path, PathBuf};

pub const MAX_BACKGROUND_BYTES: usize = 10 * 1024 * 1024; // 10 MiB
pub const MAX_BACKGROUND_WIDTH: u32 = 4096;
pub const MAX_BACKGROUND_HEIGHT: u32 = 4096;
pub const MAX_BACKGROUND_DECODE_ALLOC: u64 = 64 * 1024 * 1024; // 64 MiB

/// Crop rectangle in original source image pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackgroundCropRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// Validated local image prepared for interactive cropping.
#[derive(Debug, Clone)]
pub struct PreparedBackgroundCrop {
    pub source_path: PathBuf,
    pub preview_path: PathBuf,
    pub width: u32,
    pub height: u32,
}

/// Deterministic, path-traversal-proof cache path for a remote background URL:
/// `<backgrounds_dir>/url-<sha256_16>.png`.
pub fn background_url_cache_path(url: &str, backgrounds_dir: &Path) -> PathBuf {
    backgrounds_dir.join(format!(
        "url-{}.png",
        sha256_short_16(url.trim().as_bytes())
    ))
}

/// Deterministic cache path for a user-selected custom background:
/// `<backgrounds_dir>/custom-<sha256_16>.png`.
pub fn custom_background_cache_path(sanitized_png: &[u8], backgrounds_dir: &Path) -> PathBuf {
    backgrounds_dir.join(format!("custom-{}.png", sha256_short_16(sanitized_png)))
}

#[cfg(feature = "image-sanitize")]
pub(super) fn purge_prefixed_pngs(dir: &Path, prefix: &str, keep: Option<&Path>) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if keep.is_some_and(|k| path == k) {
                continue;
            }
            if entry
                .file_name()
                .to_str()
                .is_some_and(|name| name.starts_with(prefix) && name.ends_with(".png"))
            {
                let _ = std::fs::remove_file(path);
            }
        }
    }
}
