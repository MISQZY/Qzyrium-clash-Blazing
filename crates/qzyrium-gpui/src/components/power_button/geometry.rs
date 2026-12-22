use crate::theme::mix_hsla;
use gpui::{Bounds, Hsla, LineCap, LineJoin, PathBuilder, PathStyle, Pixels, Point, StrokeOptions, point, px};
use std::f32::consts::{PI, TAU};
use std::sync::OnceLock;
use std::time::Instant;

pub(super) const REST_ARC_ANGLE: f32 = 230.0 * PI / 180.0;
pub(super) const ORBIT_DOT_COUNT: usize = 36;

pub(super) fn orbit_unit_dirs() -> &'static [(f32, f32, f32); ORBIT_DOT_COUNT] {
    static DIRS: OnceLock<[(f32, f32, f32); ORBIT_DOT_COUNT]> = OnceLock::new();
    DIRS.get_or_init(|| {
        std::array::from_fn(|i| {
            let angle = (i as f32 / ORBIT_DOT_COUNT as f32) * TAU;
            (angle, angle.cos(), angle.sin())
        })
    })
}

use crate::components::hsla_bits;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct RimArcKey {
    cx_bits: u32,
    cy_bits: u32,
    d_bits: u32,
    rim_angle_q: i32,
    half_span_q: i32,
    core_alpha_q: u16,
    bloom_alpha_q: u16,
    white_mix_q: u16,
    arc_color_bits: [u32; 4],
}

impl RimArcKey {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn from_frame(
        cx_pt: f32,
        cy_pt: f32,
        d: f32,
        rim_angle: f32,
        half_span_deg: f32,
        core_alpha: f32,
        bloom_alpha: f32,
        white_mix_boost: f32,
        arc_color: Hsla,
    ) -> Self {
        Self {
            cx_bits: cx_pt.to_bits(),
            cy_bits: cy_pt.to_bits(),
            d_bits: d.to_bits(),
            rim_angle_q: (wrap_angle_diff(rim_angle) * 200.0).round() as i32,
            half_span_q: (half_span_deg * 4.0).round() as i32,
            core_alpha_q: (core_alpha.clamp(0.0, 1.0) * 255.0).round() as u16,
            bloom_alpha_q: (bloom_alpha.clamp(0.0, 1.0) * 255.0).round() as u16,
            white_mix_q: (white_mix_boost.clamp(0.0, 1.0) * 255.0).round() as u16,
            arc_color_bits: hsla_bits(arc_color),
        }
    }
}

pub(super) struct RimArcCache {
    pub(super) key: RimArcKey,
    pub(super) paths: Vec<(gpui::Path, Hsla)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct GlyphPathKey {
    cx_bits: u32,
    cy_bits: u32,
    d_bits: u32,
    icon_r_q: i32,
    icon_sw_bits: u32,
    icon_color_bits: [u32; 4],
    accent_bits: [u32; 4],
    icon_glow_q: u16,
}

impl GlyphPathKey {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn from_frame(
        cx_pt: f32,
        cy_pt: f32,
        d: f32,
        icon_r: f32,
        icon_sw: f32,
        icon_color: Hsla,
        accent: Hsla,
        icon_glow: f32,
    ) -> Self {
        Self {
            cx_bits: cx_pt.to_bits(),
            cy_bits: cy_pt.to_bits(),
            d_bits: d.to_bits(),
            icon_r_q: (icon_r * 8.0).round() as i32,
            icon_sw_bits: icon_sw.to_bits(),
            icon_color_bits: hsla_bits(icon_color),
            accent_bits: hsla_bits(accent),
            icon_glow_q: (icon_glow.clamp(0.0, 1.0) * 255.0).round() as u16,
        }
    }
}

pub(super) struct GlyphPathCache {
    pub(super) key: GlyphPathKey,
    pub(super) paths: Vec<(gpui::Path, Hsla)>,
}

pub(super) fn wrap_angle_diff(diff: f32) -> f32 {
    let mut d = (diff + PI).rem_euclid(TAU) - PI;
    if d <= -PI {
        d += TAU;
    }
    d
}

pub(super) fn point_in_circle(bounds: Bounds<Pixels>, pos: Point<Pixels>) -> bool {
    let w = f32::from(bounds.size.width);
    let h = f32::from(bounds.size.height);
    let d = w.min(h);
    if d <= 2.0 {
        return false;
    }
    let cx = f32::from(bounds.origin.x) + w * 0.5;
    let cy = f32::from(bounds.origin.y) + h * 0.5;
    let r = d * 0.5;
    let dx = f32::from(pos.x) - cx;
    let dy = f32::from(pos.y) - cy;
    (dx * dx + dy * dy) <= r * r
}

pub(super) fn cursor_rim_angle(bounds: Bounds<Pixels>, pos: Point<Pixels>, fallback: f32) -> f32 {
    let w = f32::from(bounds.size.width);
    let h = f32::from(bounds.size.height);
    let d = w.min(h);
    if d <= 2.0 {
        return fallback;
    }
    let cx = f32::from(bounds.origin.x) + w * 0.5;
    let cy = f32::from(bounds.origin.y) + h * 0.5;
    let dx = f32::from(pos.x) - cx;
    let dy = f32::from(pos.y) - cy;
    let min_dist = (d * 0.5) * 0.14;
    if dx * dx + dy * dy < min_dist * min_dist {
        fallback
    } else {
        dy.atan2(dx)
    }
}

#[inline]
pub(super) fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[derive(Debug, Clone, Copy)]
pub(super) struct PowerButtonMotion {
    pub(super) hovered: bool,
    pub(super) pressed: bool,
    pub(super) hover_t: f32,
    pub(super) press_t: f32,
    pub(super) rim_angle: f32,
    pub(super) target_angle: f32,
    pub(super) last_tick: Option<Instant>,
}

impl Default for PowerButtonMotion {
    fn default() -> Self {
        Self {
            hovered: false,
            pressed: false,
            hover_t: 0.0,
            press_t: 0.0,
            rim_angle: REST_ARC_ANGLE,
            target_angle: REST_ARC_ANGLE,
            last_tick: None,
        }
    }
}

pub(super) fn step_motion(motion: &mut PowerButtonMotion, dt: f32, animate: bool) -> bool {
    let hover_target = if motion.hovered { 1.0 } else { 0.0 };
    let press_target = if motion.pressed { 1.0 } else { 0.0 };

    if !animate {
        motion.hover_t = hover_target;
        motion.press_t = press_target;
        motion.rim_angle = motion.target_angle;
        return false;
    }

    let dt = dt.clamp(0.001, 0.05);
    let mut animating = false;

    let dh = hover_target - motion.hover_t;
    if dh.abs() > 0.003 {
        let rate = if hover_target > motion.hover_t {
            16.0
        } else {
            10.5
        };
        motion.hover_t += dh * (1.0 - (-dt * rate).exp());
        animating = true;
    } else {
        motion.hover_t = hover_target;
    }

    let dp = press_target - motion.press_t;
    if dp.abs() > 0.003 {
        let rate = if press_target > motion.press_t {
            28.0
        } else {
            18.0
        };
        motion.press_t += dp * (1.0 - (-dt * rate).exp());
        animating = true;
    } else {
        motion.press_t = press_target;
    }

    let da = wrap_angle_diff(motion.target_angle - motion.rim_angle);
    if da.abs() > 0.004 {
        let rate = if motion.hovered { 13.0 } else { 8.5 };
        motion.rim_angle += da * (1.0 - (-dt * rate).exp());
        animating = true;
    } else {
        motion.rim_angle = motion.target_angle;
    }

    animating
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_rim_arc_paths(
    cx_pt: f32,
    cy_pt: f32,
    d: f32,
    is_large: bool,
    is_dark: bool,
    rim_angle: f32,
    half_span_deg: f32,
    core_alpha: f32,
    bloom_alpha: f32,
    white_mix_boost: f32,
    arc_color: Hsla,
) -> Vec<(gpui::Path, Hsla)> {
    let radius = d * 0.5;
    let arc_radius = (radius - (d * 0.014).max(1.0)).max(2.0);
    let half_span = half_span_deg.to_radians();
    let start_rad = rim_angle - half_span;
    let end_rad = rim_angle + half_span;
    let total_span = end_rad - start_rad;

    let bloom_steps: usize = if is_large { 16 } else { 10 };
    let mid_steps: usize = if is_large { 20 } else { 12 };
    let core_steps: usize = if is_large { 28 } else { 16 };
    let mut paths = Vec::with_capacity(bloom_steps + mid_steps + core_steps);

    let push_band = |paths: &mut Vec<(gpui::Path, Hsla)>,
                     steps: usize,
                     band_r: f32,
                     stroke_w_fn: &dyn Fn(f32) -> f32,
                     color_fn: &dyn Fn(f32) -> Option<Hsla>| {
        let step_angle = total_span / (steps as f32);
        for i in 0..steps {
            let t = (i as f32 + 0.5) / (steps as f32);
            let bell = (PI * t).sin().powf(1.65);
            if bell < 0.02 {
                continue;
            }
            let Some(col) = color_fn(bell) else {
                continue;
            };
            let a0 = start_rad + (i as f32) * step_angle;
            let a1 = a0 + step_angle * 1.16;
            let p0 = point(
                px(cx_pt + band_r * a0.cos()),
                px(cy_pt + band_r * a0.sin()),
            );
            let p1 = point(
                px(cx_pt + band_r * a1.cos()),
                px(cy_pt + band_r * a1.sin()),
            );
            let mut pb = PathBuilder::default().with_style(PathStyle::Stroke(StrokeOptions {
                line_width: stroke_w_fn(bell),
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..Default::default()
            }));
            pb.move_to(p0);
            pb.line_to(p1);
            if let Ok(path) = pb.build() {
                paths.push((path, col));
            }
        }
    };

    if bloom_alpha > 0.02 {
        let bloom_r = (arc_radius - (d * 0.015).max(0.8)).max(1.0);
        let bloom_w = (d * 0.072).max(3.2);
        push_band(
            &mut paths,
            bloom_steps,
            bloom_r,
            &|_| bloom_w,
            &|bell| {
                if bell * bloom_alpha < 0.04 {
                    None
                } else {
                    Some(arc_color.opacity((bell * bloom_alpha * 0.18).min(1.0)))
                }
            },
        );

        let mid_w = (d * 0.036).max(2.0);
        push_band(
            &mut paths,
            mid_steps,
            arc_radius,
            &|_| mid_w,
            &|bell| {
                if bell * bloom_alpha < 0.04 {
                    None
                } else {
                    Some(arc_color.opacity((bell * bloom_alpha * 0.48).min(1.0)))
                }
            },
        );
    }

    let white_mix = (if is_dark { 0.52 } else { 0.30 } + white_mix_boost).min(0.82);
    let base_core_w = (d * 0.021).max(1.3);
    push_band(
        &mut paths,
        core_steps,
        arc_radius,
        &|bell| base_core_w * (0.45 + 0.55 * bell),
        &|bell| {
            let core_col = if bloom_alpha > 0.02 {
                mix_hsla(gpui::white(), white_mix * bell, arc_color)
            } else {
                arc_color
            };
            Some(core_col.opacity((bell * core_alpha).min(1.0)))
        },
    );

    paths
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_power_glyph_paths(
    cx_pt: f32,
    cy_pt: f32,
    is_large: bool,
    icon_r: f32,
    icon_sw: f32,
    icon_color: Hsla,
    accent: Hsla,
    icon_glow: f32,
) -> Vec<(gpui::Path, Hsla)> {
    let mut paths = Vec::with_capacity(if icon_glow > 0.01 { 6 } else { 2 });
    let mut push_glyph = |width: f32, color: Hsla| {
        let g_start = (-50.0_f32).to_radians();
        let g_end = 230.0_f32.to_radians();
        let g_steps: usize = if is_large { 40 } else { 24 };
        let mut ring_pb = PathBuilder::default().with_style(PathStyle::Stroke(StrokeOptions {
            line_width: width,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Default::default()
        }));
        for i in 0..=g_steps {
            let frac = (i as f32) / (g_steps as f32);
            let ang = g_start + (g_end - g_start) * frac;
            let pt_pos = point(
                px(cx_pt + icon_r * ang.cos()),
                px(cy_pt + icon_r * ang.sin()),
            );
            if i == 0 {
                ring_pb.move_to(pt_pos);
            } else {
                ring_pb.line_to(pt_pos);
            }
        }
        if let Ok(path) = ring_pb.build() {
            paths.push((path, color));
        }

        let mut stem_pb = PathBuilder::default().with_style(PathStyle::Stroke(StrokeOptions {
            line_width: width,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Default::default()
        }));
        stem_pb.move_to(point(px(cx_pt), px(cy_pt - icon_r * 1.14)));
        stem_pb.line_to(point(px(cx_pt), px(cy_pt - icon_r * 0.08)));
        if let Ok(path) = stem_pb.build() {
            paths.push((path, color));
        }
    };

    if icon_glow > 0.01 {
        push_glyph(icon_sw * 2.0, accent.opacity(icon_glow * 0.42));
        push_glyph(icon_sw * 1.4, accent.opacity(icon_glow * 0.60));
    }
    push_glyph(icon_sw, icon_color);
    paths
}

