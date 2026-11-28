//! OKLCH / OKLab theme engine ported 1-to-1 from `QzyriumVPN/src/shared/theme.ts`.

use gpui::{App, Global, Hsla, Rgba, WindowAppearance};
use gpui_component::{Theme, ThemeMode};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeModeKind {
    Light,
    Dark,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomThemePack {
    pub id: String,
    pub name: String,
    pub mode: ThemeModeKind,
    #[serde(default)]
    pub colors: HashMap<String, String>,
}

#[derive(Debug, Clone)]
pub struct QzyriumPalette {
    pub id: String,
    pub name: String,
    pub mode: ThemeModeKind,
    pub background: Hsla,
    pub foreground: Hsla,
    pub card: Hsla,
    pub card_foreground: Hsla,
    pub popover: Hsla,
    pub popover_foreground: Hsla,
    pub primary: Hsla,
    pub primary_foreground: Hsla,
    pub glow: Hsla,
    pub glow_bg: Hsla,
    pub glow_secondary: Hsla,
    pub secondary: Hsla,
    pub secondary_foreground: Hsla,
    pub muted: Hsla,
    pub muted_foreground: Hsla,
    pub accent: Hsla,
    pub accent_foreground: Hsla,
    pub destructive: Hsla,
    pub destructive_foreground: Hsla,
    pub success: Hsla,
    pub warning: Hsla,
    pub border: Hsla,
    pub input: Hsla,
    pub ring: Hsla,
    pub sidebar: Hsla,
    pub sidebar_foreground: Hsla,
    pub sidebar_primary: Hsla,
    pub sidebar_primary_foreground: Hsla,
    pub sidebar_accent: Hsla,
    pub sidebar_accent_foreground: Hsla,
    pub sidebar_border: Hsla,
    pub globe_active: Hsla,
    pub globe_inactive: Hsla,
    pub globe_surface: Hsla,
    // TourMascot theme-adaptive colors
    pub mascot_fur_top: Hsla,
    pub mascot_fur_bottom: Hsla,
    pub mascot_paws: Hsla,
    pub mascot_tag: Hsla,
    pub mascot_ink: Hsla,
    pub mascot_edge: Hsla,
    pub mascot_visor: Hsla,
    pub mascot_eye_white: Hsla,
    pub mascot_glitch: Hsla,
}

impl Global for QzyriumPalette {}

/// Convert OKLCH (L in 0..1, C >= 0, H in degrees, alpha 0..1) to sRGB `Hsla`.
pub fn oklch(l: f32, c: f32, h_deg: f32, alpha: f32) -> Hsla {
    let h_rad = h_deg.to_radians();
    let a = c * h_rad.cos();
    let b = c * h_rad.sin();
    oklab_to_hsla(l, a, b, alpha)
}

pub fn oklab_to_hsla(l: f32, a: f32, b: f32, alpha: f32) -> Hsla {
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

    Rgba {
        r: to_srgb(lin_r),
        g: to_srgb(lin_g),
        b: to_srgb(lin_b),
        a: alpha.clamp(0.0, 1.0),
    }
    .into()
}

/// Mix two sRGB colors linearly (approximating CSS `color-mix(in oklch, a p%, b)`).
pub fn mix_hsla(c1: Hsla, weight1: f32, c2: Hsla) -> Hsla {
    let r1 = c1.to_rgb();
    let r2 = c2.to_rgb();
    let w1 = weight1.clamp(0.0, 1.0);
    let w2 = 1.0 - w1;
    Rgba {
        r: r1.r * w1 + r2.r * w2,
        g: r1.g * w1 + r2.g * w2,
        b: r1.b * w1 + r2.b * w2,
        a: r1.a * w1 + r2.a * w2,
    }
    .into()
}

pub fn hex_color(hex: &str) -> Hsla {
    let hex = hex.trim().trim_start_matches('#');
    let parse_byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).unwrap_or(0) as f32 / 255.0;
    match hex.len() {
        3 => {
            let r = u8::from_str_radix(&hex[0..1], 16).unwrap_or(0) as f32 / 15.0;
            let g = u8::from_str_radix(&hex[1..2], 16).unwrap_or(0) as f32 / 15.0;
            let b = u8::from_str_radix(&hex[2..3], 16).unwrap_or(0) as f32 / 15.0;
            Rgba { r, g, b, a: 1.0 }.into()
        }
        6 => Rgba {
            r: parse_byte(0),
            g: parse_byte(2),
            b: parse_byte(4),
            a: 1.0,
        }
        .into(),
        8 => Rgba {
            r: parse_byte(0),
            g: parse_byte(2),
            b: parse_byte(4),
            a: parse_byte(6),
        }
        .into(),
        _ => Rgba {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 1.0,
        }
        .into(),
    }
}

pub fn hsla_to_hex(c: Hsla) -> String {
    let rgb = c.to_rgb();
    format!(
        "#{:02x}{:02x}{:02x}",
        (rgb.r.clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgb.g.clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgb.b.clamp(0.0, 1.0) * 255.0).round() as u8
    )
}

/// Parse CSS color strings (`oklch(...)`, `#hex`, `rgb(...)`) into `Hsla`.
pub fn parse_css_color(raw: &str, fallback: Hsla) -> Hsla {
    let s = raw.trim();
    if s.starts_with('#') {
        return hex_color(s);
    }
    if let Some(inner) = s.strip_prefix("oklch(").and_then(|v| v.strip_suffix(')')) {
        let (coords_part, alpha_part) = match inner.split_once('/') {
            Some((left, right)) => (left.trim(), Some(right.trim())),
            None => (inner.trim(), None),
        };
        let nums: Vec<f32> = coords_part
            .split_whitespace()
            .filter_map(|t| {
                if let Some(pct) = t.strip_suffix('%') {
                    pct.parse::<f32>().ok().map(|v| v / 100.0)
                } else {
                    t.parse::<f32>().ok()
                }
            })
            .collect();
        if nums.len() >= 3 {
            let alpha = alpha_part
                .and_then(|a| {
                    if let Some(pct) = a.strip_suffix('%') {
                        pct.parse::<f32>().ok().map(|v| v / 100.0)
                    } else {
                        a.parse::<f32>().ok()
                    }
                })
                .unwrap_or(1.0);
            return oklch(nums[0], nums[1], nums[2], alpha);
        }
    }
    fallback
}

impl QzyriumPalette {
    pub fn light() -> Self {
        let background = oklch(0.975, 0.002, 160.0, 1.0);
        let foreground = oklch(0.17, 0.004, 160.0, 1.0);
        let primary = oklch(0.6, 0.19, 149.0, 1.0);
        let transparent = Rgba { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }.into();
        let card = oklch(0.995, 0.001, 160.0, 1.0);
        let border = oklch(0.91, 0.003, 160.0, 1.0);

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
            primary_foreground: oklch(0.99, 0.01, 149.0, 1.0),
            glow: mix_hsla(primary, 0.35, transparent),
            glow_bg: mix_hsla(primary, 0.07, transparent),
            glow_secondary: mix_hsla(primary, 0.07, transparent),
            secondary: oklch(0.95, 0.003, 160.0, 1.0),
            secondary_foreground: oklch(0.22, 0.004, 160.0, 1.0),
            muted: oklch(0.95, 0.003, 160.0, 1.0),
            muted_foreground: oklch(0.40, 0.005, 160.0, 1.0),
            accent: oklch(0.95, 0.03, 149.0, 1.0),
            accent_foreground: oklch(0.36, 0.1, 149.0, 1.0),
            destructive: oklch(0.577, 0.215, 27.0, 1.0),
            destructive_foreground: oklch(0.99, 0.005, 27.0, 1.0),
            success: oklch(0.58, 0.11, 178.0, 1.0),
            warning: oklch(0.68, 0.15, 62.0, 1.0),
            border,
            input: border,
            ring: primary,
            sidebar: oklch(0.985, 0.0015, 160.0, 1.0),
            sidebar_foreground: foreground,
            sidebar_primary: primary,
            sidebar_primary_foreground: oklch(0.99, 0.01, 149.0, 1.0),
            sidebar_accent: oklch(0.935, 0.003, 160.0, 1.0),
            sidebar_accent_foreground: foreground,
            sidebar_border: border,
            globe_active: primary,
            globe_inactive: oklch(0.40, 0.005, 160.0, 1.0),
            globe_surface: mix_hsla(foreground, 0.08, background),
            mascot_fur_top: mix_hsla(primary, 0.07, hex_color("#ffffff")),
            mascot_fur_bottom: mix_hsla(primary, 0.13, hex_color("#d7dfeb")),
            mascot_paws: mix_hsla(primary, 0.09, hex_color("#eef1f8")),
            mascot_tag: hex_color("#f9fafc"),
            mascot_ink: hex_color("#222532"),
            mascot_edge: mix_hsla(primary, 0.50, hex_color("#35394a")),
            mascot_visor: mix_hsla(primary, 0.15, hex_color("#c5cedc")),
            mascot_eye_white: mix_hsla(primary, 0.07, hex_color("#ffffff")),
            mascot_glitch: mix_hsla(primary, 0.45, hex_color("#547bb8")),
        }
    }

    pub fn dark() -> Self {
        let background = oklch(0.115, 0.002, 165.0, 1.0);
        let foreground = oklch(0.965, 0.003, 160.0, 1.0);
        let primary = oklch(0.76, 0.19, 149.0, 1.0);
        let transparent = Rgba { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }.into();
        let border = oklch(1.0, 0.0, 0.0, 0.08);
        let muted_fg = oklch(0.7, 0.005, 160.0, 1.0);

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
            glow: mix_hsla(primary, 0.45, transparent),
            glow_bg: mix_hsla(primary, 0.12, transparent),
            glow_secondary: mix_hsla(primary, 0.14, transparent),
            secondary: oklch(0.20, 0.004, 165.0, 1.0),
            secondary_foreground: foreground,
            muted: oklch(0.18, 0.003, 165.0, 1.0),
            muted_foreground: muted_fg,
            accent: oklch(0.29, 0.06, 149.0, 1.0),
            accent_foreground: oklch(0.88, 0.13, 149.0, 1.0),
            destructive: oklch(0.7, 0.18, 22.0, 1.0),
            destructive_foreground: oklch(0.12, 0.02, 22.0, 1.0),
            success: oklch(0.76, 0.11, 178.0, 1.0),
            warning: oklch(0.8, 0.15, 75.0, 1.0),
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
            globe_surface: mix_hsla(foreground, 0.06, background),
            mascot_fur_top: mix_hsla(primary, 0.06, hex_color("#16102a")),
            mascot_fur_bottom: hex_color("#08060e"),
            mascot_paws: hex_color("#0e0a18"),
            mascot_tag: hex_color("#12101e"),
            mascot_ink: hex_color("#040208"),
            mascot_edge: mix_hsla(primary, 0.65, hex_color("#d3d9f2")),
            mascot_visor: hex_color("#0c0816"),
            mascot_eye_white: mix_hsla(primary, 0.20, hex_color("#f0e6ff")),
            mascot_glitch: mix_hsla(primary, 0.45, hex_color("#8cddf8")),
        }
    }

    pub fn from_pack(pack: &CustomThemePack) -> Self {
        let mut base = match pack.mode {
            ThemeModeKind::Light => Self::light(),
            ThemeModeKind::Dark => Self::dark(),
        };
        base.id = pack.id.clone();
        base.name = pack.name.clone();

        let get = |k: &str, def: Hsla| -> Hsla {
            pack.colors
                .get(k)
                .map(|v| parse_css_color(v, def))
                .unwrap_or(def)
        };

        base.background = get("--background", base.background);
        base.foreground = get("--foreground", base.foreground);
        base.card = get("--card", base.card);
        base.card_foreground = get("--card-foreground", base.card_foreground);
        base.popover = get("--popover", base.popover);
        base.popover_foreground = get("--popover-foreground", base.popover_foreground);
        base.primary = get("--primary", base.primary);
        base.primary_foreground = get("--primary-foreground", base.primary_foreground);
        base.secondary = get("--secondary", base.secondary);
        base.secondary_foreground = get("--secondary-foreground", base.secondary_foreground);
        base.muted = get("--muted", base.muted);
        base.muted_foreground = get("--muted-foreground", base.muted_foreground);
        base.accent = get("--accent", base.accent);
        base.accent_foreground = get("--accent-foreground", base.accent_foreground);
        base.destructive = get("--destructive", base.destructive);
        base.destructive_foreground = get("--destructive-foreground", base.destructive_foreground);
        base.success = get("--success", base.success);
        base.warning = get("--warning", base.warning);
        base.border = get("--border", base.border);
        base.input = get("--input", base.input);
        base.ring = get("--ring", base.ring);
        base.sidebar = get("--sidebar", base.sidebar);
        base.sidebar_foreground = get("--sidebar-foreground", base.sidebar_foreground);
        base.sidebar_primary = get("--sidebar-primary", base.sidebar_primary);
        base.sidebar_primary_foreground =
            get("--sidebar-primary-foreground", base.sidebar_primary_foreground);
        base.sidebar_accent = get("--sidebar-accent", base.sidebar_accent);
        base.sidebar_accent_foreground =
            get("--sidebar-accent-foreground", base.sidebar_accent_foreground);
        base.sidebar_border = get("--sidebar-border", base.sidebar_border);

        let transparent = Rgba { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }.into();
        let is_dark = base.mode == ThemeModeKind::Dark;
        base.glow = mix_hsla(base.primary, if is_dark { 0.45 } else { 0.35 }, transparent);
        base.glow_bg = mix_hsla(base.primary, if is_dark { 0.12 } else { 0.07 }, transparent);
        base.glow_secondary =
            mix_hsla(base.primary, if is_dark { 0.14 } else { 0.07 }, transparent);
        base.globe_active = base.primary;
        base.globe_inactive = base.muted_foreground;
        base.globe_surface = mix_hsla(
            base.foreground,
            if is_dark { 0.06 } else { 0.08 },
            base.background,
        );
        base
    }

    pub fn resolve(
        preference: &str,
        appearance: WindowAppearance,
        custom_packs: &[CustomThemePack],
    ) -> Self {
        match preference {
            "system" => match appearance {
                WindowAppearance::Light | WindowAppearance::VibrantLight => Self::light(),
                _ => Self::dark(),
            },
            "light" => Self::light(),
            "dark" => Self::dark(),
            other => custom_packs
                .iter()
                .find(|p| p.id == other)
                .map(Self::from_pack)
                .unwrap_or_else(Self::dark),
        }
    }

    /// Synchronize QzyriumPalette into GPUI global state and `gpui_component::Theme`.
    pub fn apply(&self, cx: &mut App) {
        cx.set_global(self.clone());

        let mode = match self.mode {
            ThemeModeKind::Light => ThemeMode::Light,
            ThemeModeKind::Dark => ThemeMode::Dark,
        };
        Theme::change(mode, None, cx);

        let p = self.clone();
        let theme = Theme::global_mut(cx);
        theme.font_family = "Science Gothic".into();
        theme.background = p.background;
        theme.foreground = p.foreground;
        theme.border = p.border;
        theme.input = p.input;
        theme.ring = p.ring;
        theme.primary = p.primary;
        theme.primary_foreground = p.primary_foreground;
        theme.primary_hover = p.primary.opacity(0.9);
        theme.primary_active = p.primary.opacity(0.8);
        theme.secondary = p.secondary;
        theme.secondary_foreground = p.secondary_foreground;
        theme.secondary_hover = p.secondary.opacity(0.85);
        theme.secondary_active = p.secondary.opacity(0.75);
        theme.muted = p.muted;
        theme.muted_foreground = p.muted_foreground;
        theme.accent = p.accent;
        theme.accent_foreground = p.accent_foreground;
        theme.danger = p.destructive;
        theme.danger_foreground = p.destructive_foreground;
        theme.danger_hover = p.destructive.opacity(0.9);
        theme.danger_active = p.destructive.opacity(0.8);
        theme.success = p.success;
        theme.warning = p.warning;
        theme.popover = p.popover;
        theme.popover_foreground = p.popover_foreground;
        theme.sidebar = p.sidebar;
        theme.sidebar_foreground = p.sidebar_foreground;
        theme.sidebar_primary = p.sidebar_primary;
        theme.sidebar_primary_foreground = p.sidebar_primary_foreground;
        theme.sidebar_accent = p.sidebar_accent;
        theme.sidebar_accent_foreground = p.sidebar_accent_foreground;
        theme.sidebar_border = p.sidebar_border;
        theme.title_bar = p.sidebar;
        theme.title_bar_border = p.border;
        theme.radius = gpui::px(10.0);
        theme.radius_lg = gpui::px(14.0);
    }
}

pub trait ActiveQzyriumPalette {
    fn palette(&self) -> &QzyriumPalette;
}

impl ActiveQzyriumPalette for App {
    fn palette(&self) -> &QzyriumPalette {
        self.global::<QzyriumPalette>()
    }
}
