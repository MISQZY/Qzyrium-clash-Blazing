//! Platform-agnostic OKLCH / OKLab / WCAG contrast engine and semantic palette resolver.
//! Ported 1-to-1 from `QzyriumVPN/src/shared/theme.ts` and `lib/contrast.ts`.

mod color_space;
mod css;
#[cfg(test)]
mod tests;

pub use color_space::{
    base_globe_route_colors, contrast_ratio, ensure_readable_contrast, ensure_readable_on_surfaces,
    globe_route_color, hsl_to_rgba, mix_rgba, normalize_globe_route_colors, oklab_distance,
    oklab_to_rgba, oklch, relative_luminance, rgba_to_oklab, rgba_to_oklch, GLOBE_ROUTE_BASE_HUES,
};
pub use css::{hex_color, parse_css_color, parse_hex_color, rgba_to_hex};

use super::seasonal::{
    active_seasonal_theme_on, active_seasonal_theme_today, seasonal_theme_by_id, MonthDay,
    SeasonalEffect, SeasonalThemeSpec,
};
use super::CustomThemePack;
use serde::{Deserialize, Serialize};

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
    pub seasonal_effect: Option<SeasonalEffect>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedPaletteArgb {
    pub id: String,
    pub name: String,
    pub mode: ThemeModeKind,
    pub radius: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seasonal_effect: Option<SeasonalEffect>,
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
            seasonal_effect: None,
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
            seasonal_effect: None,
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

        let default_secondary = mix_rgba(
            base.foreground,
            if is_dark { 0.09 } else { 0.05 },
            base.card,
        );
        base.secondary = get("--secondary", default_secondary);
        base.secondary_foreground = ensure_readable_contrast(
            get("--secondary-foreground", base.foreground),
            base.secondary,
            4.5,
        );

        let default_muted = mix_rgba(
            base.foreground,
            if is_dark { 0.07 } else { 0.04 },
            base.card,
        );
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
        base.accent_foreground =
            ensure_readable_contrast(get("--accent-foreground", base.primary), base.accent, 4.5);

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
        base.info =
            ensure_readable_on_surfaces(get("--info", base.info), base.card, base.background, 3.0);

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
        base.glow_secondary =
            mix_rgba(base.primary, if is_dark { 0.14 } else { 0.07 }, transparent);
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

    pub fn from_seasonal(spec: &SeasonalThemeSpec) -> Self {
        let mut palette = Self::from_pack(&spec.to_pack());
        palette.seasonal_effect = spec.effect;
        palette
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
            other => {
                if let Some(spec) = seasonal_theme_by_id(other) {
                    Self::from_seasonal(spec)
                } else {
                    custom_packs
                        .iter()
                        .find(|p| p.id == other)
                        .map(Self::from_pack)
                        .unwrap_or_else(Self::dark)
                }
            }
        }
    }

    /// Resolves the effective palette applying optional seasonal themes with highest priority.
    pub fn resolve_with_seasonal(
        preference: &str,
        is_system_dark: bool,
        custom_packs: &[CustomThemePack],
        seasonal_enabled: bool,
    ) -> Self {
        if seasonal_enabled {
            if let Some(spec) = active_seasonal_theme_today() {
                return Self::from_seasonal(spec);
            }
        }
        Self::resolve(preference, is_system_dark, custom_packs)
    }

    /// Deterministic variant of [`Self::resolve_with_seasonal`] for tests and previews.
    pub fn resolve_with_seasonal_on(
        preference: &str,
        is_system_dark: bool,
        custom_packs: &[CustomThemePack],
        seasonal_enabled: bool,
        date: MonthDay,
    ) -> Self {
        if seasonal_enabled {
            if let Some(spec) = active_seasonal_theme_on(date) {
                return Self::from_seasonal(spec);
            }
        }
        Self::resolve(preference, is_system_dark, custom_packs)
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
            seasonal_effect: self.seasonal_effect,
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
