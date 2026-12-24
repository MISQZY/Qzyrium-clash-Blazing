//! CSS color string parsing (`#hex`, `oklch(...)`, `rgb/rgba(...)`, `hsl/hsla(...)`)
//! and hex formatting.

use super::color_space::{hsl_to_rgba, oklch};
use super::RgbaF32;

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
