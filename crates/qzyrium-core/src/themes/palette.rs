//! Platform-agnostic OKLCH / OKLab / WCAG contrast engine and semantic palette resolver.
//! Ported 1-to-1 from `QzyriumVPN/src/shared/theme.ts` and `lib/contrast.ts`.

use super::CustomThemePack;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeModeKind {
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RgbaF32 {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl RgbaF32 {
    pub const TRANSPARENT: Self = Self {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.0,
    };

    pub fn to_rgba8(self) -> [u8; 4] {
        [
            (self.r.clamp(0.0, 1.0) * 255.0).round() as u8,
            (self.g.clamp(0.0, 1.0) * 255.0).round() as u8,
            (self.b.clamp(0.0, 1.0) * 255.0).round() as u8,
            (self.a.clamp(0.0, 1.0) * 255.0).round() as u8,
        ]
    }

    pub fn to_argb_u32(self) -> u32 {
        let [r, g, b, a] = self.to_rgba8();
        ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
    }

    pub fn to_hex(self) -> String {
        rgba_to_hex(self)
    }
}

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

fn hue_distance_deg(h1: f32, h2: f32) -> f32 {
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
            && ((act_c >= MIN_CHROMATIC_C && hue_distance_deg(cand_h, act_h) < MIN_ACTIVE_HUE_DIFF_DEG)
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

pub fn parse_hex_color(hex: &str) -> Option<RgbaF32> {
    let hex = hex.trim().trim_start_matches('#');
    if !hex.is_ascii() {
        return None;
    }
    let parse_nibble = |i: usize| {
        u8::from_str_radix(&hex[i..i + 1], 16)
            .ok()
            .map(|v| v as f32 / 15.0)
    };
    let parse_byte = |i: usize| {
        u8::from_str_radix(&hex[i..i + 2], 16)
            .ok()
            .map(|v| v as f32 / 255.0)
    };
    match hex.len() {
        3 => Some(RgbaF32 {
            r: parse_nibble(0)?,
            g: parse_nibble(1)?,
            b: parse_nibble(2)?,
            a: 1.0,
        }),
        4 => Some(RgbaF32 {
            r: parse_nibble(0)?,
            g: parse_nibble(1)?,
            b: parse_nibble(2)?,
            a: parse_nibble(3)?,
        }),
        6 => Some(RgbaF32 {
            r: parse_byte(0)?,
            g: parse_byte(2)?,
            b: parse_byte(4)?,
            a: 1.0,
        }),
        8 => Some(RgbaF32 {
            r: parse_byte(0)?,
            g: parse_byte(2)?,
            b: parse_byte(4)?,
            a: parse_byte(6)?,
        }),
        _ => None,
    }
}

pub fn hex_color(hex: &str) -> RgbaF32 {
    parse_hex_color(hex).unwrap_or(RgbaF32 {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    })
}

fn parse_finite_f32(raw: &str) -> Option<f32> {
    let v = raw.parse::<f32>().ok()?;
    v.is_finite().then_some(v)
}

fn parse_finite_unit_or_pct(raw: &str) -> Option<f32> {
    if let Some(pct) = raw.strip_suffix('%') {
        let v = parse_finite_f32(pct)?;
        let scaled = v / 100.0;
        scaled.is_finite().then_some(scaled)
    } else {
        parse_finite_f32(raw)
    }
}

pub fn rgba_to_hex(rgb: RgbaF32) -> String {
    format!(
        "#{:02x}{:02x}{:02x}",
        (rgb.r.clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgb.g.clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgb.b.clamp(0.0, 1.0) * 255.0).round() as u8
    )
}

/// Parse CSS color strings (`#hex`, `oklch(...)`, `rgb(...)`, `rgba(...)`, `hsl(...)`, `hsla(...)`) into `RgbaF32`.
pub fn parse_css_color(raw: &str, fallback: RgbaF32) -> RgbaF32 {
    let s = raw.trim();
    if s.starts_with('#') {
        return parse_hex_color(s).unwrap_or(fallback);
    }
    if let Some(inner) = s.strip_prefix("oklch(").and_then(|v| v.strip_suffix(')')) {
        let (coords_part, alpha_part) = match inner.split_once('/') {
            Some((left, right)) => (left.trim(), Some(right.trim())),
            None => (inner.trim(), None),
        };
        let tokens: Vec<&str> = coords_part.split_whitespace().collect();
        if tokens.len() == 3 {
            let parsed = (
                parse_finite_unit_or_pct(tokens[0]),
                parse_finite_unit_or_pct(tokens[1]),
                parse_finite_f32(tokens[2].trim_end_matches("deg")),
            );
            let alpha = match alpha_part {
                Some(a) => parse_finite_unit_or_pct(a),
                None => Some(1.0),
            };
            if let ((Some(l), Some(c), Some(h)), Some(a)) = (parsed, alpha) {
                return oklch(l.clamp(0.0, 1.0), c.max(0.0), h, a.clamp(0.0, 1.0));
            }
        }
        return fallback;
    }
    if let Some(inner) = s
        .strip_prefix("rgba(")
        .or_else(|| s.strip_prefix("rgb("))
        .and_then(|v| v.strip_suffix(')'))
    {
        let cleaned = inner.replace('/', ",");
        let tokens: Vec<&str> = cleaned
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|t| !t.is_empty())
            .collect();
        if tokens.len() == 3 || tokens.len() == 4 {
            let parsed: Option<Vec<f32>> = tokens
                .iter()
                .enumerate()
                .map(|(i, t)| {
                    if i == 3 {
                        parse_finite_unit_or_pct(t)
                    } else if let Some(pct) = t.strip_suffix('%') {
                        parse_finite_f32(pct).map(|v| (v / 100.0) * 255.0)
                    } else {
                        parse_finite_f32(t)
                    }
                })
                .collect();
            if let Some(nums) = parsed {
                let r = (nums[0] / 255.0).clamp(0.0, 1.0);
                let g = (nums[1] / 255.0).clamp(0.0, 1.0);
                let b = (nums[2] / 255.0).clamp(0.0, 1.0);
                let a = nums.get(3).copied().unwrap_or(1.0).clamp(0.0, 1.0);
                return RgbaF32 { r, g, b, a };
            }
        }
        return fallback;
    }
    if let Some(inner) = s
        .strip_prefix("hsla(")
        .or_else(|| s.strip_prefix("hsl("))
        .and_then(|v| v.strip_suffix(')'))
    {
        let cleaned = inner.replace('/', ",");
        let tokens: Vec<&str> = cleaned
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|t| !t.is_empty())
            .collect();
        if tokens.len() == 3 || tokens.len() == 4 {
            let parsed: Option<Vec<f32>> = tokens
                .iter()
                .enumerate()
                .map(|(i, t)| {
                    if i == 3 {
                        parse_finite_unit_or_pct(t)
                    } else {
                        parse_finite_f32(t.trim_end_matches("deg").trim_end_matches('%'))
                    }
                })
                .collect();
            if let Some(nums) = parsed {
                let h = nums[0].rem_euclid(360.0) / 360.0;
                let sat = (nums[1] / 100.0).clamp(0.0, 1.0);
                let l = (nums[2] / 100.0).clamp(0.0, 1.0);
                let a = nums.get(3).copied().unwrap_or(1.0).clamp(0.0, 1.0);
                return hsl_to_rgba(h, sat, l, a);
            }
        }
        return fallback;
    }
    fallback
}

#[derive(Debug, Clone)]
pub struct SemanticPalette {
    pub id: String,
    pub name: String,
    pub mode: ThemeModeKind,
    pub background: RgbaF32,
    pub foreground: RgbaF32,
    pub card: RgbaF32,
    pub card_foreground: RgbaF32,
    pub popover: RgbaF32,
    pub popover_foreground: RgbaF32,
    pub primary: RgbaF32,
    pub primary_foreground: RgbaF32,
    pub glow: RgbaF32,
    pub glow_bg: RgbaF32,
    pub glow_secondary: RgbaF32,
    pub secondary: RgbaF32,
    pub secondary_foreground: RgbaF32,
    pub muted: RgbaF32,
    pub muted_foreground: RgbaF32,
    pub accent: RgbaF32,
    pub accent_foreground: RgbaF32,
    pub destructive: RgbaF32,
    pub destructive_foreground: RgbaF32,
    pub success: RgbaF32,
    pub warning: RgbaF32,
    pub warning_foreground: RgbaF32,
    pub info: RgbaF32,
    pub border: RgbaF32,
    pub input: RgbaF32,
    pub ring: RgbaF32,
    pub sidebar: RgbaF32,
    pub sidebar_foreground: RgbaF32,
    pub sidebar_primary: RgbaF32,
    pub sidebar_primary_foreground: RgbaF32,
    pub sidebar_accent: RgbaF32,
    pub sidebar_accent_foreground: RgbaF32,
    pub sidebar_border: RgbaF32,
    pub globe_active: RgbaF32,
    pub globe_inactive: RgbaF32,
    pub globe_surface: RgbaF32,
    pub globe_routes: Vec<RgbaF32>,
    // Log presentation semantic tokens
    pub log_debug: RgbaF32,
    pub log_info: RgbaF32,
    pub log_warning: RgbaF32,
    pub log_error: RgbaF32,
    pub log_arrow: RgbaF32,
    pub log_destination: RgbaF32,
    pub log_rule: RgbaF32,
    pub log_source: RgbaF32,
    pub log_proxy: RgbaF32,
    pub log_node: RgbaF32,
    // TourMascot theme-adaptive colors
    pub mascot_fur_top: RgbaF32,
    pub mascot_fur_bottom: RgbaF32,
    pub mascot_paws: RgbaF32,
    pub mascot_tag: RgbaF32,
    pub mascot_ink: RgbaF32,
    pub mascot_edge: RgbaF32,
    pub mascot_visor: RgbaF32,
    pub mascot_eye_white: RgbaF32,
    pub mascot_glitch: RgbaF32,
    pub radius: f32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedPaletteArgb {
    pub id: String,
    pub name: String,
    pub mode: ThemeModeKind,
    pub radius: f32,
    pub globe_routes: Vec<u32>,
    pub background: u32,
    pub foreground: u32,
    pub card: u32,
    pub card_foreground: u32,
    pub popover: u32,
    pub popover_foreground: u32,
    pub primary: u32,
    pub primary_foreground: u32,
    pub glow: u32,
    pub glow_bg: u32,
    pub glow_secondary: u32,
    pub secondary: u32,
    pub secondary_foreground: u32,
    pub muted: u32,
    pub muted_foreground: u32,
    pub accent: u32,
    pub accent_foreground: u32,
    pub destructive: u32,
    pub destructive_foreground: u32,
    pub success: u32,
    pub success_foreground: u32,
    pub warning: u32,
    pub warning_foreground: u32,
    pub info: u32,
    pub info_foreground: u32,
    pub border: u32,
    pub input: u32,
    pub ring: u32,
    pub sidebar: u32,
    pub sidebar_foreground: u32,
    pub sidebar_primary: u32,
    pub sidebar_primary_foreground: u32,
    pub sidebar_accent: u32,
    pub sidebar_accent_foreground: u32,
    pub sidebar_border: u32,
    pub globe_active: u32,
    pub globe_inactive: u32,
    pub globe_surface: u32,
    pub log_debug: u32,
    pub log_info: u32,
    pub log_warning: u32,
    pub log_error: u32,
    pub log_arrow: u32,
    pub log_destination: u32,
    pub log_rule: u32,
    pub log_source: u32,
    pub log_proxy: u32,
    pub log_node: u32,
    pub mascot_fur_top: u32,
    pub mascot_fur_bottom: u32,
    pub mascot_paws: u32,
    pub mascot_tag: u32,
    pub mascot_ink: u32,
    pub mascot_edge: u32,
    pub mascot_visor: u32,
    pub mascot_eye_white: u32,
    pub mascot_glitch: u32,
}

impl SemanticPalette {
    pub fn light() -> Self {
        let background = oklch(0.975, 0.002, 160.0, 1.0);
        let foreground = oklch(0.17, 0.004, 160.0, 1.0);
        let primary = oklch(0.51, 0.16, 149.0, 1.0);
        let transparent = RgbaF32::TRANSPARENT;
        let card = oklch(0.995, 0.001, 160.0, 1.0);
        let border = oklch(0.91, 0.003, 160.0, 1.0);
        let info = oklch(0.55, 0.18, 250.0, 1.0);
        let success = oklch(0.52, 0.12, 172.0, 1.0);
        let warning = oklch(0.48, 0.16, 62.0, 1.0);
        let warning_fg = ensure_readable_contrast(oklch(0.99, 0.01, 62.0, 1.0), warning, 4.5);
        let destructive = oklch(0.48, 0.215, 27.0, 1.0);
        let muted_fg = oklch(0.40, 0.005, 160.0, 1.0);
        let primary_fg = ensure_readable_contrast(oklch(0.99, 0.01, 149.0, 1.0), primary, 4.5);

        Self {
            id: "light".into(),
            name: "Light".into(),
            mode: ThemeModeKind::Light,
            background,
            foreground,
            card,
            card_foreground: foreground,
            popover: card,
            popover_foreground: foreground,
            primary,
            primary_foreground: primary_fg,
            glow: mix_rgba(primary, 0.35, transparent),
            glow_bg: mix_rgba(primary, 0.07, transparent),
            glow_secondary: mix_rgba(primary, 0.07, transparent),
            secondary: oklch(0.95, 0.003, 160.0, 1.0),
            secondary_foreground: oklch(0.22, 0.004, 160.0, 1.0),
            muted: oklch(0.95, 0.003, 160.0, 1.0),
            muted_foreground: muted_fg,
            accent: oklch(0.95, 0.03, 149.0, 1.0),
            accent_foreground: oklch(0.36, 0.1, 149.0, 1.0),
            destructive,
            destructive_foreground: ensure_readable_contrast(
                oklch(0.99, 0.005, 27.0, 1.0),
                destructive,
                4.5,
            ),
            success,
            warning,
            warning_foreground: warning_fg,
            info,
            border,
            input: border,
            ring: primary,
            sidebar: oklch(0.985, 0.0015, 160.0, 1.0),
            sidebar_foreground: foreground,
            sidebar_primary: primary,
            sidebar_primary_foreground: primary_fg,
            sidebar_accent: oklch(0.935, 0.003, 160.0, 1.0),
            sidebar_accent_foreground: foreground,
            sidebar_border: border,
            globe_active: primary,
            globe_inactive: muted_fg,
            globe_surface: mix_rgba(foreground, 0.08, background),
            globe_routes: normalize_globe_route_colors(
                &base_globe_route_colors(false),
                primary,
                mix_rgba(foreground, 0.08, background),
                false,
            ),
            log_debug: muted_fg,
            log_info: info,
            log_warning: warning,
            log_error: destructive,
            log_arrow: muted_fg,
            log_destination: oklch(0.45, 0.14, 250.0, 1.0),
            log_rule: oklch(0.50, 0.16, 300.0, 1.0),
            log_source: oklch(0.45, 0.02, 160.0, 1.0),
            log_proxy: primary,
            log_node: oklch(0.55, 0.14, 55.0, 1.0),
            mascot_fur_top: mix_rgba(primary, 0.07, hex_color("#ffffff")),
            mascot_fur_bottom: mix_rgba(primary, 0.13, hex_color("#d7dfeb")),
            mascot_paws: mix_rgba(primary, 0.09, hex_color("#eef1f8")),
            mascot_tag: hex_color("#f9fafc"),
            mascot_ink: hex_color("#222532"),
            mascot_edge: mix_rgba(primary, 0.50, hex_color("#35394a")),
            mascot_visor: mix_rgba(primary, 0.15, hex_color("#c5cedc")),
            mascot_eye_white: mix_rgba(primary, 0.07, hex_color("#ffffff")),
            mascot_glitch: mix_rgba(primary, 0.45, hex_color("#547bb8")),
            radius: 10.0,
        }
    }

    pub fn dark() -> Self {
        let background = oklch(0.115, 0.002, 165.0, 1.0);
        let foreground = oklch(0.965, 0.003, 160.0, 1.0);
        let primary = oklch(0.76, 0.19, 149.0, 1.0);
        let transparent = RgbaF32::TRANSPARENT;
        let border = oklch(1.0, 0.0, 0.0, 0.08);
        let muted_fg = oklch(0.7, 0.005, 160.0, 1.0);
        let info = oklch(0.70, 0.18, 250.0, 1.0);
        let success = oklch(0.76, 0.11, 178.0, 1.0);
        let warning = oklch(0.8, 0.15, 75.0, 1.0);
        let warning_fg = ensure_readable_contrast(oklch(0.14, 0.02, 75.0, 1.0), warning, 4.5);
        let destructive = oklch(0.7, 0.18, 22.0, 1.0);

        Self {
            id: "dark".into(),
            name: "Dark".into(),
            mode: ThemeModeKind::Dark,
            background,
            foreground,
            card: oklch(0.16, 0.0035, 165.0, 1.0),
            card_foreground: foreground,
            popover: oklch(0.17, 0.0035, 165.0, 1.0),
            popover_foreground: foreground,
            primary,
            primary_foreground: oklch(0.18, 0.04, 149.0, 1.0),
            glow: mix_rgba(primary, 0.45, transparent),
            glow_bg: mix_rgba(primary, 0.12, transparent),
            glow_secondary: mix_rgba(primary, 0.14, transparent),
            secondary: oklch(0.20, 0.004, 165.0, 1.0),
            secondary_foreground: foreground,
            muted: oklch(0.18, 0.003, 165.0, 1.0),
            muted_foreground: muted_fg,
            accent: oklch(0.29, 0.06, 149.0, 1.0),
            accent_foreground: oklch(0.88, 0.13, 149.0, 1.0),
            destructive,
            destructive_foreground: oklch(0.12, 0.02, 22.0, 1.0),
            success,
            warning,
            warning_foreground: warning_fg,
            info,
            border,
            input: oklch(1.0, 0.0, 0.0, 0.12),
            ring: primary,
            sidebar: oklch(0.13, 0.0025, 165.0, 1.0),
            sidebar_foreground: foreground,
            sidebar_primary: primary,
            sidebar_primary_foreground: oklch(0.18, 0.04, 149.0, 1.0),
            sidebar_accent: oklch(0.19, 0.003, 165.0, 1.0),
            sidebar_accent_foreground: foreground,
            sidebar_border: border,
            globe_active: primary,
            globe_inactive: muted_fg,
            globe_surface: mix_rgba(foreground, 0.06, background),
            globe_routes: normalize_globe_route_colors(
                &base_globe_route_colors(true),
                primary,
                mix_rgba(foreground, 0.06, background),
                true,
            ),
            log_debug: muted_fg,
            log_info: info,
            log_warning: warning,
            log_error: destructive,
            log_arrow: muted_fg,
            log_destination: oklch(0.74, 0.14, 240.0, 1.0),
            log_rule: oklch(0.75, 0.15, 300.0, 1.0),
            log_source: oklch(0.72, 0.02, 160.0, 1.0),
            log_proxy: primary,
            log_node: oklch(0.80, 0.14, 65.0, 1.0),
            mascot_fur_top: mix_rgba(primary, 0.06, hex_color("#16102a")),
            mascot_fur_bottom: hex_color("#08060e"),
            mascot_paws: hex_color("#0e0a18"),
            mascot_tag: hex_color("#12101e"),
            mascot_ink: hex_color("#040208"),
            mascot_edge: mix_rgba(primary, 0.65, hex_color("#d3d9f2")),
            mascot_visor: hex_color("#0c0816"),
            mascot_eye_white: mix_rgba(primary, 0.20, hex_color("#f0e6ff")),
            mascot_glitch: mix_rgba(primary, 0.45, hex_color("#8cddf8")),
            radius: 10.0,
        }
    }

    pub fn from_pack(pack: &CustomThemePack) -> Self {
        let mut base = if pack.base.eq_ignore_ascii_case("light") {
            Self::light()
        } else {
            Self::dark()
        };
        base.id = pack.id.clone();
        base.name = pack.name.clone();
        let is_dark = base.mode == ThemeModeKind::Dark;

        let get = |k: &str, def: RgbaF32| -> RgbaF32 {
            pack.tokens
                .get(k)
                .map(|v| parse_css_color(v, def))
                .unwrap_or(def)
        };

        base.background = get("--background", base.background);
        base.card = get("--card", base.card);
        base.popover = get("--popover", base.card);
        base.sidebar = get("--sidebar", base.sidebar);

        let raw_fg = get("--foreground", base.foreground);
        base.foreground = ensure_readable_on_surfaces(raw_fg, base.background, base.card, 4.5);
        base.card_foreground =
            ensure_readable_contrast(get("--card-foreground", base.foreground), base.card, 4.5);
        base.popover_foreground = ensure_readable_contrast(
            get("--popover-foreground", base.foreground),
            base.popover,
            4.5,
        );
        // Ensure `foreground` is also readable on `popover` (dropdown items / popups often use `p.foreground`)
        base.foreground = ensure_readable_contrast(base.foreground, base.popover, 4.5);

        let raw_primary = get("--primary", base.primary);
        base.primary = ensure_readable_on_surfaces(raw_primary, base.card, base.background, 3.0);
        base.primary_foreground = ensure_readable_contrast(
            get("--primary-foreground", base.primary_foreground),
            base.primary,
            4.5,
        );

        let default_secondary =
            mix_rgba(base.foreground, if is_dark { 0.09 } else { 0.05 }, base.card);
        base.secondary = get("--secondary", default_secondary);
        base.secondary_foreground = ensure_readable_contrast(
            get("--secondary-foreground", base.foreground),
            base.secondary,
            4.5,
        );

        let default_muted = mix_rgba(base.foreground, if is_dark { 0.07 } else { 0.04 }, base.card);
        base.muted = get("--muted", default_muted);
        base.muted_foreground = ensure_readable_on_surfaces(
            get("--muted-foreground", base.muted_foreground),
            base.background,
            base.card,
            3.5,
        );

        // Derive harmonious accent & sidebar_accent from the custom palette when omitted,
        // instead of leaking the built-in emerald green accent into unrelated custom themes.
        let default_accent = mix_rgba(base.primary, if is_dark { 0.20 } else { 0.12 }, base.card);
        base.accent = get("--accent", default_accent);
        base.accent_foreground = ensure_readable_contrast(
            get("--accent-foreground", base.primary),
            base.accent,
            4.5,
        );

        let raw_destructive = get("--destructive", base.destructive);
        base.destructive =
            ensure_readable_on_surfaces(raw_destructive, base.card, base.background, 3.0);
        base.destructive_foreground = ensure_readable_contrast(
            get("--destructive-foreground", base.destructive_foreground),
            base.destructive,
            4.5,
        );

        base.success = ensure_readable_on_surfaces(
            get("--success", base.success),
            base.card,
            base.background,
            3.0,
        );
        base.warning = ensure_readable_on_surfaces(
            get("--warning", base.warning),
            base.card,
            base.background,
            3.0,
        );
        base.warning_foreground = ensure_readable_contrast(
            get("--warning-foreground", base.warning_foreground),
            base.warning,
            4.5,
        );
        base.info = ensure_readable_on_surfaces(
            get("--info", base.info),
            base.card,
            base.background,
            3.0,
        );

        base.border = get("--border", base.border);
        base.input = get("--input", base.border);
        base.ring = get("--ring", base.primary);

        base.sidebar_foreground = ensure_readable_contrast(
            get("--sidebar-foreground", base.foreground),
            base.sidebar,
            4.5,
        );
        base.sidebar_primary =
            ensure_readable_contrast(get("--sidebar-primary", base.primary), base.sidebar, 3.0);
        base.sidebar_primary_foreground = ensure_readable_contrast(
            get("--sidebar-primary-foreground", base.primary_foreground),
            base.sidebar_primary,
            4.5,
        );
        let default_sidebar_accent = mix_rgba(
            base.sidebar_foreground,
            if is_dark { 0.09 } else { 0.06 },
            base.sidebar,
        );
        base.sidebar_accent = get("--sidebar-accent", default_sidebar_accent);
        base.sidebar_accent_foreground = ensure_readable_contrast(
            get("--sidebar-accent-foreground", base.sidebar_foreground),
            base.sidebar_accent,
            4.5,
        );
        base.sidebar_border = get("--sidebar-border", base.border);

        // Sync semantic log colors with the resolved custom palette and guarantee readability on cards.
        base.log_debug = base.muted_foreground;
        base.log_info = base.info;
        base.log_warning = base.warning;
        base.log_error = base.destructive;
        base.log_arrow = base.muted_foreground;
        base.log_proxy = base.primary;
        base.log_destination = ensure_readable_contrast(base.log_destination, base.card, 3.0);
        base.log_rule = ensure_readable_contrast(base.log_rule, base.card, 3.0);
        base.log_source = ensure_readable_contrast(base.log_source, base.card, 3.0);
        base.log_node = ensure_readable_contrast(base.log_node, base.card, 3.0);

        if let Some(r_str) = pack.tokens.get("--radius") {
            if let Ok(r) = r_str.trim().trim_end_matches("px").trim().parse::<f32>() {
                if r.is_finite() {
                    base.radius = r.clamp(0.0, 20.0);
                }
            }
        }

        let transparent = RgbaF32::TRANSPARENT;
        base.glow = mix_rgba(base.primary, if is_dark { 0.45 } else { 0.35 }, transparent);
        base.glow_bg = mix_rgba(base.primary, if is_dark { 0.12 } else { 0.07 }, transparent);
        base.glow_secondary = mix_rgba(base.primary, if is_dark { 0.14 } else { 0.07 }, transparent);
        base.globe_active = base.primary;
        base.globe_inactive = base.muted_foreground;
        base.globe_surface = mix_rgba(
            base.foreground,
            if is_dark { 0.06 } else { 0.08 },
            base.background,
        );
        base.globe_routes = normalize_globe_route_colors(
            &base_globe_route_colors(is_dark),
            base.globe_active,
            base.globe_surface,
            is_dark,
        );

        // Recompute mascot colors from custom primary
        if is_dark {
            base.mascot_fur_top = mix_rgba(base.primary, 0.06, hex_color("#16102a"));
            base.mascot_edge = mix_rgba(base.primary, 0.65, hex_color("#d3d9f2"));
            base.mascot_eye_white = mix_rgba(base.primary, 0.20, hex_color("#f0e6ff"));
            base.mascot_glitch = mix_rgba(base.primary, 0.45, hex_color("#8cddf8"));
        } else {
            base.mascot_fur_top = mix_rgba(base.primary, 0.07, hex_color("#ffffff"));
            base.mascot_fur_bottom = mix_rgba(base.primary, 0.13, hex_color("#d7dfeb"));
            base.mascot_paws = mix_rgba(base.primary, 0.09, hex_color("#eef1f8"));
            base.mascot_edge = mix_rgba(base.primary, 0.50, hex_color("#35394a"));
            base.mascot_visor = mix_rgba(base.primary, 0.15, hex_color("#c5cedc"));
            base.mascot_eye_white = base.mascot_fur_top;
            base.mascot_glitch = mix_rgba(base.primary, 0.45, hex_color("#547bb8"));
        }
        base
    }

    pub fn resolve(
        preference: &str,
        is_system_dark: bool,
        custom_packs: &[CustomThemePack],
    ) -> Self {
        match preference {
            "system" => {
                if is_system_dark {
                    Self::dark()
                } else {
                    Self::light()
                }
            }
            "light" => Self::light(),
            "dark" => Self::dark(),
            other => custom_packs
                .iter()
                .find(|p| p.id == other)
                .map(Self::from_pack)
                .unwrap_or_else(Self::dark),
        }
    }

    pub fn globe_route_color(&self, index: usize) -> RgbaF32 {
        if self.globe_routes.is_empty() {
            globe_route_color(index, self.mode == ThemeModeKind::Dark)
        } else {
            self.globe_routes[index % self.globe_routes.len()]
        }
    }

    pub fn to_argb(&self) -> ResolvedPaletteArgb {
        let globe_routes = self.globe_routes.iter().map(|c| c.to_argb_u32()).collect();
        let success_foreground =
            ensure_readable_contrast(self.primary_foreground, self.success, 4.5).to_argb_u32();
        let info_foreground =
            ensure_readable_contrast(self.primary_foreground, self.info, 4.5).to_argb_u32();

        ResolvedPaletteArgb {
            id: self.id.clone(),
            name: self.name.clone(),
            mode: self.mode,
            radius: self.radius,
            globe_routes,
            background: self.background.to_argb_u32(),
            foreground: self.foreground.to_argb_u32(),
            card: self.card.to_argb_u32(),
            card_foreground: self.card_foreground.to_argb_u32(),
            popover: self.popover.to_argb_u32(),
            popover_foreground: self.popover_foreground.to_argb_u32(),
            primary: self.primary.to_argb_u32(),
            primary_foreground: self.primary_foreground.to_argb_u32(),
            glow: self.glow.to_argb_u32(),
            glow_bg: self.glow_bg.to_argb_u32(),
            glow_secondary: self.glow_secondary.to_argb_u32(),
            secondary: self.secondary.to_argb_u32(),
            secondary_foreground: self.secondary_foreground.to_argb_u32(),
            muted: self.muted.to_argb_u32(),
            muted_foreground: self.muted_foreground.to_argb_u32(),
            accent: self.accent.to_argb_u32(),
            accent_foreground: self.accent_foreground.to_argb_u32(),
            destructive: self.destructive.to_argb_u32(),
            destructive_foreground: self.destructive_foreground.to_argb_u32(),
            success: self.success.to_argb_u32(),
            success_foreground,
            warning: self.warning.to_argb_u32(),
            warning_foreground: self.warning_foreground.to_argb_u32(),
            info: self.info.to_argb_u32(),
            info_foreground,
            border: self.border.to_argb_u32(),
            input: self.input.to_argb_u32(),
            ring: self.ring.to_argb_u32(),
            sidebar: self.sidebar.to_argb_u32(),
            sidebar_foreground: self.sidebar_foreground.to_argb_u32(),
            sidebar_primary: self.sidebar_primary.to_argb_u32(),
            sidebar_primary_foreground: self.sidebar_primary_foreground.to_argb_u32(),
            sidebar_accent: self.sidebar_accent.to_argb_u32(),
            sidebar_accent_foreground: self.sidebar_accent_foreground.to_argb_u32(),
            sidebar_border: self.sidebar_border.to_argb_u32(),
            globe_active: self.globe_active.to_argb_u32(),
            globe_inactive: self.globe_inactive.to_argb_u32(),
            globe_surface: self.globe_surface.to_argb_u32(),
            log_debug: self.log_debug.to_argb_u32(),
            log_info: self.log_info.to_argb_u32(),
            log_warning: self.log_warning.to_argb_u32(),
            log_error: self.log_error.to_argb_u32(),
            log_arrow: self.log_arrow.to_argb_u32(),
            log_destination: self.log_destination.to_argb_u32(),
            log_rule: self.log_rule.to_argb_u32(),
            log_source: self.log_source.to_argb_u32(),
            log_proxy: self.log_proxy.to_argb_u32(),
            log_node: self.log_node.to_argb_u32(),
            mascot_fur_top: self.mascot_fur_top.to_argb_u32(),
            mascot_fur_bottom: self.mascot_fur_bottom.to_argb_u32(),
            mascot_paws: self.mascot_paws.to_argb_u32(),
            mascot_tag: self.mascot_tag.to_argb_u32(),
            mascot_ink: self.mascot_ink.to_argb_u32(),
            mascot_edge: self.mascot_edge.to_argb_u32(),
            mascot_visor: self.mascot_visor.to_argb_u32(),
            mascot_eye_white: self.mascot_eye_white.to_argb_u32(),
            mascot_glitch: self.mascot_glitch.to_argb_u32(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn oklch_white_and_black_and_argb_conversion() {
        let white = oklch(1.0, 0.0, 0.0, 1.0);
        assert_eq!(white.to_argb_u32(), 0xFFFF_FFFF);
        assert_eq!(white.to_hex(), "#ffffff");

        let black = oklch(0.0, 0.0, 0.0, 1.0);
        assert_eq!(black.to_argb_u32(), 0xFF00_0000);
        assert_eq!(black.to_hex(), "#000000");

        let semi_red = RgbaF32 {
            r: 1.0,
            g: 0.0,
            b: 0.0,
            a: 0.5,
        };
        assert_eq!(semi_red.to_argb_u32(), 0x80FF_0000);
    }

    #[test]
    fn mix_rgba_preserves_chromaticity_with_transparent() {
        let red = hex_color("#ff0000");
        let mixed = mix_rgba(red, 0.2, RgbaF32::TRANSPARENT);
        assert!((mixed.r - 1.0).abs() < 1e-5);
        assert!(mixed.g.abs() < 1e-5);
        assert!(mixed.b.abs() < 1e-5);
        assert!((mixed.a - 0.2).abs() < 1e-5);
        assert_eq!(
            mix_rgba(red, 0.0, RgbaF32::TRANSPARENT),
            RgbaF32::TRANSPARENT
        );
    }

    #[test]
    fn contrast_ratio_black_white_is_21() {
        let ratio = contrast_ratio(hex_color("#000000"), hex_color("#ffffff"));
        assert!((ratio - 21.0).abs() < 1e-3, "got {ratio}");
    }

    #[test]
    fn parse_css_color_supports_hex_oklch_rgb_and_hsl() {
        let fb = hex_color("#123456");
        assert_eq!(parse_css_color("#0f8", fb).to_hex(), "#00ff88");
        assert_eq!(parse_css_color("#ff00aa80", fb).to_argb_u32(), 0x80FF_00AA);
        assert_eq!(
            parse_css_color("rgb(255, 128, 0)", fb).to_hex(),
            "#ff8000"
        );
        assert_eq!(
            parse_css_color("rgba(100% 0% 50% / 50%)", fb).to_argb_u32(),
            0x80FF_0080
        );
        assert_eq!(
            parse_css_color("hsl(120, 100%, 50%)", fb).to_hex(),
            "#00ff00"
        );
        assert_eq!(
            parse_css_color("hsla(240 100% 50% / 50%)", fb).to_argb_u32(),
            0x8000_00FF
        );
        let ok = parse_css_color("oklch(0.76 0.19 149 / 0.5)", fb);
        let expected = oklch(0.76, 0.19, 149.0, 0.5);
        assert!((ok.r - expected.r).abs() < 1e-5);
        assert!((ok.g - expected.g).abs() < 1e-5);
        assert!((ok.b - expected.b).abs() < 1e-5);
        assert!((ok.a - expected.a).abs() < 1e-5);
        assert_eq!(parse_css_color("not-a-color", fb), fb);
    }

    #[test]
    fn resolve_handles_system_builtin_custom_and_fallback() {
        let mut tokens = HashMap::new();
        tokens.insert("--primary".into(), "#38bdf8".into());
        let packs = vec![CustomThemePack {
            id: "arctic".into(),
            name: "Arctic".into(),
            base: "dark".into(),
            tokens,
        }];
        assert_eq!(SemanticPalette::resolve("system", true, &packs).id, "dark");
        assert_eq!(SemanticPalette::resolve("system", false, &packs).id, "light");
        assert_eq!(SemanticPalette::resolve("light", true, &packs).id, "light");
        assert_eq!(SemanticPalette::resolve("dark", false, &packs).id, "dark");
        let custom = SemanticPalette::resolve("arctic", false, &packs);
        assert_eq!(custom.id, "arctic");
        assert_eq!(custom.mode, ThemeModeKind::Dark);
        let argb = custom.to_argb();
        assert_eq!(argb.id, "arctic");
        assert!(!argb.globe_routes.is_empty());
        assert!(
            argb.globe_routes.len() < 12,
            "expected clashing blue hues to be removed for #38bdf8, got {}",
            argb.globe_routes.len()
        );
        for &c in &argb.globe_routes {
            assert_ne!(c, argb.globe_active);
        }
        assert_eq!(SemanticPalette::resolve("missing", false, &packs).id, "dark");
    }

    #[test]
    fn rgba_to_oklch_round_trips_base_route_colors() {
        // Exact round-trip for in-gamut OKLCH colors across all 12 hues.
        for &hue in &GLOBE_ROUTE_BASE_HUES {
            let c = oklch(0.65, 0.10, hue, 1.0);
            let (l, chroma, h) = rgba_to_oklch(c);
            assert!((l - 0.65).abs() < 1e-3, "in-gamut H={hue}: L={l}");
            assert!((chroma - 0.10).abs() < 1e-3, "in-gamut H={hue}: C={chroma}");
            assert!(
                hue_distance_deg(h, hue) < 0.5,
                "in-gamut H={hue}: got H={h}"
            );
        }

        // Base route colors may clip slightly at the sRGB gamut boundary (e.g. cyan-blue).
        for is_dark in [true, false] {
            let expected_l = if is_dark { 0.76 } else { 0.56 };
            for (i, &hue) in GLOBE_ROUTE_BASE_HUES.iter().enumerate() {
                let c = globe_route_color(i, is_dark);
                let (l, chroma, h) = rgba_to_oklch(c);
                assert!(
                    (l - expected_l).abs() < 0.06,
                    "dark={is_dark} idx={i}: L={l} expected {expected_l}"
                );
                assert!(
                    (0.08..=0.18).contains(&chroma),
                    "dark={is_dark} idx={i}: C={chroma}"
                );
                assert!(
                    hue_distance_deg(h, hue) < 15.0,
                    "dark={is_dark} idx={i}: H={h} expected {hue}"
                );
            }
        }
    }

    #[test]
    fn builtin_themes_filter_out_clashing_green_hues() {
        for (name, p, is_dark) in [
            ("dark", SemanticPalette::dark(), true),
            ("light", SemanticPalette::light(), false),
        ] {
            assert!(
                p.globe_routes.len() >= 6 && p.globe_routes.len() < 12,
                "{name}: unexpected route count {}",
                p.globe_routes.len()
            );
            let raw_green_149 = globe_route_color(0, is_dark);
            let raw_cyan_180 = globe_route_color(5, is_dark);
            let raw_green_120 = globe_route_color(10, is_dark);
            assert_ne!(p.globe_route_color(0), raw_green_149);
            assert!(!p.globe_routes.contains(&raw_green_149));
            assert!(!p.globe_routes.contains(&raw_cyan_180));
            assert!(!p.globe_routes.contains(&raw_green_120));
        }
    }

    #[test]
    fn custom_themes_remove_their_own_clashing_hues() {
        let cases = [
            ("#38bdf8", 210.0_f32), // blue
            ("#a855f7", 285.0_f32), // purple
            ("#f97316", 38.0_f32),  // orange
            ("#ec4899", 345.0_f32), // pink
            ("#eab308", 82.0_f32),  // yellow
        ];
        for (primary, expected_clashing_hue) in cases {
            let mut tokens = HashMap::new();
            tokens.insert("--primary".into(), primary.into());
            let pack = CustomThemePack {
                id: "custom-test".into(),
                name: "Custom Test".into(),
                base: "dark".into(),
                tokens,
            };
            let p = SemanticPalette::from_pack(&pack);
            assert!(
                p.globe_routes.len() >= 6 && p.globe_routes.len() < 12,
                "primary={primary}: unexpected route count {}",
                p.globe_routes.len()
            );
            for &rc in &p.globe_routes {
                let (_, _, h) = rgba_to_oklch(rc);
                assert!(
                    hue_distance_deg(h, expected_clashing_hue) >= 20.0,
                    "primary={primary}: retained clashing hue {h:.1} near {expected_clashing_hue}"
                );
            }
        }
    }

    #[test]
    fn monochrome_theme_keeps_all_12_route_colors() {
        let mut tokens = HashMap::new();
        tokens.insert("--background".into(), "oklch(0.13 0.005 260)".into());
        tokens.insert("--foreground".into(), "oklch(0.96 0.004 260)".into());
        tokens.insert("--card".into(), "oklch(0.18 0.006 260)".into());
        tokens.insert("--primary".into(), "#f4f4f5".into());
        tokens.insert("--primary-foreground".into(), "#111113".into());
        let pack = CustomThemePack {
            id: "mono".into(),
            name: "Mono".into(),
            base: "dark".into(),
            tokens,
        };
        let p = SemanticPalette::from_pack(&pack);
        assert_eq!(p.globe_routes.len(), 12);
    }

    #[test]
    fn extreme_mid_gray_surface_falls_back_to_readable_colors() {
        let mid_gray = hex_color("#7d7d7d");
        let candidates = base_globe_route_colors(false);
        let result = normalize_globe_route_colors(&candidates, mid_gray, mid_gray, false);
        assert!(!result.is_empty());
        assert!(result.len() <= 4);
        for c in result {
            let ratio = contrast_ratio(c, mid_gray);
            assert!(
                ratio >= 2.0,
                "fallback color {} has low contrast {ratio:.2} on #7d7d7d",
                c.to_hex()
            );
        }
    }
}
