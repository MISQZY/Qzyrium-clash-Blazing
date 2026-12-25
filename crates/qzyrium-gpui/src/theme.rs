//! GPUI adapter over `qzyrium_core::themes::palette`.

use gpui::{App, Global, Hsla, Rgba, SharedString, WindowAppearance};
use gpui_component::{Theme, ThemeMode};
use qzyrium_core::themes::palette::{self, RgbaF32, SemanticPalette};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;

pub use qzyrium_core::themes::palette::ThemeModeKind;
pub use qzyrium_core::{
    active_seasonal_theme_on, active_seasonal_theme_today, MonthDay, SeasonalEffect,
    SeasonalThemeSpec,
};

pub const DISPLAY_FONT_FAMILY: &str = "Science Gothic";

pub fn default_mono_font_family() -> &'static str {
    if cfg!(windows) {
        "Consolas"
    } else if cfg!(target_os = "macos") {
        "Menlo"
    } else {
        "monospace"
    }
}

pub fn mono_font(cx: &App) -> SharedString {
    cx.try_global::<Theme>()
        .map(|t| t.mono_font_family.clone())
        .unwrap_or_else(|| default_mono_font_family().into())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomThemePack {
    pub id: String,
    pub name: String,
    #[serde(alias = "base")]
    pub mode: ThemeModeKind,
    #[serde(default, alias = "tokens")]
    pub colors: HashMap<String, String>,
}

impl CustomThemePack {
    fn to_core(&self) -> qzyrium_core::CustomThemePack {
        qzyrium_core::CustomThemePack {
            id: self.id.clone(),
            name: self.name.clone(),
            base: match self.mode {
                ThemeModeKind::Light => "light".to_string(),
                ThemeModeKind::Dark => "dark".to_string(),
            },
            tokens: self.colors.clone(),
        }
    }
}

impl From<qzyrium_core::CustomThemePack> for CustomThemePack {
    fn from(p: qzyrium_core::CustomThemePack) -> Self {
        Self {
            id: p.id,
            name: p.name,
            mode: if p.base.eq_ignore_ascii_case("light") {
                ThemeModeKind::Light
            } else {
                ThemeModeKind::Dark
            },
            colors: p.tokens,
        }
    }
}

#[inline]
fn hsla_to_rgba_f32(c: Hsla) -> RgbaF32 {
    let rgb = c.to_rgb();
    RgbaF32 {
        r: rgb.r,
        g: rgb.g,
        b: rgb.b,
        a: rgb.a,
    }
}

#[inline]
fn rgba_f32_to_hsla(c: RgbaF32) -> Hsla {
    Rgba {
        r: c.r,
        g: c.g,
        b: c.b,
        a: c.a,
    }
    .into()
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
    pub warning_foreground: Hsla,
    pub info: Hsla,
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
    pub globe_routes: Arc<[Hsla]>,
    // Log presentation semantic tokens
    pub log_debug: Hsla,
    pub log_info: Hsla,
    pub log_warning: Hsla,
    pub log_error: Hsla,
    pub log_arrow: Hsla,
    pub log_destination: Hsla,
    pub log_rule: Hsla,
    pub log_source: Hsla,
    pub log_proxy: Hsla,
    pub log_node: Hsla,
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
    pub radius: f32,
    pub seasonal_effect: Option<SeasonalEffect>,
}

impl Global for QzyriumPalette {}

impl From<SemanticPalette> for QzyriumPalette {
    fn from(s: SemanticPalette) -> Self {
        Self {
            id: s.id,
            name: s.name,
            mode: s.mode,
            background: rgba_f32_to_hsla(s.background),
            foreground: rgba_f32_to_hsla(s.foreground),
            card: rgba_f32_to_hsla(s.card),
            card_foreground: rgba_f32_to_hsla(s.card_foreground),
            popover: rgba_f32_to_hsla(s.popover),
            popover_foreground: rgba_f32_to_hsla(s.popover_foreground),
            primary: rgba_f32_to_hsla(s.primary),
            primary_foreground: rgba_f32_to_hsla(s.primary_foreground),
            glow: rgba_f32_to_hsla(s.glow),
            glow_bg: rgba_f32_to_hsla(s.glow_bg),
            glow_secondary: rgba_f32_to_hsla(s.glow_secondary),
            secondary: rgba_f32_to_hsla(s.secondary),
            secondary_foreground: rgba_f32_to_hsla(s.secondary_foreground),
            muted: rgba_f32_to_hsla(s.muted),
            muted_foreground: rgba_f32_to_hsla(s.muted_foreground),
            accent: rgba_f32_to_hsla(s.accent),
            accent_foreground: rgba_f32_to_hsla(s.accent_foreground),
            destructive: rgba_f32_to_hsla(s.destructive),
            destructive_foreground: rgba_f32_to_hsla(s.destructive_foreground),
            success: rgba_f32_to_hsla(s.success),
            warning: rgba_f32_to_hsla(s.warning),
            warning_foreground: rgba_f32_to_hsla(s.warning_foreground),
            info: rgba_f32_to_hsla(s.info),
            border: rgba_f32_to_hsla(s.border),
            input: rgba_f32_to_hsla(s.input),
            ring: rgba_f32_to_hsla(s.ring),
            sidebar: rgba_f32_to_hsla(s.sidebar),
            sidebar_foreground: rgba_f32_to_hsla(s.sidebar_foreground),
            sidebar_primary: rgba_f32_to_hsla(s.sidebar_primary),
            sidebar_primary_foreground: rgba_f32_to_hsla(s.sidebar_primary_foreground),
            sidebar_accent: rgba_f32_to_hsla(s.sidebar_accent),
            sidebar_accent_foreground: rgba_f32_to_hsla(s.sidebar_accent_foreground),
            sidebar_border: rgba_f32_to_hsla(s.sidebar_border),
            globe_active: rgba_f32_to_hsla(s.globe_active),
            globe_inactive: rgba_f32_to_hsla(s.globe_inactive),
            globe_surface: rgba_f32_to_hsla(s.globe_surface),
            globe_routes: s.globe_routes.into_iter().map(rgba_f32_to_hsla).collect(),
            log_debug: rgba_f32_to_hsla(s.log_debug),
            log_info: rgba_f32_to_hsla(s.log_info),
            log_warning: rgba_f32_to_hsla(s.log_warning),
            log_error: rgba_f32_to_hsla(s.log_error),
            log_arrow: rgba_f32_to_hsla(s.log_arrow),
            log_destination: rgba_f32_to_hsla(s.log_destination),
            log_rule: rgba_f32_to_hsla(s.log_rule),
            log_source: rgba_f32_to_hsla(s.log_source),
            log_proxy: rgba_f32_to_hsla(s.log_proxy),
            log_node: rgba_f32_to_hsla(s.log_node),
            mascot_fur_top: rgba_f32_to_hsla(s.mascot_fur_top),
            mascot_fur_bottom: rgba_f32_to_hsla(s.mascot_fur_bottom),
            mascot_paws: rgba_f32_to_hsla(s.mascot_paws),
            mascot_tag: rgba_f32_to_hsla(s.mascot_tag),
            mascot_ink: rgba_f32_to_hsla(s.mascot_ink),
            mascot_edge: rgba_f32_to_hsla(s.mascot_edge),
            mascot_visor: rgba_f32_to_hsla(s.mascot_visor),
            mascot_eye_white: rgba_f32_to_hsla(s.mascot_eye_white),
            mascot_glitch: rgba_f32_to_hsla(s.mascot_glitch),
            radius: s.radius,
            seasonal_effect: s.seasonal_effect,
        }
    }
}

/// 12 distinct globe route accent colors matching Electron's `globe-palette.ts`.
pub fn globe_route_color(index: usize, is_dark: bool) -> Hsla {
    rgba_f32_to_hsla(palette::globe_route_color(index, is_dark))
}

/// Filter out candidate globe tunnel colors that could blend into the theme's globe colors.
pub fn normalize_globe_route_colors(
    candidates: &[Hsla],
    globe_active: Hsla,
    globe_surface: Hsla,
    is_dark: bool,
) -> Vec<Hsla> {
    let raw: Vec<RgbaF32> = candidates.iter().copied().map(hsla_to_rgba_f32).collect();
    palette::normalize_globe_route_colors(
        &raw,
        hsla_to_rgba_f32(globe_active),
        hsla_to_rgba_f32(globe_surface),
        is_dark,
    )
    .into_iter()
    .map(rgba_f32_to_hsla)
    .collect()
}

/// Convert OKLCH (L in 0..1, C >= 0, H in degrees, alpha 0..1) to sRGB `Hsla`.
pub fn oklch(l: f32, c: f32, h_deg: f32, alpha: f32) -> Hsla {
    rgba_f32_to_hsla(palette::oklch(l, c, h_deg, alpha))
}

pub fn oklab_to_hsla(l: f32, a: f32, b: f32, alpha: f32) -> Hsla {
    rgba_f32_to_hsla(palette::oklab_to_rgba(l, a, b, alpha))
}

pub fn mix_hsla(c1: Hsla, weight1: f32, c2: Hsla) -> Hsla {
    rgba_f32_to_hsla(palette::mix_rgba(
        hsla_to_rgba_f32(c1),
        weight1,
        hsla_to_rgba_f32(c2),
    ))
}

pub fn contrast_ratio(a: Hsla, b: Hsla) -> f32 {
    palette::contrast_ratio(hsla_to_rgba_f32(a), hsla_to_rgba_f32(b))
}

pub fn ensure_readable_contrast(fg: Hsla, bg: Hsla, min_ratio: f32) -> Hsla {
    rgba_f32_to_hsla(palette::ensure_readable_contrast(
        hsla_to_rgba_f32(fg),
        hsla_to_rgba_f32(bg),
        min_ratio,
    ))
}

/// Adjust `fg` just enough so it satisfies `min_ratio` contrast on BOTH `bg1` and `bg2`.
pub fn ensure_readable_on_surfaces(fg: Hsla, bg1: Hsla, bg2: Hsla, min_ratio: f32) -> Hsla {
    rgba_f32_to_hsla(palette::ensure_readable_on_surfaces(
        hsla_to_rgba_f32(fg),
        hsla_to_rgba_f32(bg1),
        hsla_to_rgba_f32(bg2),
        min_ratio,
    ))
}

pub fn hex_color(hex: &str) -> Hsla {
    rgba_f32_to_hsla(palette::hex_color(hex))
}

pub fn hsla_to_hex(c: Hsla) -> String {
    palette::rgba_to_hex(hsla_to_rgba_f32(c))
}

/// Parse CSS color strings (`#hex`, `oklch(...)`, `rgb(...)`, `rgba(...)`, `hsl(...)`) into `Hsla`.
pub fn parse_css_color(raw: &str, fallback: Hsla) -> Hsla {
    rgba_f32_to_hsla(palette::parse_css_color(raw, hsla_to_rgba_f32(fallback)))
}

impl QzyriumPalette {
    pub fn light() -> Self {
        SemanticPalette::light().into()
    }

    pub fn dark() -> Self {
        SemanticPalette::dark().into()
    }

    pub fn from_pack(pack: &CustomThemePack) -> Self {
        SemanticPalette::from_pack(&pack.to_core()).into()
    }

    pub fn from_seasonal(spec: &SeasonalThemeSpec) -> Self {
        SemanticPalette::from_seasonal(spec).into()
    }

    pub fn globe_route_color(&self, index: usize) -> Hsla {
        if self.globe_routes.is_empty() {
            globe_route_color(index, self.mode == ThemeModeKind::Dark)
        } else {
            self.globe_routes[index % self.globe_routes.len()]
        }
    }

    pub fn resolve(
        preference: &str,
        appearance: WindowAppearance,
        custom_packs: &[CustomThemePack],
    ) -> Self {
        let is_system_dark = !matches!(
            appearance,
            WindowAppearance::Light | WindowAppearance::VibrantLight
        );
        let core_packs: Vec<qzyrium_core::CustomThemePack> =
            custom_packs.iter().map(CustomThemePack::to_core).collect();
        SemanticPalette::resolve(preference, is_system_dark, &core_packs).into()
    }

    /// Resolves the active palette giving enabled seasonal themes the highest priority.
    pub fn resolve_with_seasonal(
        preference: &str,
        appearance: WindowAppearance,
        custom_packs: &[CustomThemePack],
        seasonal_enabled: bool,
    ) -> Self {
        let is_system_dark = !matches!(
            appearance,
            WindowAppearance::Light | WindowAppearance::VibrantLight
        );
        let core_packs: Vec<qzyrium_core::CustomThemePack> =
            custom_packs.iter().map(CustomThemePack::to_core).collect();
        SemanticPalette::resolve_with_seasonal(
            preference,
            is_system_dark,
            &core_packs,
            seasonal_enabled,
        )
        .into()
    }

    /// Deterministic variant of [`Self::resolve_with_seasonal`] for tests and previews.
    pub fn resolve_with_seasonal_on(
        preference: &str,
        appearance: WindowAppearance,
        custom_packs: &[CustomThemePack],
        seasonal_enabled: bool,
        date: MonthDay,
    ) -> Self {
        let is_system_dark = !matches!(
            appearance,
            WindowAppearance::Light | WindowAppearance::VibrantLight
        );
        let core_packs: Vec<qzyrium_core::CustomThemePack> =
            custom_packs.iter().map(CustomThemePack::to_core).collect();
        SemanticPalette::resolve_with_seasonal_on(
            preference,
            is_system_dark,
            &core_packs,
            seasonal_enabled,
            date,
        )
        .into()
    }

    pub fn apply(&self, cx: &mut App) {
        cx.set_global(self.clone());

        let mode = match self.mode {
            ThemeModeKind::Light => ThemeMode::Light,
            ThemeModeKind::Dark => ThemeMode::Dark,
        };
        Theme::change(mode, None, cx);

        let p = self.clone();
        Theme::update(cx, |theme| {
            theme.font_family = DISPLAY_FONT_FAMILY.into();
            theme.mono_font_family = default_mono_font_family().into();
            theme.background = p.background;
            theme.foreground = p.foreground;
            theme.border = p.border;
            theme.window_border = p.border;
            theme.input = p.input;
            theme.ring = p.ring;
            theme.caret = p.primary;
            theme.selection = p.primary.opacity(0.28);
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
            theme.success_foreground =
                ensure_readable_contrast(p.primary_foreground, p.success, 4.5);
            theme.warning = p.warning;
            theme.warning_foreground = p.warning_foreground;
            theme.info = p.info;
            theme.info_foreground = ensure_readable_contrast(p.primary_foreground, p.info, 4.5);
            theme.popover = p.popover;
            theme.popover_foreground = p.popover_foreground;
            theme.colors.list = p.card;
            theme.list_head = p.muted;
            theme.list_even = mix_hsla(p.muted, 0.35, p.card);
            theme.list_hover = p.muted;
            theme.list_active = p.accent;
            theme.list_active_border = p.primary.opacity(0.5);
            theme.link = p.primary;
            theme.link_hover = p.primary.opacity(0.85);
            theme.link_active = p.primary.opacity(0.75);
            theme.tab_bar = p.muted;
            theme.tab = gpui::transparent_black();
            theme.tab_foreground = p.muted_foreground;
            theme.tab_active = p.card;
            theme.tab_active_foreground = p.foreground;
            theme.switch = p.muted;
            theme.switch_thumb = p.card;
            theme.progress_bar = p.primary;
            theme.skeleton = p.muted;
            theme.sidebar = p.sidebar;
            theme.sidebar_foreground = p.sidebar_foreground;
            theme.sidebar_primary = p.sidebar_primary;
            theme.sidebar_primary_foreground = p.sidebar_primary_foreground;
            theme.sidebar_accent = p.sidebar_accent;
            theme.sidebar_accent_foreground = p.sidebar_accent_foreground;
            theme.sidebar_border = p.sidebar_border;
            theme.title_bar = p.sidebar;
            theme.title_bar_border = p.border;
            theme.scrollbar = gpui::transparent_black();
            theme.scrollbar_thumb = p.muted_foreground.opacity(0.32);
            theme.scrollbar_thumb_hover = p.primary.opacity(0.80);
            theme.scrollbar_mode = gpui_component::scroll::ScrollbarMode::Always;
            theme.slider_bar = p.primary;
            theme.slider_thumb = p.primary;
            theme.radius = gpui::px(p.radius);
            theme.radius_lg = gpui::px(p.radius + 4.0);
        });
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
