use super::{
    custom_background_cache_path, purge_prefixed_pngs, BackgroundCropRect, PreparedBackgroundCrop,
    MAX_BACKGROUND_BYTES, MAX_BACKGROUND_DECODE_ALLOC, MAX_BACKGROUND_HEIGHT, MAX_BACKGROUND_WIDTH,
};
use crate::atomic::write_atomic;
use anyhow::{bail, Context, Result};
use image::codecs::png::{CompressionType, FilterType as PngFilterType, PngEncoder};
use image::imageops::{crop_imm, resize, FilterType};
use image::{ColorType, ImageEncoder, ImageFormat, ImageReader, Limits, RgbaImage};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const CROP_PREVIEW_MAX_SIDE: u32 = 1280;
const SANITIZED_BACKGROUND_MAX_SIDE: u32 = 1920;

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

fn image_decode_limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_BACKGROUND_WIDTH);
    limits.max_image_height = Some(MAX_BACKGROUND_HEIGHT);
    limits.max_alloc = Some(MAX_BACKGROUND_DECODE_ALLOC);
    limits
}

pub(super) fn downscale_to_max_side(img: &RgbaImage, max_side: u32) -> Option<(RgbaImage, f64)> {
    let (w, h) = img.dimensions();
    if w <= max_side && h <= max_side {
        return None;
    }
    let scale = (max_side as f64 / w.max(h) as f64).min(1.0);
    let nw = ((w as f64 * scale).round() as u32).max(1);
    let nh = ((h as f64 * scale).round() as u32).max(1);
    Some((resize(img, nw, nh, FilterType::Triangle), scale))
}

/// Decode raw image bytes into validated RGBA8 under strict dimension/memory limits.
pub(super) fn decode_validated_background_image(bytes: &[u8]) -> Result<RgbaImage> {
    let format = detect_allowed_raster_format(bytes)?;

    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(image_decode_limits());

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
    reader.limits(image_decode_limits());

    let decoded = reader
        .decode()
        .context("Failed to decode background image")?;
    Ok(decoded.to_rgba8())
}

pub(super) fn encode_rgba_png(rgba: &RgbaImage) -> Result<Vec<u8>> {
    let mut clean_png =
        Vec::with_capacity((rgba.width() as usize * rgba.height() as usize).min(2 * 1024 * 1024));
    PngEncoder::new_with_quality(&mut clean_png, CompressionType::Fast, PngFilterType::Sub)
        .write_image(
            rgba.as_raw(),
            rgba.width(),
            rgba.height(),
            ColorType::Rgba8.into(),
        )
        .context("Failed to re-encode sanitized background PNG")?;
    Ok(clean_png)
}

/// Decode raw image bytes under strict dimension/memory limits, optionally crop in pixel coordinates,
/// downscale to at most 1920px on the longest edge (preserving aspect ratio), and re-encode as a
/// brand-new, metadata-free RGBA8 PNG (preserving semi-transparency).
pub fn sanitize_background_image_bytes_cropped(
    bytes: &[u8],
    crop: Option<BackgroundCropRect>,
) -> Result<Vec<u8>> {
    let rgba = decode_validated_background_image(bytes)?;
    let cropped = if let Some(rect) = crop {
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
    let output = downscale_to_max_side(&cropped, SANITIZED_BACKGROUND_MAX_SIDE)
        .map(|(img, _)| img)
        .unwrap_or(cropped);
    encode_rgba_png(&output)
}

/// Decode raw image bytes under strict dimension/memory limits and re-encode them as a
/// brand-new, metadata-free RGBA8 PNG (preserving semi-transparency, stripping all polyglots/EXIF/chunks).
pub fn sanitize_background_image_bytes(bytes: &[u8]) -> Result<Vec<u8>> {
    sanitize_background_image_bytes_cropped(bytes, None)
}

pub(super) fn read_local_background_bytes(source: &Path) -> Result<Vec<u8>> {
    let meta = std::fs::symlink_metadata(source).context("Background image file not accessible")?;
    if !meta.is_file() || meta.file_type().is_symlink() {
        bail!("Selected background path is not a regular file");
    }
    use std::io::Read;
    let file = std::fs::File::open(source).context("Failed to open background image file")?;
    let mut buf = Vec::new();
    file.take(MAX_BACKGROUND_BYTES as u64 + 1)
        .read_to_end(&mut buf)
        .context("Failed to read background image file")?;
    if buf.len() > MAX_BACKGROUND_BYTES {
        bail!("Background image exceeds 10 MiB size limit");
    }
    Ok(buf)
}

/// Validate a user-selected local image and write a temporary sanitized PNG preview for cropping.
pub fn prepare_local_background_crop(
    source: &Path,
    backgrounds_dir: &Path,
) -> Result<PreparedBackgroundCrop> {
    let raw = read_local_background_bytes(source)?;
    let rgba = decode_validated_background_image(&raw)?;
    let (orig_w, orig_h) = rgba.dimensions();

    let preview_img = downscale_to_max_side(&rgba, CROP_PREVIEW_MAX_SIDE)
        .map(|(img, _)| img)
        .unwrap_or(rgba);
    let preview_png = encode_rgba_png(&preview_img)?;

    std::fs::create_dir_all(backgrounds_dir)?;
    // Clean up any stale temporary crop previews left behind by a previous crash.
    purge_prefixed_pngs(backgrounds_dir, "crop-preview-", None);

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

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(
            sanitize_background_image_bytes(b"<!DOCTYPE html><script>alert(1)</script>").is_err()
        );
        assert!(sanitize_background_image_bytes(b"GIF89a<script>alert(1)</script>").is_err());
        assert!(sanitize_background_image_bytes(b"").is_err());
    }

    #[test]
    fn crops_semitransparent_png_accurately() {
        let mut img = RgbaImage::new(4, 4);
        for y in 0..4u32 {
            for x in 0..4u32 {
                img.put_pixel(
                    x,
                    y,
                    image::Rgba([(x * 50) as u8, (y * 60) as u8, 200, 120]),
                );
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
    fn downscales_oversized_background_to_max_1920_preserving_aspect_ratio() {
        let img = RgbaImage::from_pixel(2400, 1200, image::Rgba([20, 140, 210, 200]));
        let raw_png = encode_rgba_png(&img).unwrap();
        let clean = sanitize_background_image_bytes(&raw_png).unwrap();
        let out = image::load_from_memory(&clean).unwrap().to_rgba8();
        assert_eq!(out.dimensions(), (1920, 960));
    }
}
