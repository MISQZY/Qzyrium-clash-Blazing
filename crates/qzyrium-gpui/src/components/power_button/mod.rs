//! Neumorphic glowing power button shared by Dashboard and TrayPopup.
//!
//! Renders a matte elevated circular surface with a magnetic tapered neon rim arc,
//! two-layer atmospheric glow, subtle orbital dot ring (on large buttons), smooth
//! hover/press physics, and a bold round-capped power symbol drawn on GPU canvas.
//! Hover/press/rim animations live in an isolated child `PowerButtonSurface` view
//! with cached tessellated paths so parent views stay untouched at 60-144Hz.

mod geometry;
#[cfg(test)]
mod tests;

use crate::components::{
    directed_rotating_icon, hsla_bits, lucide_icon, reduced_motion, rotating_icon,
};
use crate::theme::{mix_hsla, QzyriumPalette, ThemeModeKind};
use geometry::*;
use gpui::{
    canvas, div, point, prelude::FluentBuilder as _, px, quad, size, AnyElement, App,
    AppContext as _, BorderStyle, Bounds, BoxShadow, Context, Corners, DispatchPhase, Edges,
    ElementId, Entity, Hsla, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    MouseExitEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Render, RenderOnce,
    StatefulInteractiveElement, Styled, Subscription, Window,
};
use std::cell::{Cell, RefCell};
use std::f32::consts::PI;
use std::rc::Rc;
use std::time::Instant;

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
    warm_accent: Option<Hsla>,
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
            && self.warm_accent.map(hsla_bits) == other.warm_accent.map(hsla_bits)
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
            warm_accent: match p.seasonal_effect {
                Some(
                    qzyrium_core::SeasonalEffect::Snow
                    | qzyrium_core::SeasonalEffect::Hearts
                    | qzyrium_core::SeasonalEffect::Fireflies,
                ) => Some(p.warning),
                Some(qzyrium_core::SeasonalEffect::Sakura) => Some(p.success),
                Some(qzyrium_core::SeasonalEffect::Leaves) => Some(p.destructive),
                Some(qzyrium_core::SeasonalEffect::Spooky) => Some(p.info),
                None => None,
            },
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
                let empty_shadow = BoxShadow {
                    color: Hsla::transparent_black(),
                    offset: point(px(0.0), px(0.0)),
                    blur_radius: px(0.0),
                    spread_radius: px(0.0),
                    inset: false,
                };
                let mut shadows = [empty_shadow.clone(), empty_shadow.clone(), empty_shadow];
                let mut shadow_count = 0usize;
                if let Some(a) = inner_shadow {
                    shadows[shadow_count] = a;
                    shadow_count += 1;
                }
                if let Some(b) = outer_shadow {
                    shadows[shadow_count] = b;
                    shadow_count += 1;
                }
                if let Some(warm) = props.warm_accent {
                    let warm_alpha = match state {
                        PowerButtonVisual::Running => (0.10 + 0.06 * ht).min(0.18),
                        PowerButtonVisual::Stopped => 0.06 * ht,
                        _ => 0.0,
                    };
                    if warm_alpha > 0.005 {
                        shadows[shadow_count] = BoxShadow {
                            color: warm.opacity(warm_alpha),
                            offset: point(px(-4.0 * scale), px(-3.0 * scale)),
                            blur_radius: px((34.0 * scale).max(12.0)),
                            spread_radius: px((2.0 * scale * ht).max(0.0)),
                            inset: false,
                        };
                        shadow_count += 1;
                    }
                }
                if shadow_count > 0 {
                    window.paint_drop_shadows(
                        circle_bounds,
                        circle_corners,
                        &shadows[..shadow_count],
                    );
                }

                // --- 2. Orbital dot ring (large Dashboard button only, precomputed unit dirs) ---
                let festive_orbit =
                    props.warm_accent.is_some() && matches!(state, PowerButtonVisual::Running);
                let orbit_vis = if festive_orbit { ht.max(0.38) } else { ht };
                if is_large && orbit_vis > 0.01 {
                    let orbit_offset = (7.0 * scale).clamp(4.0, 8.5) * (0.55 + 0.45 * orbit_vis)
                        - 1.5 * scale * pt;
                    let orbit_r = radius + orbit_offset;
                    let base_dot_r = (1.35 * scale).clamp(0.95, 1.55);
                    let transparent = Hsla::transparent_black();

                    window.paint_layer(|window| {
                        for (dot_idx, &(angle_i, dir_x, dir_y)) in
                            orbit_unit_dirs().iter().enumerate()
                        {
                            let ang_dist = wrap_angle_diff(angle_i - rim_angle).abs();
                            let focus = (1.0 - ang_dist / (PI * 0.62)).clamp(0.0, 1.0).powf(1.8);
                            let dot_r = base_dot_r * (0.78 + 0.48 * focus) * (1.0 - 0.10 * pt);
                            let dot_alpha = if is_dark {
                                orbit_vis * (0.16 + 0.72 * focus)
                            } else {
                                orbit_vis * (0.18 + 0.66 * focus)
                            };
                            if dot_alpha <= 0.01 {
                                continue;
                            }
                            let dot_color = match props.warm_accent {
                                Some(warm) if (dot_idx % 3) == 0 => warm,
                                _ => accent,
                            };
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
                                    dot_color.opacity(focus * focus * orbit_vis * 0.22),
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
                                dot_color.opacity(dot_alpha.clamp(0.0, 1.0)),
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
        let handle =
            window.use_keyed_state((id_el.clone(), "power-btn-surface"), cx, |window, cx| {
                SurfaceHandle(cx.new(|cx| PowerButtonSurface::new(window, cx)))
            });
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
