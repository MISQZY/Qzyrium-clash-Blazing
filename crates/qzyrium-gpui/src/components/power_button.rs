//! Neumorphic glowing power button shared by Dashboard and TrayPopup.
//!
//! Renders a matte elevated circular surface with a magnetic tapered neon rim arc,
//! two-layer atmospheric glow, subtle orbital dot ring (on large buttons), smooth
//! hover/press physics, and a bold round-capped power symbol drawn on GPU canvas.
//! Hover/press/rim animations live in an isolated child `PowerButtonSurface` view
//! with cached tessellated paths so parent views stay untouched at 60-144Hz.

use crate::components::{directed_rotating_icon, lucide_icon, reduced_motion, rotating_icon};
use crate::theme::{QzyriumPalette, ThemeModeKind, mix_hsla};
use gpui::{
    AnyElement, App, AppContext as _, BorderStyle, Bounds, BoxShadow, Context, Corners,
    DispatchPhase, Edges, ElementId, Entity, Hsla, InteractiveElement, IntoElement, LineCap,
    LineJoin, MouseButton, MouseDownEvent, MouseExitEvent, MouseMoveEvent, MouseUpEvent,
    ParentElement, PathBuilder, PathStyle, Pixels, Point, Render, RenderOnce,
    StatefulInteractiveElement, StrokeOptions, Styled, Subscription, Window, canvas, div, point,
    prelude::FluentBuilder as _, px, quad, size,
};
use std::cell::{Cell, RefCell};
use std::f32::consts::{PI, TAU};
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::Instant;

const REST_ARC_ANGLE: f32 = 230.0 * PI / 180.0;
const ORBIT_DOT_COUNT: usize = 36;

fn orbit_unit_dirs() -> &'static [(f32, f32, f32); ORBIT_DOT_COUNT] {
    static DIRS: OnceLock<[(f32, f32, f32); ORBIT_DOT_COUNT]> = OnceLock::new();
    DIRS.get_or_init(|| {
        std::array::from_fn(|i| {
            let angle = (i as f32 / ORBIT_DOT_COUNT as f32) * TAU;
            (angle, angle.cos(), angle.sin())
        })
    })
}

#[inline]
fn hsla_bits(c: Hsla) -> [u32; 4] {
    [c.h.to_bits(), c.s.to_bits(), c.l.to_bits(), c.a.to_bits()]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RimArcKey {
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
    fn from_frame(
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

struct RimArcCache {
    key: RimArcKey,
    paths: Vec<(gpui::Path, Hsla)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct GlyphPathKey {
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
    fn from_frame(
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

struct GlyphPathCache {
    key: GlyphPathKey,
    paths: Vec<(gpui::Path, Hsla)>,
}

fn wrap_angle_diff(diff: f32) -> f32 {
    let mut d = (diff + PI).rem_euclid(TAU) - PI;
    if d <= -PI {
        d += TAU;
    }
    d
}

fn point_in_circle(bounds: Bounds<Pixels>, pos: Point<Pixels>) -> bool {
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

fn cursor_rim_angle(bounds: Bounds<Pixels>, pos: Point<Pixels>, fallback: f32) -> f32 {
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
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[derive(Debug, Clone, Copy)]
struct PowerButtonMotion {
    hovered: bool,
    pressed: bool,
    hover_t: f32,
    press_t: f32,
    rim_angle: f32,
    target_angle: f32,
    last_tick: Option<Instant>,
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

fn step_motion(motion: &mut PowerButtonMotion, dt: f32, animate: bool) -> bool {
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerButtonVisual {
    Stopped,
    Running,
    Switching { was_running: bool },
    Error,
}

type ClickCallback = Rc<dyn Fn(&mut Window, &mut App)>;
type HoverCallback = Rc<dyn Fn(bool, &mut App)>;

/// Build a neumorphic power button with a tapered neon rim arc and bold rounded power glyph.
#[allow(clippy::too_many_arguments)]
pub fn neumorphic_power_button(
    id: impl Into<ElementId>,
    diameter: f32,
    state: PowerButtonVisual,
    animate: bool,
    p: &QzyriumPalette,
    extra_child: Option<AnyElement>,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    PowerButtonElement {
        id: id.into(),
        diameter,
        state,
        animate,
        palette: p.clone(),
        extra_child,
        on_click: Rc::new(on_click),
        on_hover_change: None,
    }
}

/// Build a neumorphic power button that also notifies `on_hover_change` on circular hover transitions.
#[allow(clippy::too_many_arguments)]
pub fn neumorphic_power_button_with_hover(
    id: impl Into<ElementId>,
    diameter: f32,
    state: PowerButtonVisual,
    animate: bool,
    p: &QzyriumPalette,
    extra_child: Option<AnyElement>,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
    on_hover_change: impl Fn(bool, &mut App) + 'static,
) -> impl IntoElement {
    PowerButtonElement {
        id: id.into(),
        diameter,
        state,
        animate,
        palette: p.clone(),
        extra_child,
        on_click: Rc::new(on_click),
        on_hover_change: Some(Rc::new(on_hover_change)),
    }
}

#[derive(Clone, Copy)]
struct PowerButtonProps {
    diameter: f32,
    state: PowerButtonVisual,
    animate: bool,
    is_dark: bool,
    accent: Hsla,
    base_face_bg: Hsla,
    hover_face_bg: Hsla,
    press_tint: Hsla,
    rim_border: Hsla,
    hover_border: Hsla,
    muted_fg: Hsla,
    fg: Hsla,
}

impl PartialEq for PowerButtonProps {
    fn eq(&self, other: &Self) -> bool {
        self.diameter.to_bits() == other.diameter.to_bits()
            && self.state == other.state
            && self.animate == other.animate
            && self.is_dark == other.is_dark
            && hsla_bits(self.accent) == hsla_bits(other.accent)
            && hsla_bits(self.base_face_bg) == hsla_bits(other.base_face_bg)
            && hsla_bits(self.hover_face_bg) == hsla_bits(other.hover_face_bg)
            && hsla_bits(self.press_tint) == hsla_bits(other.press_tint)
            && hsla_bits(self.rim_border) == hsla_bits(other.rim_border)
            && hsla_bits(self.hover_border) == hsla_bits(other.hover_border)
            && hsla_bits(self.muted_fg) == hsla_bits(other.muted_fg)
            && hsla_bits(self.fg) == hsla_bits(other.fg)
    }
}

impl PowerButtonProps {
    fn from_inputs(
        diameter: f32,
        state: PowerButtonVisual,
        animate: bool,
        p: &QzyriumPalette,
    ) -> Self {
        let is_dark = p.mode == ThemeModeKind::Dark;
        let is_error = matches!(state, PowerButtonVisual::Error);
        let accent = if is_error { p.destructive } else { p.primary };
        let base_face_bg = if is_error {
            mix_hsla(accent, 0.06, mix_hsla(p.muted, 0.35, p.card))
        } else {
            mix_hsla(p.muted, if is_dark { 0.42 } else { 0.32 }, p.card)
        };
        let hover_face_bg = mix_hsla(accent, if is_dark { 0.11 } else { 0.08 }, base_face_bg);
        let press_tint = if is_dark {
            mix_hsla(gpui::black(), 0.22, hover_face_bg)
        } else {
            mix_hsla(accent, 0.05, hover_face_bg)
        };
        let rim_border = if is_dark {
            p.border.opacity(0.70)
        } else {
            p.border.opacity(0.85)
        };
        let hover_border = mix_hsla(
            accent,
            if matches!(state, PowerButtonVisual::Running) {
                0.42
            } else {
                0.28
            },
            p.border,
        );
        Self {
            diameter,
            state,
            animate,
            is_dark,
            accent,
            base_face_bg,
            hover_face_bg,
            press_tint,
            rim_border,
            hover_border,
            muted_fg: p.muted_foreground,
            fg: p.foreground,
        }
    }
}

/// Wrapper stored in `window.use_keyed_state` so `PowerButtonSurface::notify`
/// does NOT re-render the parent view (MainWindow / TrayPopupView).
struct SurfaceHandle(Entity<PowerButtonSurface>);

struct PowerButtonSurface {
    props: Option<PowerButtonProps>,
    motion: PowerButtonMotion,
    bounds_out: Rc<Cell<Bounds<Pixels>>>,
    on_hover_change: Option<HoverCallback>,
    rim_cache: Rc<RefCell<Option<RimArcCache>>>,
    glyph_cache: Rc<RefCell<Option<GlyphPathCache>>>,
    _activation_subscription: Subscription,
}

impl PowerButtonSurface {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let activation_subscription = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() && (this.motion.hovered || this.motion.pressed) {
                let was_hovered = this.motion.hovered;
                this.motion.hovered = false;
                this.motion.pressed = false;
                this.motion.target_angle = REST_ARC_ANGLE;
                this.motion.last_tick = None;
                if was_hovered {
                    if let Some(cb) = this.on_hover_change.clone() {
                        cb(false, cx);
                    }
                }
                cx.notify();
            }
        });
        Self {
            props: None,
            motion: PowerButtonMotion::default(),
            bounds_out: Rc::new(Cell::new(Bounds::default())),
            on_hover_change: None,
            rim_cache: Rc::new(RefCell::new(None)),
            glyph_cache: Rc::new(RefCell::new(None)),
            _activation_subscription: activation_subscription,
        }
    }

    fn sync_props(
        &mut self,
        next: PowerButtonProps,
        bounds_out: Rc<Cell<Bounds<Pixels>>>,
        on_hover_change: Option<HoverCallback>,
        cx: &mut Context<Self>,
    ) {
        self.bounds_out = bounds_out;
        self.on_hover_change = on_hover_change;
        if self.props != Some(next) {
            self.props = Some(next);
            cx.notify();
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn build_rim_arc_paths(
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
fn build_power_glyph_paths(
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

impl Render for PowerButtonSurface {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(props) = self.props else {
            return div().absolute().inset_0().into_any_element();
        };

        let switching = matches!(props.state, PowerButtonVisual::Switching { .. });
        let can_animate = props.animate && window.is_window_active() && !reduced_motion();
        let now = Instant::now();
        let mut notify_hover_false = false;

        if switching || !window.is_window_active() {
            if self.motion.hovered {
                notify_hover_false = true;
            }
            self.motion.hovered = false;
            self.motion.pressed = false;
            self.motion.target_angle = REST_ARC_ANGLE;
        }
        let dt = self
            .motion
            .last_tick
            .map(|prev| now.duration_since(prev).as_secs_f32())
            .unwrap_or(0.016);
        let keep_animating = step_motion(&mut self.motion, dt, can_animate);
        self.motion.last_tick = if keep_animating { Some(now) } else { None };
        let motion = self.motion;

        let view_entity = cx.entity();
        let view_id = cx.entity_id();
        if keep_animating {
            window.on_next_frame(move |_, cx| cx.notify(view_id));
        }
        if notify_hover_false {
            if let Some(cb) = self.on_hover_change.clone() {
                window.on_next_frame(move |_, cx| cb(false, cx));
            }
        }

        let bounds_out = Rc::clone(&self.bounds_out);
        let on_hover_change = self.on_hover_change.clone();
        let rim_cache = Rc::clone(&self.rim_cache);
        let glyph_cache = Rc::clone(&self.glyph_cache);
        let scale = (props.diameter / 136.0).clamp(0.24, 1.2);
        let is_dark = props.is_dark;
        let state = props.state;
        let accent = props.accent;

        let surface_canvas = canvas(
            |bounds, window, _cx| window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal),
            move |bounds, hitbox, window, cx| {
                bounds_out.set(bounds);
                let w = f32::from(bounds.size.width);
                let h = f32::from(bounds.size.height);
                let d = w.min(h);
                if d <= 2.0 {
                    return;
                }
                let cx_pt = f32::from(bounds.origin.x) + w * 0.5;
                let cy_pt = f32::from(bounds.origin.y) + h * 0.5;
                let radius = d * 0.5;
                let is_large = d >= 64.0;

                let inside_circle = point_in_circle(bounds, window.mouse_position());
                let now_hovered = !switching
                    && !window.last_input_was_touch()
                    && hitbox.is_hovered(window)
                    && inside_circle;

                // Reconcile initial or scroll-induced hover mismatches without mutating GlobeView mid-paint.
                if now_hovered != motion.hovered {
                    let next_target = if now_hovered {
                        cursor_rim_angle(bounds, window.mouse_position(), motion.rim_angle)
                    } else {
                        REST_ARC_ANGLE
                    };
                    let was_hovered = motion.hovered;
                    view_entity.update(cx, |s, _| {
                        s.motion.hovered = now_hovered;
                        if !now_hovered {
                            s.motion.pressed = false;
                        }
                        s.motion.target_angle = next_target;
                        if s.motion.last_tick.is_none() {
                            s.motion.last_tick = Some(Instant::now());
                        }
                    });
                    if let Some(cb) = on_hover_change.clone() {
                        if was_hovered != now_hovered {
                            window.on_next_frame(move |_, cx| cb(now_hovered, cx));
                        }
                    }
                    window.on_next_frame(move |_, cx| cx.notify(view_id));
                }

                // MouseMove: update circular hover state and magnetic rim target angle.
                let hb_move = hitbox.clone();
                let ve_move = view_entity.clone();
                let cb_move = on_hover_change.clone();
                window.on_mouse_event(move |ev: &MouseMoveEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    let next_hovered = !switching
                        && !window.last_input_was_touch()
                        && hb_move.is_hovered(window)
                        && point_in_circle(bounds, ev.position);
                    let mut changed = false;
                    let mut notify_cb: Option<bool> = None;
                    ve_move.update(cx, |s, _| {
                        if next_hovered != s.motion.hovered {
                            s.motion.hovered = next_hovered;
                            notify_cb = Some(next_hovered);
                            if !next_hovered {
                                s.motion.pressed = false;
                                s.motion.target_angle = REST_ARC_ANGLE;
                            }
                            s.motion.last_tick = Some(Instant::now());
                            changed = true;
                        }
                        if next_hovered {
                            let next_angle =
                                cursor_rim_angle(bounds, ev.position, s.motion.target_angle);
                            if wrap_angle_diff(next_angle - s.motion.target_angle).abs() > 0.015 {
                                s.motion.target_angle = next_angle;
                                if s.motion.last_tick.is_none() {
                                    s.motion.last_tick = Some(Instant::now());
                                }
                                changed = true;
                            }
                        }
                    });
                    if let (Some(hovered), Some(cb)) = (notify_cb, cb_move.as_ref()) {
                        cb(hovered, cx);
                    }
                    if changed {
                        cx.notify(view_id);
                    }
                });

                // MouseDown: tactile press state inside exact circle.
                let hb_down = hitbox.clone();
                let ve_down = view_entity.clone();
                window.on_mouse_event(move |ev: &MouseDownEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture || ev.button != MouseButton::Left {
                        return;
                    }
                    if !switching
                        && hb_down.is_hovered(window)
                        && point_in_circle(bounds, ev.position)
                    {
                        let mut changed = false;
                        ve_down.update(cx, |s, _| {
                            if !s.motion.pressed {
                                s.motion.pressed = true;
                                s.motion.last_tick = Some(Instant::now());
                                changed = true;
                            }
                        });
                        if changed {
                            cx.notify(view_id);
                        }
                    }
                });

                // MouseUp: release tactile press.
                let ve_up = view_entity.clone();
                window.on_mouse_event(move |ev: &MouseUpEvent, phase, _window, cx| {
                    if phase != DispatchPhase::Capture || ev.button != MouseButton::Left {
                        return;
                    }
                    let mut changed = false;
                    ve_up.update(cx, |s, _| {
                        if s.motion.pressed {
                            s.motion.pressed = false;
                            s.motion.last_tick = Some(Instant::now());
                            changed = true;
                        }
                    });
                    if changed {
                        cx.notify(view_id);
                    }
                });

                // MouseExit: cleanly release hover & press when cursor leaves window.
                if motion.hovered || motion.pressed {
                    let ve_exit = view_entity.clone();
                    let cb_exit = on_hover_change.clone();
                    window.on_mouse_event(move |_: &MouseExitEvent, phase, _window, cx| {
                        if phase != DispatchPhase::Capture {
                            return;
                        }
                        let mut was_hovered = false;
                        let mut changed = false;
                        ve_exit.update(cx, |s, _| {
                            if s.motion.hovered || s.motion.pressed {
                                was_hovered = s.motion.hovered;
                                s.motion.hovered = false;
                                s.motion.pressed = false;
                                s.motion.target_angle = REST_ARC_ANGLE;
                                s.motion.last_tick = Some(Instant::now());
                                changed = true;
                            }
                        });
                        if was_hovered {
                            if let Some(cb) = cb_exit.as_ref() {
                                cb(false, cx);
                            }
                        }
                        if changed {
                            cx.notify(view_id);
                        }
                    });
                }

                if now_hovered {
                    window.set_cursor_style(gpui::CursorStyle::PointingHand, &hitbox);
                } else if switching && hitbox.is_hovered(window) && inside_circle {
                    window.set_cursor_style(gpui::CursorStyle::OperationNotAllowed, &hitbox);
                }

                let ht = motion.hover_t;
                let pt = motion.press_t;
                let rim_angle = motion.rim_angle;

                let circle_bounds = Bounds::new(
                    point(px(cx_pt - radius), px(cy_pt - radius)),
                    size(px(d), px(d)),
                );
                let circle_corners = Corners::all(px(radius));

                // --- 1. Two-layer atmospheric glow (matching Globe's dual Gaussian halo, zero-alloc) ---
                let (inner_alpha, outer_alpha) = match state {
                    PowerButtonVisual::Running => (
                        0.24 + 0.14 * ht + 0.04 * pt,
                        if is_dark {
                            0.06 + 0.11 * ht
                        } else {
                            0.04 + 0.08 * ht
                        },
                    ),
                    PowerButtonVisual::Error => (
                        0.22 + 0.14 * ht + 0.04 * pt,
                        if is_dark {
                            0.05 + 0.10 * ht
                        } else {
                            0.04 + 0.07 * ht
                        },
                    ),
                    PowerButtonVisual::Switching { .. } => (0.18, 0.04),
                    PowerButtonVisual::Stopped => (
                        (if is_dark { 0.28 } else { 0.20 }) * ht,
                        (if is_dark { 0.11 } else { 0.07 }) * ht,
                    ),
                };

                let inner_shadow = (inner_alpha > 0.005).then(|| {
                    let off_mag = (2.8 * scale).max(1.2) * (1.0 - 0.35 * pt);
                    BoxShadow {
                        color: accent.opacity(inner_alpha.clamp(0.0, 1.0)),
                        offset: point(px(rim_angle.cos() * off_mag), px(rim_angle.sin() * off_mag)),
                        blur_radius: px((22.0 * scale * (1.0 + 0.14 * ht - 0.18 * pt)).max(8.0)),
                        spread_radius: px((2.0 * scale * ht * (1.0 - pt)).max(0.0)),
                        inset: false,
                    }
                });
                let outer_shadow = (outer_alpha > 0.005).then(|| BoxShadow {
                    color: accent.opacity(outer_alpha.clamp(0.0, 1.0)),
                    offset: point(px(0.0), px(0.0)),
                    blur_radius: px((44.0 * scale * (1.0 - 0.15 * pt)).max(14.0)),
                    spread_radius: px((5.0 * scale * ht).max(0.0)),
                    inset: false,
                });
                match (inner_shadow, outer_shadow) {
                    (Some(a), Some(b)) => {
                        window.paint_drop_shadows(circle_bounds, circle_corners, &[a, b])
                    }
                    (Some(a), None) => {
                        window.paint_drop_shadows(circle_bounds, circle_corners, &[a])
                    }
                    (None, Some(b)) => {
                        window.paint_drop_shadows(circle_bounds, circle_corners, &[b])
                    }
                    (None, None) => {}
                }

                // --- 2. Orbital dot ring (large Dashboard button only, precomputed unit dirs) ---
                if is_large && ht > 0.01 {
                    let orbit_offset =
                        (7.0 * scale).clamp(4.0, 8.5) * (0.55 + 0.45 * ht) - 1.5 * scale * pt;
                    let orbit_r = radius + orbit_offset;
                    let base_dot_r = (1.35 * scale).clamp(0.95, 1.55);
                    let transparent = Hsla::transparent_black();

                    window.paint_layer(|window| {
                        for &(angle_i, dir_x, dir_y) in orbit_unit_dirs() {
                            let ang_dist = wrap_angle_diff(angle_i - rim_angle).abs();
                            let focus = (1.0 - ang_dist / (PI * 0.62)).clamp(0.0, 1.0).powf(1.8);
                            let dot_r = base_dot_r * (0.78 + 0.48 * focus) * (1.0 - 0.10 * pt);
                            let dot_alpha = if is_dark {
                                ht * (0.16 + 0.72 * focus)
                            } else {
                                ht * (0.18 + 0.66 * focus)
                            };
                            if dot_alpha <= 0.01 {
                                continue;
                            }
                            let dx = cx_pt + orbit_r * dir_x;
                            let dy = cy_pt + orbit_r * dir_y;

                            if focus > 0.45 {
                                let halo_r = dot_r * 2.1;
                                let halo_d = halo_r * 2.0;
                                window.paint_quad(quad(
                                    Bounds::new(
                                        point(px(dx - halo_r), px(dy - halo_r)),
                                        size(px(halo_d), px(halo_d)),
                                    ),
                                    Corners::all(px(halo_r)),
                                    accent.opacity(focus * focus * ht * 0.22),
                                    Edges::default(),
                                    transparent,
                                    BorderStyle::default(),
                                ));
                            }

                            let dot_d = dot_r * 2.0;
                            window.paint_quad(quad(
                                Bounds::new(
                                    point(px(dx - dot_r), px(dy - dot_r)),
                                    size(px(dot_d), px(dot_d)),
                                ),
                                Corners::all(px(dot_r)),
                                accent.opacity(dot_alpha.clamp(0.0, 1.0)),
                                Edges::default(),
                                transparent,
                                BorderStyle::default(),
                            ));
                        }
                    });
                }

                // --- 3. Circular matte surface & quiet border ---
                let face_bg = {
                    let hovered_mix = mix_hsla(props.hover_face_bg, ht, props.base_face_bg);
                    if pt > 0.002 {
                        mix_hsla(props.press_tint, pt * 0.55, hovered_mix)
                    } else {
                        hovered_mix
                    }
                };
                let border_col = mix_hsla(props.hover_border, ht, props.rim_border);

                window.paint_quad(quad(
                    circle_bounds,
                    circle_corners,
                    face_bg,
                    Edges::all(px(1.0)),
                    border_col,
                    BorderStyle::Solid,
                ));

                // --- 4. Cached magnetic rim arc + cached Power glyph in a single layer ---
                let (arc_color, core_alpha, bloom_alpha, half_span_deg, white_mix_boost) =
                    match state {
                        PowerButtonVisual::Running => (
                            accent,
                            1.0,
                            lerp(0.92, 1.0, ht) + 0.06 * pt,
                            82.0 + 63.0 * ht,
                            lerp(0.0, 0.22, ht) + 0.08 * pt,
                        ),
                        PowerButtonVisual::Error => (
                            accent,
                            lerp(0.95, 1.0, ht),
                            lerp(0.85, 1.0, ht) + 0.05 * pt,
                            82.0 + 46.0 * ht,
                            lerp(0.0, 0.16, ht),
                        ),
                        PowerButtonVisual::Switching { .. } => (accent, 0.78, 0.70, 82.0, 0.0),
                        PowerButtonVisual::Stopped => (
                            mix_hsla(
                                accent,
                                ht,
                                props.fg.opacity(if is_dark { 0.14 } else { 0.12 }),
                            ),
                            lerp(if is_dark { 0.14 } else { 0.12 }, 0.90, ht),
                            lerp(0.0, 0.78, ht),
                            82.0 + 34.0 * ht,
                            lerp(0.0, 0.12, ht),
                        ),
                    };

                let rim_key = RimArcKey::from_frame(
                    cx_pt,
                    cy_pt,
                    d,
                    rim_angle,
                    half_span_deg,
                    core_alpha,
                    bloom_alpha,
                    white_mix_boost,
                    arc_color,
                );
                {
                    let mut rc = rim_cache.borrow_mut();
                    if rc.as_ref().is_none_or(|c| c.key != rim_key) {
                        *rc = Some(RimArcCache {
                            key: rim_key,
                            paths: build_rim_arc_paths(
                                cx_pt,
                                cy_pt,
                                d,
                                is_large,
                                is_dark,
                                rim_angle,
                                half_span_deg,
                                core_alpha,
                                bloom_alpha,
                                white_mix_boost,
                                arc_color,
                            ),
                        });
                    }
                }

                let glyph_key = (!switching).then(|| {
                    let icon_r = d * 0.21 * (1.0 + 0.045 * ht - 0.065 * pt);
                    let icon_sw = (d * 0.056).max(2.0);
                    let (icon_color, icon_glow) = match state {
                        PowerButtonVisual::Running => (
                            mix_hsla(gpui::white(), 0.22 * ht + 0.08 * pt, accent),
                            lerp(0.18, 0.30, ht) + 0.06 * pt,
                        ),
                        PowerButtonVisual::Error => (
                            mix_hsla(gpui::white(), 0.12 * ht, accent),
                            lerp(0.16, 0.26, ht) + 0.04 * pt,
                        ),
                        PowerButtonVisual::Stopped => (
                            mix_hsla(accent, ht, mix_hsla(props.fg, 0.30, props.muted_fg)),
                            0.20 * ht + 0.05 * pt,
                        ),
                        PowerButtonVisual::Switching { .. } => unreachable!(),
                    };
                    let key = GlyphPathKey::from_frame(
                        cx_pt, cy_pt, d, icon_r, icon_sw, icon_color, accent, icon_glow,
                    );
                    let mut gc = glyph_cache.borrow_mut();
                    if gc.as_ref().is_none_or(|c| c.key != key) {
                        *gc = Some(GlyphPathCache {
                            key,
                            paths: build_power_glyph_paths(
                                cx_pt, cy_pt, is_large, icon_r, icon_sw, icon_color, accent,
                                icon_glow,
                            ),
                        });
                    }
                    key
                });

                window.paint_layer(|window| {
                    if let Some(rc) = rim_cache.borrow().as_ref() {
                        for (path, color) in &rc.paths {
                            window.paint_path(path.clone(), *color);
                        }
                    }
                    if glyph_key.is_some() {
                        if let Some(gc) = glyph_cache.borrow().as_ref() {
                            for (path, color) in &gc.paths {
                                window.paint_path(path.clone(), *color);
                            }
                        }
                    }
                });
            },
        )
        .absolute()
        .inset_0();

        div()
            .absolute()
            .inset_0()
            .child(surface_canvas)
            .into_any_element()
    }
}

#[derive(IntoElement)]
struct PowerButtonElement {
    id: ElementId,
    diameter: f32,
    state: PowerButtonVisual,
    animate: bool,
    palette: QzyriumPalette,
    extra_child: Option<AnyElement>,
    on_click: ClickCallback,
    on_hover_change: Option<HoverCallback>,
}

impl RenderOnce for PowerButtonElement {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = self.state;
        let switching = matches!(state, PowerButtonVisual::Switching { .. });
        let is_error = matches!(state, PowerButtonVisual::Error);
        let accent = if is_error {
            self.palette.destructive
        } else {
            self.palette.primary
        };
        let diameter = self.diameter;
        let id_el = self.id;
        let spin_id = format!("{id_el:?}-spin");

        let bounds_click = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let handle = window.use_keyed_state(
            (id_el.clone(), "power-btn-surface"),
            cx,
            |window, cx| SurfaceHandle(cx.new(|cx| PowerButtonSurface::new(window, cx))),
        );
        let surface_entity = handle.read(cx).0.clone();
        let next_props =
            PowerButtonProps::from_inputs(diameter, state, self.animate, &self.palette);
        let bounds_for_surface = bounds_click.clone();
        let on_hover_change = self.on_hover_change;
        surface_entity.update(cx, |s, cx| {
            s.sync_props(next_props, bounds_for_surface, on_hover_change, cx);
        });

        let spin_size = (diameter * 0.40).max(16.0);
        let was_running = matches!(state, PowerButtonVisual::Switching { was_running: true });
        let on_click = self.on_click;

        div()
            .id(id_el)
            .relative()
            .size(px(diameter))
            .flex_shrink_0()
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .when(!switching, |el| {
                el.on_click(move |ev, window, cx| {
                    if matches!(ev, gpui::ClickEvent::Mouse(_))
                        && !point_in_circle(bounds_click.get(), ev.position())
                    {
                        return;
                    }
                    on_click(window, cx);
                })
            })
            .when_some(self.extra_child, |el, child| el.child(child))
            .child(surface_entity)
            .when(switching, |el| {
                let spinner = if self.animate {
                    if diameter >= 64.0 {
                        directed_rotating_icon(
                            spin_id,
                            "loader-circle",
                            px(spin_size),
                            accent,
                            was_running,
                            self.animate,
                        )
                        .into_any_element()
                    } else {
                        rotating_icon(
                            spin_id,
                            "loader-circle",
                            px(spin_size),
                            accent,
                            self.animate,
                        )
                        .into_any_element()
                    }
                } else {
                    lucide_icon("loader-circle", px(spin_size), accent).into_any_element()
                };
                el.child(spinner)
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{
        GlyphPathKey, ORBIT_DOT_COUNT, PowerButtonMotion, REST_ARC_ANGLE, RimArcKey,
        cursor_rim_angle, orbit_unit_dirs, point_in_circle, step_motion, wrap_angle_diff,
    };
    use gpui::{Bounds, Hsla, point, px, size};
    use std::f32::consts::PI;

    #[test]
    fn point_in_circle_accepts_circle_and_rejects_square_corners() {
        let bounds = Bounds::new(point(px(10.0), px(20.0)), size(px(100.0), px(100.0)));
        assert!(point_in_circle(bounds, point(px(60.0), px(70.0))));
        assert!(point_in_circle(bounds, point(px(10.0), px(70.0))));
        assert!(point_in_circle(bounds, point(px(60.0), px(20.0))));
        // Square bounding box corners lie outside the inscribed circle.
        assert!(!point_in_circle(bounds, point(px(12.0), px(22.0))));
        assert!(!point_in_circle(bounds, point(px(108.0), px(118.0))));
        // Degenerate bounds always return false.
        let tiny = Bounds::new(point(px(0.0), px(0.0)), size(px(2.0), px(2.0)));
        assert!(!point_in_circle(tiny, point(px(1.0), px(1.0))));
    }

    #[test]
    fn wrap_angle_diff_takes_shortest_path() {
        assert!((wrap_angle_diff(0.0) - 0.0).abs() < 1e-6);
        assert!((wrap_angle_diff(3.0 * PI / 2.0) - (-PI / 2.0)).abs() < 1e-5);
        assert!((wrap_angle_diff(-3.0 * PI / 2.0) - (PI / 2.0)).abs() < 1e-5);
        assert!((wrap_angle_diff(PI) - PI).abs() < 1e-5);
        assert!((wrap_angle_diff(-PI) - PI).abs() < 1e-5);
    }

    #[test]
    fn cursor_rim_angle_respects_center_deadzone() {
        let bounds = Bounds::new(point(px(0.0), px(0.0)), size(px(100.0), px(100.0)));
        // Deadzone is radius * 0.14 = 7px from (50, 50).
        assert_eq!(
            cursor_rim_angle(bounds, point(px(50.0), px(50.0)), REST_ARC_ANGLE),
            REST_ARC_ANGLE
        );
        assert_eq!(
            cursor_rim_angle(bounds, point(px(54.0), px(52.0)), REST_ARC_ANGLE),
            REST_ARC_ANGLE
        );
        // Outside deadzone: right = 0, bottom = PI/2, left = PI.
        assert!(
            (cursor_rim_angle(bounds, point(px(90.0), px(50.0)), REST_ARC_ANGLE) - 0.0).abs()
                < 1e-5
        );
        assert!(
            (cursor_rim_angle(bounds, point(px(50.0), px(90.0)), REST_ARC_ANGLE) - PI * 0.5).abs()
                < 1e-5
        );
        assert!(
            (cursor_rim_angle(bounds, point(px(10.0), px(50.0)), REST_ARC_ANGLE).abs() - PI).abs()
                < 1e-5
        );
    }

    #[test]
    fn step_motion_snaps_without_animation_and_converges_smoothly() {
        let mut instant = PowerButtonMotion {
            hovered: true,
            pressed: true,
            target_angle: 0.25,
            ..Default::default()
        };
        assert!(!step_motion(&mut instant, 0.016, false));
        assert_eq!(instant.hover_t, 1.0);
        assert_eq!(instant.press_t, 1.0);
        assert_eq!(instant.rim_angle, 0.25);

        // Animate shortest path across wrap boundary from +3.0 to -3.0 rad.
        let mut m = PowerButtonMotion {
            hovered: true,
            pressed: false,
            hover_t: 0.0,
            press_t: 0.0,
            rim_angle: 3.0,
            target_angle: -3.0,
            last_tick: None,
        };
        assert!(step_motion(&mut m, 0.016, true));
        assert!(m.hover_t > 0.0 && m.hover_t < 1.0);
        assert!(
            m.rim_angle > 3.0,
            "should move through +PI instead of unwinding backward"
        );

        let mut settled = false;
        for _ in 0..200 {
            if !step_motion(&mut m, 0.016, true) {
                settled = true;
                break;
            }
        }
        assert!(settled, "motion should converge cleanly");
        assert_eq!(m.hover_t, 1.0);
        assert_eq!(m.press_t, 0.0);
        assert_eq!(m.rim_angle, -3.0);
    }

    #[test]
    fn orbit_unit_dirs_precomputes_unit_circle() {
        let dirs = orbit_unit_dirs();
        assert_eq!(dirs.len(), ORBIT_DOT_COUNT);
        for &(angle, dx, dy) in dirs {
            assert!((dx * dx + dy * dy - 1.0).abs() < 1e-5);
            assert!((angle.cos() - dx).abs() < 1e-6);
            assert!((angle.sin() - dy).abs() < 1e-6);
        }
    }

    #[test]
    fn rim_and_glyph_cache_keys_detect_changes_and_quantize_noise() {
        let col = Hsla {
            h: 0.4,
            s: 0.7,
            l: 0.5,
            a: 1.0,
        };
        let r1 = RimArcKey::from_frame(50.0, 50.0, 136.0, 1.0, 82.0, 1.0, 0.9, 0.1, col);
        let r_same = RimArcKey::from_frame(50.0, 50.0, 136.0, 1.001, 82.01, 1.0, 0.9, 0.1, col);
        let r_angle = RimArcKey::from_frame(50.0, 50.0, 136.0, 1.05, 82.0, 1.0, 0.9, 0.1, col);
        assert_eq!(r1, r_same);
        assert_ne!(r1, r_angle);

        let g1 = GlyphPathKey::from_frame(50.0, 50.0, 136.0, 28.5, 7.6, col, col, 0.2);
        let g_same = GlyphPathKey::from_frame(50.0, 50.0, 136.0, 28.51, 7.6, col, col, 0.2);
        let g_size = GlyphPathKey::from_frame(50.0, 50.0, 136.0, 29.0, 7.6, col, col, 0.2);
        assert_eq!(g1, g_same);
        assert_ne!(g1, g_size);
    }
}
