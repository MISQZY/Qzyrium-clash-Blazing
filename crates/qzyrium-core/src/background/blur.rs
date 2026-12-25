use super::purge_prefixed_pngs;
use super::sanitize::{
    decode_validated_background_image, downscale_to_max_side, encode_rgba_png,
    read_local_background_bytes,
};
use crate::atomic::{sha256_short_16, write_atomic};
use anyhow::{Context, Result};
use image::RgbaImage;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::SystemTime;

const BLUR_PREBAKE_MAX_SIDE: u32 = 960;
pub const MAX_BACKGROUND_BLUR: u32 = 24;

/// Reject UNC / SMB / network paths so background metadata/read calls can never initiate
/// outbound SMB connections or leak NTLM credentials on Windows.
fn is_unc_or_network_path(path: &Path) -> bool {
    let raw = path.to_string_lossy();
    let slash_unc = raw.starts_with(r"\\") || raw.starts_with("//");
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        let prefix_unc = matches!(
            path.components().next(),
            Some(Component::Prefix(prefix))
                if matches!(prefix.kind(), Prefix::UNC(_, _) | Prefix::VerbatimUNC(_, _))
        );
        slash_unc || prefix_unc
    }
    #[cfg(not(windows))]
    {
        slash_unc
    }
}

/// Deterministic cache path for a pre-baked blurred background PNG:
/// `<backgrounds_dir>/blur-<sha256_16>-r<blur>.png`.
pub fn blurred_background_cache_path(source: &Path, blur: u32, backgrounds_dir: &Path) -> PathBuf {
    let clamped = blur.min(MAX_BACKGROUND_BLUR);
    let fname = source.file_name().and_then(|n| n.to_str()).unwrap_or("bg");
    let (len, mtime_nanos) = if is_unc_or_network_path(source) {
        (0, 0)
    } else {
        std::fs::metadata(source)
            .map(|m| {
                let nanos = m
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
                    .map(|d| d.as_nanos())
                    .unwrap_or(0);
                (m.len(), nanos)
            })
            .unwrap_or((0, 0))
    };
    let key = format!("{fname}:{clamped}:{len}:{mtime_nanos}");
    backgrounds_dir.join(format!(
        "blur-{}-r{clamped}.png",
        sha256_short_16(key.as_bytes())
    ))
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
                let out_p = if x >= radius {
                    cur[row + x - radius]
                } else {
                    first
                };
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
            v_acc[x] = [
                f[0] * r_plus_1,
                f[1] * r_plus_1,
                f[2] * r_plus_1,
                f[3] * r_plus_1,
            ];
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
    for chunk in raw.as_chunks::<4>().0 {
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
    full: Arc<RgbaImage>,
    work: Arc<RgbaImage>,
    work_scale: f64,
}

static CACHED_BG_SOURCE: OnceLock<Mutex<Option<CachedBgSource>>> = OnceLock::new();

/// Drop the in-memory decoded background image cache (call when clearing/disabling custom backgrounds).
pub fn clear_background_memory_cache() {
    if let Ok(mut guard) = CACHED_BG_SOURCE.get_or_init(|| Mutex::new(None)).lock() {
        *guard = None;
    }
}

fn load_or_get_cached_bg_source(
    source: &Path,
    keep_in_cache: bool,
) -> Result<(Arc<RgbaImage>, Arc<RgbaImage>, f64)> {
    if is_unc_or_network_path(source) {
        anyhow::bail!("Refusing UNC/network background image path");
    }
    let meta = std::fs::metadata(source).context("Background image file not accessible")?;
    let modified = meta.modified().ok();
    let len = meta.len();

    let lock = CACHED_BG_SOURCE.get_or_init(|| Mutex::new(None));
    if let Ok(guard) = lock.lock() {
        if let Some(ref c) = *guard {
            if c.path == source && c.modified == modified && c.len == len {
                return Ok((Arc::clone(&c.full), Arc::clone(&c.work), c.work_scale));
            }
        }
    }

    let raw = read_local_background_bytes(source)?;
    let full = Arc::new(decode_validated_background_image(&raw)?);
    let (work, work_scale) = match downscale_to_max_side(&full, BLUR_PREBAKE_MAX_SIDE) {
        Some((resized, scale)) => (Arc::new(resized), scale),
        None => (Arc::clone(&full), 1.0),
    };

    if keep_in_cache {
        if let Ok(mut guard) = lock.lock() {
            *guard = Some(CachedBgSource {
                path: source.to_path_buf(),
                modified,
                len,
                full: Arc::clone(&full),
                work: Arc::clone(&work),
                work_scale,
            });
        }
    }
    Ok((full, work, work_scale))
}

fn write_blurred_png_cache(dest: &Path, blurred: &RgbaImage, backgrounds_dir: &Path) -> Result<()> {
    let png = encode_rgba_png(blurred)?;
    std::fs::create_dir_all(backgrounds_dir)?;
    purge_prefixed_pngs(backgrounds_dir, "blur-", Some(dest));
    write_atomic(dest, &png, false)?;
    Ok(())
}

/// Produce a ready-to-upload BGRA8 pixel buffer `(width, height, bgra_bytes)` for GPUI's `RenderImage`.
/// - During live slider drags (`write_disk_cache = false`), operates purely in RAM using the cached
///   downscaled source image (~2-4ms, zero disk I/O, zero PNG encode/decode flicker).
/// - On cold startup or commit (`write_disk_cache = true`), reads/writes the pre-baked blurred PNG
///   cache on disk and drops `CACHED_BG_SOURCE` from RAM once rendering completes.
pub fn render_background_bgra(
    source: &Path,
    blur: u32,
    backgrounds_dir: &Path,
    write_disk_cache: bool,
) -> Result<(u32, u32, Vec<u8>)> {
    let clamped = blur.min(MAX_BACKGROUND_BLUR);
    if clamped == 0 {
        let (full, _, _) = load_or_get_cached_bg_source(source, !write_disk_cache)?;
        let (w, h) = full.dimensions();
        let bgra = rgba_to_bgra_bytes(&full);
        if write_disk_cache {
            clear_background_memory_cache();
        }
        return Ok((w, h, bgra));
    }

    let dest = blurred_background_cache_path(source, clamped, backgrounds_dir);
    if write_disk_cache && dest.is_file() {
        if let Ok(raw) = read_local_background_bytes(&dest) {
            if let Ok(cached_img) = decode_validated_background_image(&raw) {
                let (w, h) = cached_img.dimensions();
                clear_background_memory_cache();
                return Ok((w, h, rgba_to_bgra_bytes(&cached_img)));
            }
        }
    }

    let (_, work, scale) = load_or_get_cached_bg_source(source, !write_disk_cache)?;
    let radius = ((clamped as f64 * scale * 1.15).round() as usize).max(1);
    let blurred = fast_blur_rgba(&work, radius);
    if write_disk_cache {
        let _ = write_blurred_png_cache(&dest, &blurred, backgrounds_dir);
        clear_background_memory_cache();
    }
    let (w, h) = blurred.dimensions();
    Ok((w, h, rgba_to_bgra_bytes(&blurred)))
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(
            edge[3] > 0 && edge[3] < 255,
            "alpha should feather across boundary"
        );
        assert!(
            edge[0] >= 250 && edge[1] >= 250 && edge[2] >= 250,
            "no dark halo on semi-transparent edge: {edge:?}"
        );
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
        assert!(
            !disk_cache.exists(),
            "live drag should stay in RAM without disk write"
        );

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

        // 4. Replacing the same-named file must invalidate the blur cache path and render new pixels
        let mut img2 = RgbaImage::new(20, 12);
        for p in img2.pixels_mut() {
            *p = image::Rgba([220, 30, 15, 255]); // R=220, G=30, B=15, A=255
        }
        std::fs::write(&src_path, encode_rgba_png(&img2).unwrap()).unwrap();
        let disk_cache2 = blurred_background_cache_path(&src_path, 4, dir.path());
        assert_ne!(
            disk_cache2, disk_cache,
            "replacing file with new length/mtime must produce a distinct blur cache path"
        );
        let (w4, h4, bgra4) = render_background_bgra(&src_path, 4, dir.path(), true).unwrap();
        assert_eq!((w4, h4), (20, 12));
        assert_eq!(&bgra4[0..4], &[15, 30, 220, 255]);
        clear_background_memory_cache();
    }
}
