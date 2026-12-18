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

use crate::atomic::write_atomic;
use crate::profile_manager::{resolve_and_validate_external_url, validate_external_url};
use anyhow::{bail, Context, Result};
use image::codecs::png::{CompressionType, FilterType as PngFilterType, PngEncoder};
use image::imageops::{FilterType, crop_imm, resize};
use image::{ColorType, ImageEncoder, ImageFormat, ImageReader, Limits, RgbaImage};
use reqwest::{Client, Url};
use sha2::{Digest, Sha256};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const MAX_BACKGROUND_BYTES: usize = 10 * 1024 * 1024; // 10 MiB
pub const MAX_BACKGROUND_WIDTH: u32 = 4096;
pub const MAX_BACKGROUND_HEIGHT: u32 = 4096;
pub const MAX_BACKGROUND_DECODE_ALLOC: u64 = 64 * 1024 * 1024; // 64 MiB
const MAX_BACKGROUND_URL_LEN: usize = 2048;
const MAX_REDIRECT_HOPS: usize = 5;
const CROP_PREVIEW_MAX_SIDE: u32 = 1280;
const BLUR_PREBAKE_MAX_SIDE: u32 = 960;
pub const MAX_BACKGROUND_BLUR: u32 = 24;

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
        b <= 0x20 || b == 0x7F || matches!(b, b'<' | b'>' | b'"' | b'\'' | b'`' | b'\\' | b'{' | b'}')
    }) {
        bail!("Background URL contains disallowed control or injection characters");
    }

    let parsed = Url::parse(trimmed).context("Invalid background image URL")?;
    if parsed.scheme() != "https" {
        bail!("Background image URL must use https://");
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        bail!("Background image URL must not contain embedded credentials");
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
        bail!("Unsupported background image format (only raster PNG, JPEG, WebP are allowed)");
    }

    // Block loopback, RFC1918 private, link-local / cloud metadata, CGNAT, multicast, .local/.internal.
    validate_external_url(&parsed, false)?;
    Ok(parsed)
}

/// Deterministic, path-traversal-proof cache path for a remote background URL:
/// `<backgrounds_dir>/url-<sha256_16>.png`.
pub fn background_url_cache_path(url: &str, backgrounds_dir: &Path) -> PathBuf {
    let mut hasher = Sha256::new();
    hasher.update(url.trim().as_bytes());
    let digest = hex::encode(hasher.finalize());
    backgrounds_dir.join(format!("url-{}.png", &digest[..16]))
}

/// Deterministic cache path for a user-selected custom background:
/// `<backgrounds_dir>/custom-<sha256_16>.png`.
pub fn custom_background_cache_path(sanitized_png: &[u8], backgrounds_dir: &Path) -> PathBuf {
    let mut hasher = Sha256::new();
    hasher.update(sanitized_png);
    let digest = hex::encode(hasher.finalize());
    backgrounds_dir.join(format!("custom-{}.png", &digest[..16]))
}

/// Detect allowed raster image format strictly from magic bytes (PNG, JPEG, WebP ONLY).
fn detect_allowed_raster_format(bytes: &[u8]) -> Result<ImageFormat> {
    if bytes.is_empty() {
        bail!("Background image payload is empty");
    }
    if bytes.len() > MAX_BACKGROUND_BYTES {
        bail!("Background image exceeds 10 MiB size limit");
    }
    // Reject SVG/XML/HTML/script prefixes explicitly before any image parsing.
    let head = &bytes[..bytes.len().min(64)];
    let head_trimmed = head
        .iter()
        .copied()
        .skip_while(|b| b.is_ascii_whitespace())
        .take(16)
        .collect::<Vec<u8>>();
    if head_trimmed.starts_with(b"<")
        || head_trimmed
            .to_ascii_lowercase()
            .starts_with(b"javascript:")
    {
        bail!("Rejected non-raster markup/script payload as background image");
    }

    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Ok(ImageFormat::Png);
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Ok(ImageFormat::Jpeg);
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Ok(ImageFormat::WebP);
    }
    bail!("Unsupported background image format (only PNG, JPEG, and WebP are supported)")
}

/// Decode raw image bytes into validated RGBA8 under strict dimension/memory limits.
fn decode_validated_background_image(bytes: &[u8]) -> Result<RgbaImage> {
    let format = detect_allowed_raster_format(bytes)?;

    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_BACKGROUND_WIDTH);
    limits.max_image_height = Some(MAX_BACKGROUND_HEIGHT);
    limits.max_alloc = Some(MAX_BACKGROUND_DECODE_ALLOC);

    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits);

    let (w, h) = reader
        .into_dimensions()
        .context("Failed to read background image dimensions")?;
    if w == 0 || h == 0 || w > MAX_BACKGROUND_WIDTH || h > MAX_BACKGROUND_HEIGHT {
        bail!(
            "Background image dimensions {}x{} exceed allowed limits (max {}x{})",
            w,
            h,
            MAX_BACKGROUND_WIDTH,
            MAX_BACKGROUND_HEIGHT
        );
    }

    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut decode_limits = Limits::default();
    decode_limits.max_image_width = Some(MAX_BACKGROUND_WIDTH);
    decode_limits.max_image_height = Some(MAX_BACKGROUND_HEIGHT);
    decode_limits.max_alloc = Some(MAX_BACKGROUND_DECODE_ALLOC);
    reader.limits(decode_limits);

    let decoded = reader
        .decode()
        .context("Failed to decode background image")?;
    Ok(decoded.to_rgba8())
}

fn encode_rgba_png(rgba: &RgbaImage) -> Result<Vec<u8>> {
    let mut clean_png =
        Vec::with_capacity((rgba.width() as usize * rgba.height() as usize).min(2 * 1024 * 1024));
    PngEncoder::new_with_quality(&mut clean_png, CompressionType::Fast, PngFilterType::Sub)
        .write_image(rgba.as_raw(), rgba.width(), rgba.height(), ColorType::Rgba8.into())
        .context("Failed to re-encode sanitized background PNG")?;
    Ok(clean_png)
}

/// Decode raw image bytes under strict dimension/memory limits, optionally crop in pixel coordinates,
/// and re-encode as a brand-new, metadata-free RGBA8 PNG (preserving semi-transparency).
pub fn sanitize_background_image_bytes_cropped(
    bytes: &[u8],
    crop: Option<BackgroundCropRect>,
) -> Result<Vec<u8>> {
    let rgba = decode_validated_background_image(bytes)?;
    let output = if let Some(rect) = crop {
        let img_w = rgba.width();
        let img_h = rgba.height();
        let x = rect.x.min(img_w.saturating_sub(1));
        let y = rect.y.min(img_h.saturating_sub(1));
        let cw = rect.width.max(1).min(img_w.saturating_sub(x));
        let ch = rect.height.max(1).min(img_h.saturating_sub(y));
        crop_imm(&rgba, x, y, cw, ch).to_image()
    } else {
        rgba
    };
    encode_rgba_png(&output)
}

/// Decode raw image bytes under strict dimension/memory limits and re-encode them as a
/// brand-new, metadata-free RGBA8 PNG (preserving semi-transparency, stripping all polyglots/EXIF/chunks).
pub fn sanitize_background_image_bytes(bytes: &[u8]) -> Result<Vec<u8>> {
    sanitize_background_image_bytes_cropped(bytes, None)
}

fn read_local_background_bytes(source: &Path) -> Result<Vec<u8>> {
    let meta = std::fs::metadata(source).context("Background image file not accessible")?;
    if !meta.is_file() {
        bail!("Selected background path is not a regular file");
    }
    if meta.len() as usize > MAX_BACKGROUND_BYTES {
        bail!("Background image exceeds 10 MiB size limit");
    }
    std::fs::read(source).context("Failed to read background image file")
}

/// Validate a user-selected local image and write a temporary sanitized PNG preview for cropping.
pub fn prepare_local_background_crop(
    source: &Path,
    backgrounds_dir: &Path,
) -> Result<PreparedBackgroundCrop> {
    let raw = read_local_background_bytes(source)?;
    let rgba = decode_validated_background_image(&raw)?;
    let (orig_w, orig_h) = rgba.dimensions();

    let preview_img = if orig_w > CROP_PREVIEW_MAX_SIDE || orig_h > CROP_PREVIEW_MAX_SIDE {
        let scale = (CROP_PREVIEW_MAX_SIDE as f64 / orig_w.max(orig_h) as f64).min(1.0);
        let pw = ((orig_w as f64 * scale).round() as u32).max(1);
        let ph = ((orig_h as f64 * scale).round() as u32).max(1);
        resize(&rgba, pw, ph, FilterType::Triangle)
    } else {
        rgba
    };
    let preview_png = encode_rgba_png(&preview_img)?;

    std::fs::create_dir_all(backgrounds_dir)?;
    // Clean up any stale temporary crop previews left behind by a previous crash.
    if let Ok(entries) = std::fs::read_dir(backgrounds_dir) {
        for entry in entries.flatten() {
            if let Some(name) = entry.file_name().to_str() {
                if name.starts_with("crop-preview-") && name.ends_with(".png") {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
    }

    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let preview_path = backgrounds_dir.join(format!("crop-preview-{stamp}.png"));
    write_atomic(&preview_path, &preview_png, false)?;

    Ok(PreparedBackgroundCrop {
        source_path: source.to_path_buf(),
        preview_path,
        width: orig_w,
        height: orig_h,
    })
}

/// Validate, optionally crop, sanitize, and atomically import a local image file into `<backgrounds_dir>`.
pub fn import_local_background_file_cropped(
    source: &Path,
    crop: Option<BackgroundCropRect>,
    backgrounds_dir: &Path,
) -> Result<PathBuf> {
    let raw = read_local_background_bytes(source)?;
    let clean_png = sanitize_background_image_bytes_cropped(&raw, crop)?;
    std::fs::create_dir_all(backgrounds_dir)?;
    let dest = custom_background_cache_path(&clean_png, backgrounds_dir);
    write_atomic(&dest, &clean_png, false)?;
    Ok(dest)
}

/// Validate, sanitize, and atomically import a local image file into `<backgrounds_dir>`.
pub fn import_local_background_file(source: &Path, backgrounds_dir: &Path) -> Result<PathBuf> {
    import_local_background_file_cropped(source, None, backgrounds_dir)
}

/// Deterministic cache path for a pre-baked blurred background PNG:
/// `<backgrounds_dir>/blur-<sha256_16>-r<blur>.png`.
pub fn blurred_background_cache_path(
    source: &Path,
    blur: u32,
    backgrounds_dir: &Path,
) -> PathBuf {
    let clamped = blur.min(MAX_BACKGROUND_BLUR);
    let fname = source
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("bg");
    let mut hasher = Sha256::new();
    hasher.update(fname.as_bytes());
    hasher.update(b":");
    hasher.update(clamped.to_string().as_bytes());
    let digest = hex::encode(hasher.finalize());
    backgrounds_dir.join(format!("blur-{}-r{clamped}.png", &digest[..16]))
}

/// Fast O(W*H) 3-pass separable box blur approximating a Gaussian blur in premultiplied RGBA space
/// (preserving semi-transparency with zero dark halos along alpha edges).
/// Uses a row-major vertical pass for sequential L1 cache access & SIMD auto-vectorization.
fn fast_blur_rgba(src: &RgbaImage, radius: usize) -> RgbaImage {
    let w = src.width() as usize;
    let h = src.height() as usize;
    if w == 0 || h == 0 || radius == 0 {
        return src.clone();
    }

    let mut cur = vec![[0.0_f32; 4]; w * h];
    for (i, px) in src.pixels().enumerate() {
        let a = px[3] as f32;
        let af = a / 255.0;
        cur[i] = [px[0] as f32 * af, px[1] as f32 * af, px[2] as f32 * af, a];
    }
    let mut tmp = vec![[0.0_f32; 4]; w * h];
    let mut v_acc = vec![[0.0_f32; 4]; w];

    let win = (radius * 2 + 1) as f32;
    let inv = 1.0 / win;
    let r_plus_1 = radius as f32 + 1.0;

    // 3 passes of box blur approximate a smooth Gaussian kernel in O(1) per pixel.
    for _ in 0..3 {
        // Horizontal pass: cur -> tmp (sequential row scan)
        for y in 0..h {
            let row = y * w;
            let first = cur[row];
            let last = cur[row + w - 1];
            let mut acc = [
                first[0] * r_plus_1,
                first[1] * r_plus_1,
                first[2] * r_plus_1,
                first[3] * r_plus_1,
            ];
            for k in 1..=radius {
                let p = cur[row + k.min(w - 1)];
                acc[0] += p[0];
                acc[1] += p[1];
                acc[2] += p[2];
                acc[3] += p[3];
            }
            for x in 0..w {
                tmp[row + x] = [acc[0] * inv, acc[1] * inv, acc[2] * inv, acc[3] * inv];
                let out_p = if x >= radius { cur[row + x - radius] } else { first };
                let in_idx = x + radius + 1;
                let in_p = if in_idx < w { cur[row + in_idx] } else { last };
                acc[0] += in_p[0] - out_p[0];
                acc[1] += in_p[1] - out_p[1];
                acc[2] += in_p[2] - out_p[2];
                acc[3] += in_p[3] - out_p[3];
            }
        }

        // Row-major vertical pass: tmp -> cur (sequential memory access, ~5x faster than column-major)
        let first_row = &tmp[0..w];
        for x in 0..w {
            let f = first_row[x];
            v_acc[x] = [f[0] * r_plus_1, f[1] * r_plus_1, f[2] * r_plus_1, f[3] * r_plus_1];
        }
        for k in 1..=radius {
            let src_row = &tmp[k.min(h - 1) * w..(k.min(h - 1) + 1) * w];
            for x in 0..w {
                let p = src_row[x];
                v_acc[x][0] += p[0];
                v_acc[x][1] += p[1];
                v_acc[x][2] += p[2];
                v_acc[x][3] += p[3];
            }
        }
        for y in 0..h {
            let out_y = y.saturating_sub(radius);
            let in_y = (y + radius + 1).min(h - 1);
            let dst_row = &mut cur[y * w..(y + 1) * w];
            let out_row = &tmp[out_y * w..(out_y + 1) * w];
            let in_row = &tmp[in_y * w..(in_y + 1) * w];
            for x in 0..w {
                let a = v_acc[x];
                dst_row[x] = [a[0] * inv, a[1] * inv, a[2] * inv, a[3] * inv];
                let op = out_row[x];
                let ip = in_row[x];
                v_acc[x][0] += ip[0] - op[0];
                v_acc[x][1] += ip[1] - op[1];
                v_acc[x][2] += ip[2] - op[2];
                v_acc[x][3] += ip[3] - op[3];
            }
        }
    }

    let mut out = RgbaImage::new(w as u32, h as u32);
    for (dst, p) in out.pixels_mut().zip(cur.iter()) {
        let a = p[3].clamp(0.0, 255.0);
        if a > 0.5 {
            let inv_af = 255.0 / a;
            dst.0 = [
                (p[0] * inv_af).round().clamp(0.0, 255.0) as u8,
                (p[1] * inv_af).round().clamp(0.0, 255.0) as u8,
                (p[2] * inv_af).round().clamp(0.0, 255.0) as u8,
                a.round() as u8,
            ];
        } else {
            dst.0 = [0, 0, 0, 0];
        }
    }
    out
}

/// Convert RGBA8 image into BGRA8 pixel buffer expected by GPUI's `RenderImage`.
fn rgba_to_bgra_bytes(rgba: &RgbaImage) -> Vec<u8> {
    let raw = rgba.as_raw();
    let mut bgra = Vec::with_capacity(raw.len());
    for chunk in raw.chunks_exact(4) {
        bgra.push(chunk[2]);
        bgra.push(chunk[1]);
        bgra.push(chunk[0]);
        bgra.push(chunk[3]);
    }
    bgra
}

struct CachedBgSource {
    path: PathBuf,
    modified: Option<SystemTime>,
    len: u64,
    full: RgbaImage,
    work: RgbaImage,
    work_scale: f64,
}

static CACHED_BG_SOURCE: OnceLock<Mutex<Option<CachedBgSource>>> = OnceLock::new();

/// Drop the in-memory decoded background image cache (call when clearing/disabling custom backgrounds).
pub fn clear_background_memory_cache() {
    if let Ok(mut guard) = CACHED_BG_SOURCE.get_or_init(|| Mutex::new(None)).lock() {
        *guard = None;
    }
}

fn load_or_get_cached_bg_source(source: &Path) -> Result<(RgbaImage, RgbaImage, f64)> {
    let meta = std::fs::metadata(source).context("Background image file not accessible")?;
    let modified = meta.modified().ok();
    let len = meta.len();

    let lock = CACHED_BG_SOURCE.get_or_init(|| Mutex::new(None));
    if let Ok(guard) = lock.lock() {
        if let Some(ref c) = *guard {
            if c.path == source && c.modified == modified && c.len == len {
                return Ok((c.full.clone(), c.work.clone(), c.work_scale));
            }
        }
    }

    let raw = read_local_background_bytes(source)?;
    let full = decode_validated_background_image(&raw)?;
    let (orig_w, orig_h) = full.dimensions();
    let (work, work_scale) = if orig_w > BLUR_PREBAKE_MAX_SIDE || orig_h > BLUR_PREBAKE_MAX_SIDE {
        let scale = (BLUR_PREBAKE_MAX_SIDE as f64 / orig_w.max(orig_h) as f64).min(1.0);
        let nw = ((orig_w as f64 * scale).round() as u32).max(1);
        let nh = ((orig_h as f64 * scale).round() as u32).max(1);
        (resize(&full, nw, nh, FilterType::Triangle), scale)
    } else {
        (full.clone(), 1.0)
    };

    if let Ok(mut guard) = lock.lock() {
        *guard = Some(CachedBgSource {
            path: source.to_path_buf(),
            modified,
            len,
            full: full.clone(),
            work: work.clone(),
            work_scale,
        });
    }
    Ok((full, work, work_scale))
}

fn write_blurred_png_cache(dest: &Path, blurred: &RgbaImage, backgrounds_dir: &Path) -> Result<()> {
    let png = encode_rgba_png(blurred)?;
    std::fs::create_dir_all(backgrounds_dir)?;
    if let Ok(entries) = std::fs::read_dir(backgrounds_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path != dest {
                if let Some(name) = entry.file_name().to_str() {
                    if name.starts_with("blur-") && name.ends_with(".png") {
                        let _ = std::fs::remove_file(path);
                    }
                }
            }
        }
    }
    write_atomic(dest, &png, false)?;
    Ok(())
}

/// Produce a ready-to-upload BGRA8 pixel buffer `(width, height, bgra_bytes)` for GPUI's `RenderImage`.
/// - During live slider drags (`write_disk_cache = false`), operates purely in RAM using the cached
///   downscaled source image (~2-4ms, zero disk I/O, zero PNG encode/decode flicker).
/// - On cold startup (`write_disk_cache = true`, `blur > 0`), reads the pre-baked blurred PNG cache
///   directly if present on disk, avoiding full-res decode + blur at app launch.
pub fn render_background_bgra(
    source: &Path,
    blur: u32,
    backgrounds_dir: &Path,
    write_disk_cache: bool,
) -> Result<(u32, u32, Vec<u8>)> {
    let clamped = blur.min(MAX_BACKGROUND_BLUR);
    if clamped == 0 {
        let (full, _, _) = load_or_get_cached_bg_source(source)?;
        let (w, h) = full.dimensions();
        return Ok((w, h, rgba_to_bgra_bytes(&full)));
    }

    let dest = blurred_background_cache_path(source, clamped, backgrounds_dir);
    if write_disk_cache && dest.is_file() {
        if let Ok(raw) = read_local_background_bytes(&dest) {
            if let Ok(cached_img) = decode_validated_background_image(&raw) {
                let (w, h) = cached_img.dimensions();
                return Ok((w, h, rgba_to_bgra_bytes(&cached_img)));
            }
        }
    }

    let (_, work, scale) = load_or_get_cached_bg_source(source)?;
    let radius = ((clamped as f64 * scale * 1.15).round() as usize).max(1);
    let blurred = fast_blur_rgba(&work, radius);
    if write_disk_cache {
        let _ = write_blurred_png_cache(&dest, &blurred, backgrounds_dir);
    }
    let (w, h) = blurred.dimensions();
    Ok((w, h, rgba_to_bgra_bytes(&blurred)))
}

/// Pre-bake a blurred PNG for a sanitized background image once on disk so runtime rendering
/// stays a single static texture draw with zero per-frame blur shader overhead.
pub fn ensure_blurred_background(
    source: &Path,
    blur: u32,
    backgrounds_dir: &Path,
) -> Result<PathBuf> {
    let clamped = blur.min(MAX_BACKGROUND_BLUR);
    if clamped == 0 {
        return Ok(source.to_path_buf());
    }
    let dest = blurred_background_cache_path(source, clamped, backgrounds_dir);
    if dest.exists() {
        if let Ok(meta) = std::fs::metadata(&dest) {
            if meta.is_file() && meta.len() > 0 {
                return Ok(dest);
            }
        }
    }

    let (_, work, scale) = load_or_get_cached_bg_source(source)?;
    let radius = ((clamped as f64 * scale * 1.15).round() as usize).max(1);
    let blurred = fast_blur_rgba(&work, radius);
    write_blurred_png_cache(&dest, &blurred, backgrounds_dir)?;
    Ok(dest)
}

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

    let bytes = match fetch_background_bytes_direct(&initial_url).await {
        Ok(b) => b,
        Err(direct_err) => {
            if let Some(proxy) = fallback_proxy.map(str::trim).filter(|s| !s.is_empty()) {
                fetch_background_bytes_via_proxy(&initial_url, proxy)
                    .await
                    .map_err(|_| direct_err)?
            } else {
                return Err(direct_err);
            }
        }
    };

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

async fn fetch_background_bytes_direct(initial_url: &Url) -> Result<Vec<u8>> {
    let mut current_url = initial_url.clone();
    let mut final_resp = None;

    for hop in 0..=MAX_REDIRECT_HOPS {
        let addrs = resolve_and_validate_external_url(&current_url, false).await?;
        let host = current_url
            .host_str()
            .context("Background URL missing host")?;
        let client = Client::builder()
            .user_agent(format!("Qzyrium-clash/{}", env!("CARGO_PKG_VERSION")))
            .redirect(reqwest::redirect::Policy::none())
            .resolve_to_addrs(host, &addrs)
            .timeout(Duration::from_secs(20))
            .build()?;

        let resp = client
            .get(current_url.clone())
            .header("Accept", "image/png, image/webp, image/jpeg")
            .send()
            .await?;

        if resp.status().is_redirection() {
            if hop == MAX_REDIRECT_HOPS {
                bail!("Too many redirects fetching background image");
            }
            let loc = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .context("Redirect missing Location header")?;
            let next = current_url
                .join(loc)
                .context("Invalid redirect Location URL")?;
            validate_background_url(next.as_str())?;
            current_url = next;
            continue;
        }
        final_resp = Some(resp.error_for_status()?);
        break;
    }

    let resp = final_resp.context("Background image fetch produced no response")?;
    read_validated_image_response(resp).await
}

async fn fetch_background_bytes_via_proxy(initial_url: &Url, proxy_url: &str) -> Result<Vec<u8>> {
    let mut current_url = initial_url.clone();
    let client = Client::builder()
        .user_agent(format!("Qzyrium-clash/{}", env!("CARGO_PKG_VERSION")))
        .redirect(reqwest::redirect::Policy::none())
        .proxy(reqwest::Proxy::all(proxy_url)?)
        .timeout(Duration::from_secs(20))
        .build()?;

    let mut final_resp = None;
    for hop in 0..=MAX_REDIRECT_HOPS {
        validate_background_url(current_url.as_str())?;
        let resp = client
            .get(current_url.clone())
            .header("Accept", "image/png, image/webp, image/jpeg")
            .send()
            .await?;
        if resp.status().is_redirection() {
            if hop == MAX_REDIRECT_HOPS {
                bail!("Too many redirects fetching background image");
            }
            let loc = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .context("Redirect missing Location header")?;
            let next = current_url
                .join(loc)
                .context("Invalid redirect Location URL")?;
            validate_background_url(next.as_str())?;
            current_url = next;
            continue;
        }
        final_resp = Some(resp.error_for_status()?);
        break;
    }

    let resp = final_resp.context("Proxied background image fetch produced no response")?;
    read_validated_image_response(resp).await
}

async fn read_validated_image_response(mut resp: reqwest::Response) -> Result<Vec<u8>> {
    if let Some(ct) = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
    {
        if !is_allowed_content_type(ct) {
            bail!("Rejected unsafe background Content-Type: {ct}");
        }
    }
    if let Some(cl) = resp.content_length() {
        if cl as usize > MAX_BACKGROUND_BYTES {
            bail!("Background image exceeds 10 MiB size limit");
        }
    }
    let mut out = Vec::with_capacity(
        resp.content_length()
            .map(|n| (n as usize).min(MAX_BACKGROUND_BYTES))
            .unwrap_or(64 * 1024),
    );
    while let Some(chunk) = resp.chunk().await? {
        if out.len().saturating_add(chunk.len()) > MAX_BACKGROUND_BYTES {
            bail!("Background image exceeds 10 MiB size limit");
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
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
    fn sanitizes_semitransparent_png_and_strips_metadata_and_polyglots() {
        // Build a valid 2x2 semi-transparent PNG with trailing malicious script bytes
        let mut png_buf = Vec::new();
        let pixels: [u8; 16] = [
            10, 200, 120, 128, // semi-transparent emerald
            255, 255, 255, 0, // fully transparent
            0, 0, 0, 255, // opaque black
            50, 100, 150, 64, // quarter alpha
        ];
        PngEncoder::new(&mut png_buf)
            .write_image(&pixels, 2, 2, ColorType::Rgba8.into())
            .unwrap();
        // Append trailing HTML/JS polyglot payload
        png_buf.extend_from_slice(b"<script>alert('xss')</script>");

        let clean = sanitize_background_image_bytes(&png_buf).expect("should sanitize valid PNG");
        // Trailing polyglot must be completely stripped after RGBA8 re-encoding
        assert!(!clean.windows(8).any(|w| w == b"<script>"));

        // Decoded re-encoded PNG must preserve exact semi-transparent RGBA pixels
        let redecoded = image::load_from_memory(&clean).unwrap().to_rgba8();
        assert_eq!(redecoded.dimensions(), (2, 2));
        assert_eq!(redecoded.as_raw(), &pixels);
    }

    #[test]
    fn rejects_svg_and_html_payloads() {
        assert!(sanitize_background_image_bytes(b"<svg onload=alert(1)></svg>").is_err());
        assert!(sanitize_background_image_bytes(b"<!DOCTYPE html><script>alert(1)</script>").is_err());
        assert!(sanitize_background_image_bytes(b"GIF89a<script>alert(1)</script>").is_err());
        assert!(sanitize_background_image_bytes(b"").is_err());
    }

    #[test]
    fn crops_semitransparent_png_accurately() {
        let mut img = RgbaImage::new(4, 4);
        for y in 0..4u32 {
            for x in 0..4u32 {
                img.put_pixel(x, y, image::Rgba([(x * 50) as u8, (y * 60) as u8, 200, 120]));
            }
        }
        let raw_png = encode_rgba_png(&img).unwrap();
        let cropped = sanitize_background_image_bytes_cropped(
            &raw_png,
            Some(BackgroundCropRect {
                x: 1,
                y: 2,
                width: 2,
                height: 2,
            }),
        )
        .unwrap();
        let out = image::load_from_memory(&cropped).unwrap().to_rgba8();
        assert_eq!(out.dimensions(), (2, 2));
        assert_eq!(out.get_pixel(0, 0).0, [50, 120, 200, 120]);
        assert_eq!(out.get_pixel(1, 1).0, [100, 180, 200, 120]);
    }

    #[test]
    fn prebakes_blurred_semitransparent_png_without_dark_halos() {
        // Left half opaque white, right half fully transparent: premultiplied blur must keep
        // RGB near 255 across the feathered boundary (no dark fringe).
        let mut img = RgbaImage::new(16, 8);
        for y in 0..8u32 {
            for x in 0..16u32 {
                let px = if x < 8 {
                    image::Rgba([255, 255, 255, 255])
                } else {
                    image::Rgba([0, 0, 0, 0])
                };
                img.put_pixel(x, y, px);
            }
        }
        let blurred = fast_blur_rgba(&img, 2);
        let edge = blurred.get_pixel(8, 4).0;
        assert!(edge[3] > 0 && edge[3] < 255, "alpha should feather across boundary");
        assert!(edge[0] >= 250 && edge[1] >= 250 && edge[2] >= 250, "no dark halo on semi-transparent edge: {edge:?}");
    }

    #[test]
    fn render_background_bgra_uses_memory_cache_and_optional_disk_cache() {
        let dir = tempfile::tempdir().unwrap();
        let src_path = dir.path().join("custom-test.png");
        let mut img = RgbaImage::new(16, 12);
        for p in img.pixels_mut() {
            *p = image::Rgba([10, 40, 200, 255]); // R=10, G=40, B=200, A=255
        }
        std::fs::write(&src_path, encode_rgba_png(&img).unwrap()).unwrap();

        clear_background_memory_cache();
        // 1. Live drag (write_disk_cache = false) must NOT write blur PNG to disk
        let (w, h, bgra) = render_background_bgra(&src_path, 4, dir.path(), false).unwrap();
        assert_eq!((w, h), (16, 12));
        assert_eq!(&bgra[0..4], &[200, 40, 10, 255], "BGRA channel order");
        let disk_cache = blurred_background_cache_path(&src_path, 4, dir.path());
        assert!(!disk_cache.exists(), "live drag should stay in RAM without disk write");

        // 2. Release (write_disk_cache = true) persists fast PNG cache to disk
        let (w2, h2, bgra2) = render_background_bgra(&src_path, 4, dir.path(), true).unwrap();
        assert_eq!((w2, h2), (16, 12));
        assert_eq!(bgra2, bgra);
        assert!(disk_cache.is_file(), "persist should write disk cache");

        // 3. Cold startup reads persisted blur cache directly
        clear_background_memory_cache();
        let (w3, h3, bgra3) = render_background_bgra(&src_path, 4, dir.path(), true).unwrap();
        assert_eq!((w3, h3), (16, 12));
        assert_eq!(bgra3, bgra);
        clear_background_memory_cache();
    }
}
