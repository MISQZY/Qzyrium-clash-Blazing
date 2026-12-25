//! OKLCH / OKLab / HSL color-space conversions, alpha mixing, WCAG contrast enforcement,
//! and globe route color normalization.

use super::RgbaF32;
use std::sync::OnceLock;

/// 12 base globe route accent hues matching Electron's `globe-palette.ts`.
pub const GLOBE_ROUTE_BASE_HUES: [f32; 12] = [
    149.0, 210.0, 38.0, 285.0, 345.0, 180.0, 82.0, 250.0, 15.0, 315.0, 120.0, 200.0,
];

/// Precomputed 12 raw base globe route accent colors before theme normalization.
pub fn base_globe_route_colors(is_dark: bool) -> [RgbaF32; 12] {
    static DARK_LUT: OnceLock<[RgbaF32; 12]> = OnceLock::new();
    static LIGHT_LUT: OnceLock<[RgbaF32; 12]> = OnceLock::new();
    if is_dark {
        *DARK_LUT.get_or_init(|| {
            std::array::from_fn(|i| oklch(0.76, 0.17, GLOBE_ROUTE_BASE_HUES[i], 1.0))
        })
    } else {
        *LIGHT_LUT.get_or_init(|| {
            std::array::from_fn(|i| oklch(0.56, 0.17, GLOBE_ROUTE_BASE_HUES[i], 1.0))
        })
    }
}

/// 12 distinct globe route accent colors matching Electron's `globe-palette.ts` (precomputed OnceLock LUT).
pub fn globe_route_color(index: usize, is_dark: bool) -> RgbaF32 {
    base_globe_route_colors(is_dark)[index % 12]
}

/// Convert sRGB `RgbaF32` to OKLab `(L, a, b)` (Björn Ottosson's formulation).
pub fn rgba_to_oklab(rgb: RgbaF32) -> (f32, f32, f32) {
    let to_lin = |c: f32| {
        let x = c.clamp(0.0, 1.0);
        if x <= 0.04045 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        }
    };
    let r = to_lin(rgb.r);
    let g = to_lin(rgb.g);
    let b = to_lin(rgb.b);

    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();

    let big_l = 0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s;
    let lab_a = 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s;
    let lab_b = 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s;
    (big_l, lab_a, lab_b)
}

/// Convert sRGB `RgbaF32` to OKLCH `(L, C, H_deg)` with `H_deg` in `[0, 360)`.
pub fn rgba_to_oklch(rgb: RgbaF32) -> (f32, f32, f32) {
    let (l, a, b) = rgba_to_oklab(rgb);
    let c = a.hypot(b);
    let h = b.atan2(a).to_degrees().rem_euclid(360.0);
    (l, c, h)
}

/// Euclidean distance between two sRGB colors in OKLab space.
pub fn oklab_distance(a: RgbaF32, b: RgbaF32) -> f32 {
    let (l1, a1, b1) = rgba_to_oklab(a);
    let (l2, a2, b2) = rgba_to_oklab(b);
    let dl = l1 - l2;
    let da = a1 - a2;
    let db = b1 - b2;
    (dl * dl + da * da + db * db).sqrt()
}

pub(super) fn hue_distance_deg(h1: f32, h2: f32) -> f32 {
    let d = (h1 - h2).rem_euclid(360.0);
    d.min(360.0 - d)
}

/// Filter out candidate globe tunnel colors that could blend into the theme's globe colors
/// (`globe_active`, active land dots, and effective `globe_surface`).
pub fn normalize_globe_route_colors(
    candidates: &[RgbaF32],
    globe_active: RgbaF32,
    globe_surface: RgbaF32,
    is_dark: bool,
) -> Vec<RgbaF32> {
    const MIN_CHROMATIC_C: f32 = 0.04;
    const MIN_ACTIVE_HUE_DIFF_DEG: f32 = 36.0;
    const MIN_ACTIVE_OKLAB_DIST: f32 = 0.13;
    const MIN_SURFACE_OKLAB_DIST: f32 = 0.20;
    const MIN_SURFACE_CONTRAST: f32 = 2.0;
    const MIN_SURFACE_CHROMATIC_C: f32 = 0.05;
    const MIN_SURFACE_HUE_DIFF_DEG: f32 = 32.0;
    const MIN_TINTED_SURFACE_CONTRAST: f32 = 3.5;

    let black = RgbaF32 {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    };
    let effective_surface = if is_dark {
        mix_rgba(globe_surface, 0.92, black)
    } else {
        globe_surface
    };
    let active_dot = mix_rgba(
        globe_active,
        if is_dark { 0.84 } else { 0.71 },
        effective_surface,
    );

    let (_, act_c, act_h) = rgba_to_oklch(globe_active);
    let (_, dot_c, dot_h) = rgba_to_oklch(active_dot);
    let (_, surf_c, surf_h) = rgba_to_oklch(effective_surface);

    let mut filtered: Vec<RgbaF32> = Vec::with_capacity(candidates.len());
    for &cand in candidates {
        let (_, cand_c, cand_h) = rgba_to_oklch(cand);
        let hue_clashes_active = cand_c >= MIN_CHROMATIC_C
            && ((act_c >= MIN_CHROMATIC_C
                && hue_distance_deg(cand_h, act_h) < MIN_ACTIVE_HUE_DIFF_DEG)
                || (dot_c >= MIN_CHROMATIC_C
                    && hue_distance_deg(cand_h, dot_h) < MIN_ACTIVE_HUE_DIFF_DEG));
        let too_close_active = oklab_distance(cand, globe_active) < MIN_ACTIVE_OKLAB_DIST
            || oklab_distance(cand, active_dot) < MIN_ACTIVE_OKLAB_DIST;
        let surf_contrast = contrast_ratio(cand, effective_surface);
        let too_close_surface = oklab_distance(cand, effective_surface) < MIN_SURFACE_OKLAB_DIST
            || surf_contrast < MIN_SURFACE_CONTRAST
            || (cand_c >= MIN_CHROMATIC_C
                && surf_c >= MIN_SURFACE_CHROMATIC_C
                && hue_distance_deg(cand_h, surf_h) < MIN_SURFACE_HUE_DIFF_DEG
                && surf_contrast < MIN_TINTED_SURFACE_CONTRAST);

        if !hue_clashes_active && !too_close_active && !too_close_surface {
            filtered.push(cand);
        }
    }

    if filtered.is_empty() && !candidates.is_empty() {
        let mut scored: Vec<(f32, RgbaF32)> = candidates
            .iter()
            .copied()
            .map(|cand| {
                let (_, cand_c, cand_h) = rgba_to_oklch(cand);
                let min_dist = oklab_distance(cand, globe_active)
                    .min(oklab_distance(cand, active_dot))
                    .min(oklab_distance(cand, effective_surface));
                let hue_bonus = if act_c >= MIN_CHROMATIC_C && cand_c >= MIN_CHROMATIC_C {
                    0.25 * (hue_distance_deg(cand_h, act_h) / 180.0)
                } else {
                    0.0
                };
                (min_dist + hue_bonus, cand)
            })
            .collect();
        scored.sort_by(|a, b| b.0.total_cmp(&a.0));
        filtered = scored
            .into_iter()
            .take(4)
            .map(|(_, c)| {
                if contrast_ratio(c, effective_surface) < MIN_SURFACE_CONTRAST {
                    ensure_readable_contrast(c, effective_surface, 2.5)
                } else {
                    c
                }
            })
            .collect();
    }

    filtered
}

/// Convert OKLCH (L in 0..1, C >= 0, H in degrees, alpha 0..1) to sRGB `RgbaF32`.
pub fn oklch(l: f32, c: f32, h_deg: f32, alpha: f32) -> RgbaF32 {
    let h_rad = h_deg.to_radians();
    let a = c * h_rad.cos();
    let b = c * h_rad.sin();
    oklab_to_rgba(l, a, b, alpha)
}

pub fn oklab_to_rgba(l: f32, a: f32, b: f32, alpha: f32) -> RgbaF32 {
    let l_ = l + 0.396_337_78 * a + 0.215_803_76 * b;
    let m_ = l - 0.105_561_346 * a - 0.063_854_17 * b;
    let s_ = l - 0.089_484_18 * a - 1.291_485_5 * b;

    let l3 = l_ * l_ * l_;
    let m3 = m_ * m_ * m_;
    let s3 = s_ * s_ * s_;

    let lin_r = 4.076_741_7 * l3 - 3.307_711_6 * m3 + 0.230_969_94 * s3;
    let lin_g = -1.268_438 * l3 + 2.609_757_4 * m3 - 0.341_319_38 * s3;
    let lin_b = -0.004_196_086_3 * l3 - 0.703_418_6 * m3 + 1.707_614_7 * s3;

    let to_srgb = |x: f32| -> f32 {
        let x = x.clamp(0.0, 1.0);
        if x <= 0.003_130_8 {
            12.92 * x
        } else {
            1.055 * x.powf(1.0 / 2.4) - 0.055
        }
    };

    RgbaF32 {
        r: to_srgb(lin_r),
        g: to_srgb(lin_g),
        b: to_srgb(lin_b),
        a: alpha.clamp(0.0, 1.0),
    }
}

/// Convert normalized HSL (`h`, `s`, `l`, `a` each in `0..1`) to sRGB `RgbaF32`.
pub fn hsl_to_rgba(h: f32, s: f32, l: f32, a: f32) -> RgbaF32 {
    let h = h.rem_euclid(1.0);
    let s = s.clamp(0.0, 1.0);
    let l = l.clamp(0.0, 1.0);
    let a = a.clamp(0.0, 1.0);
    if s == 0.0 {
        return RgbaF32 {
            r: l,
            g: l,
            b: l,
            a,
        };
    }
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let hue_to_rgb = |t: f32| -> f32 {
        let t = t.rem_euclid(1.0);
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 1.0 / 2.0 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    RgbaF32 {
        r: hue_to_rgb(h + 1.0 / 3.0).clamp(0.0, 1.0),
        g: hue_to_rgb(h).clamp(0.0, 1.0),
        b: hue_to_rgb(h - 1.0 / 3.0).clamp(0.0, 1.0),
        a,
    }
}

pub fn mix_rgba(c1: RgbaF32, weight1: f32, c2: RgbaF32) -> RgbaF32 {
    let w1 = weight1.clamp(0.0, 1.0);
    let w2 = 1.0 - w1;
    // Premultiplied-alpha mixing matching CSS `color-mix(..., primary 14%, transparent)` so
    // mixing with transparent preserves full RGB chromaticity instead of darkening toward black.
    let a = c1.a * w1 + c2.a * w2;
    if a <= 1e-6 {
        return RgbaF32::TRANSPARENT;
    }
    let p1 = c1.a * w1;
    let p2 = c2.a * w2;
    RgbaF32 {
        r: ((c1.r * p1 + c2.r * p2) / a).clamp(0.0, 1.0),
        g: ((c1.g * p1 + c2.g * p2) / a).clamp(0.0, 1.0),
        b: ((c1.b * p1 + c2.b * p2) / a).clamp(0.0, 1.0),
        a: a.clamp(0.0, 1.0),
    }
}

pub fn relative_luminance(rgb: RgbaF32) -> f32 {
    let lin = |ch: f32| {
        if ch <= 0.03928 {
            ch / 12.92
        } else {
            ((ch + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(rgb.r) + 0.7152 * lin(rgb.g) + 0.0722 * lin(rgb.b)
}

pub fn contrast_ratio(a: RgbaF32, b: RgbaF32) -> f32 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

pub fn ensure_readable_contrast(fg: RgbaF32, bg: RgbaF32, min_ratio: f32) -> RgbaF32 {
    if contrast_ratio(fg, bg) >= min_ratio {
        return fg;
    }
    let light_target = RgbaF32 {
        r: 0.97,
        g: 0.98,
        b: 0.98,
        a: 1.0,
    };
    let dark_target = RgbaF32 {
        r: 0.07,
        g: 0.09,
        b: 0.08,
        a: 1.0,
    };
    // Pick whichever extreme actually gives higher WCAG contrast against `bg`
    // (true luminance crossover is ~0.179, NOT 0.5).
    let target = if contrast_ratio(light_target, bg) >= contrast_ratio(dark_target, bg) {
        light_target
    } else {
        dark_target
    };
    for step in 1..=20 {
        let candidate = mix_rgba(target, step as f32 * 0.05, fg);
        if contrast_ratio(candidate, bg) >= min_ratio {
            return candidate;
        }
    }
    if contrast_ratio(target, bg) >= min_ratio {
        return target;
    }
    let pure_light = RgbaF32 {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    };
    let pure_dark = RgbaF32 {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    };
    if contrast_ratio(pure_light, bg) >= contrast_ratio(pure_dark, bg) {
        pure_light
    } else {
        pure_dark
    }
}

/// Adjust `fg` just enough so it satisfies `min_ratio` contrast on BOTH `bg1` and `bg2`.
pub fn ensure_readable_on_surfaces(
    fg: RgbaF32,
    bg1: RgbaF32,
    bg2: RgbaF32,
    min_ratio: f32,
) -> RgbaF32 {
    if contrast_ratio(fg, bg1) >= min_ratio && contrast_ratio(fg, bg2) >= min_ratio {
        return fg;
    }
    let light_target = RgbaF32 {
        r: 0.97,
        g: 0.98,
        b: 0.98,
        a: 1.0,
    };
    let dark_target = RgbaF32 {
        r: 0.07,
        g: 0.09,
        b: 0.08,
        a: 1.0,
    };
    let light_min = contrast_ratio(light_target, bg1).min(contrast_ratio(light_target, bg2));
    let dark_min = contrast_ratio(dark_target, bg1).min(contrast_ratio(dark_target, bg2));
    let target = if light_min >= dark_min {
        light_target
    } else {
        dark_target
    };
    for step in 1..=20 {
        let candidate = mix_rgba(target, step as f32 * 0.05, fg);
        if contrast_ratio(candidate, bg1) >= min_ratio
            && contrast_ratio(candidate, bg2) >= min_ratio
        {
            return candidate;
        }
    }
    target
}
