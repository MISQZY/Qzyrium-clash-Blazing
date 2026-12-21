//! Neumorphic glowing power button shared by Dashboard and TrayPopup.
//!
//! Renders a matte elevated circular surface with a tapered neon rim arc at the
//! top-left bevel and a bold, round-capped power symbol drawn on GPU canvas.
//! Adapts automatically to both dark and light themes and all 4 core states.

use crate::components::{directed_rotating_icon, lucide_icon, rotating_icon};
use crate::theme::{QzyriumPalette, ThemeModeKind, mix_hsla};
use gpui::{
    App, BorderStyle, Bounds, BoxShadow, Corners, DispatchPhase, Edges, ElementId,
    InteractiveElement, IntoElement, LineCap, LineJoin, MouseExitEvent, MouseMoveEvent,
    ParentElement, PathBuilder, PathStyle, Pixels, Point, StatefulInteractiveElement,
    StrokeOptions, Styled, Window, canvas, div, point, prelude::FluentBuilder as _, px, quad,
    size,
};
use std::cell::Cell;
use std::f32::consts::PI;
use std::rc::Rc;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerButtonVisual {
    Stopped,
    Running,
    Switching { was_running: bool },
    Error,
}

/// Build a neumorphic power button with a tapered neon rim arc and bold rounded power glyph.
#[allow(clippy::too_many_arguments)]
pub fn neumorphic_power_button(
    id: impl Into<ElementId>,
    diameter: f32,
    state: PowerButtonVisual,
    animate: bool,
    p: &QzyriumPalette,
    extra_child: Option<gpui::AnyElement>,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let is_dark = p.mode == ThemeModeKind::Dark;
    let switching = matches!(state, PowerButtonVisual::Switching { .. });
    let is_error = matches!(state, PowerButtonVisual::Error);

    let scale = (diameter / 136.0).clamp(0.24, 1.2);
    let accent = if is_error { p.destructive } else { p.primary };

    // Flat-integrated matte surface matching `p.card` so the neon top-left arc pops with high contrast
    let face_bg = if is_error {
        mix_hsla(accent, 0.06, mix_hsla(p.muted, 0.35, p.card))
    } else {
        mix_hsla(p.muted, if is_dark { 0.42 } else { 0.32 }, p.card)
    };
    let hover_bg = mix_hsla(accent, if is_dark { 0.09 } else { 0.07 }, face_bg);

    // Keep the rest of the circle border quiet so the top-left neon highlight stands out clearly
    let rim_border = if is_dark {
        p.border.opacity(0.70)
    } else {
        p.border.opacity(0.85)
    };
    let hover_border = mix_hsla(accent, 0.25, p.border);

    // Soft top-left-biased glow radiating from the neon arc (flat-friendly, no dark 3D drop shadow)
    let glow_blur = (22.0 * scale).max(8.0);
    let glow_off = (-2.0 * scale).min(-1.0);
    let make_shadows = |hovered: bool| -> Vec<BoxShadow> {
        match state {
            PowerButtonVisual::Running => vec![BoxShadow {
                color: accent.opacity(if hovered { 0.34 } else { 0.24 }),
                offset: point(px(glow_off), px(glow_off)),
                blur_radius: px(glow_blur),
                spread_radius: px(0.0),
                inset: false,
            }],
            PowerButtonVisual::Error => vec![BoxShadow {
                color: accent.opacity(if hovered { 0.32 } else { 0.22 }),
                offset: point(px(glow_off), px(glow_off)),
                blur_radius: px(glow_blur),
                spread_radius: px(0.0),
                inset: false,
            }],
            PowerButtonVisual::Switching { .. } => vec![BoxShadow {
                color: accent.opacity(0.18),
                offset: point(px(glow_off), px(glow_off)),
                blur_radius: px((18.0 * scale).max(7.0)),
                spread_radius: px(0.0),
                inset: false,
            }],
            PowerButtonVisual::Stopped => {
                if hovered {
                    vec![BoxShadow {
                        color: accent.opacity(if is_dark { 0.22 } else { 0.16 }),
                        offset: point(px(glow_off), px(glow_off)),
                        blur_radius: px((18.0 * scale).max(7.0)),
                        spread_radius: px(0.0),
                        inset: false,
                    }]
                } else {
                    Vec::new()
                }
            }
        }
    };

    let shadows_rest = make_shadows(false);
    let shadows_hover = make_shadows(true);

    let muted_fg = p.muted_foreground;
    let fg = p.foreground;
    let id_el: ElementId = id.into();
    let spin_id = format!("{id_el:?}-spin");
    let bounds_cell = Rc::new(Cell::new(Bounds::<Pixels>::default()));
    let bounds_canvas = bounds_cell.clone();
    let bounds_click = bounds_cell;

    // Canvas paints the drop shadow, circular matte face, quiet border, tapered top-left
    // neon rim arc ON TOP of the border, and bold round-capped power symbol — all driven by
    // the exact circular hitbox state.
    let surface_canvas = canvas(
        |bounds, window, _cx| window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal),
        move |bounds, hitbox, window, _cx| {
            bounds_canvas.set(bounds);
            let w = f32::from(bounds.size.width);
            let h = f32::from(bounds.size.height);
            let d = w.min(h);
            if d <= 2.0 {
                return;
            }
            let cx = f32::from(bounds.origin.x) + w * 0.5;
            let cy = f32::from(bounds.origin.y) + h * 0.5;
            let radius = d * 0.5;

            let inside_circle = point_in_circle(bounds, window.mouse_position());
            let hovered = !switching
                && !window.last_input_was_touch()
                && hitbox.is_hovered(window)
                && inside_circle;

            let current_view = window.current_view();
            let hb_move = hitbox.clone();
            window.on_mouse_event(move |ev: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture {
                    let next = !switching
                        && !window.last_input_was_touch()
                        && hb_move.is_hovered(window)
                        && point_in_circle(bounds, ev.position);
                    if next != hovered {
                        cx.notify(current_view);
                    }
                }
            });
            if hovered {
                window.on_mouse_event(move |_: &MouseExitEvent, phase, _window, cx| {
                    if phase == DispatchPhase::Capture {
                        cx.notify(current_view);
                    }
                });
                window.set_cursor_style(gpui::CursorStyle::PointingHand, &hitbox);
            } else if switching && hitbox.is_hovered(window) && inside_circle {
                window.set_cursor_style(gpui::CursorStyle::OperationNotAllowed, &hitbox);
            }

            let circle_bounds = Bounds::new(
                point(px(cx - radius), px(cy - radius)),
                size(px(d), px(d)),
            );
            let circle_corners = Corners::all(px(radius));

            let shadows = if hovered {
                &shadows_hover
            } else {
                &shadows_rest
            };
            if !shadows.is_empty() {
                window.paint_drop_shadows(circle_bounds, circle_corners, shadows);
            }

            window.paint_quad(quad(
                circle_bounds,
                circle_corners,
                if hovered { hover_bg } else { face_bg },
                Edges::all(px(1.0)),
                if hovered { hover_border } else { rim_border },
                BorderStyle::Solid,
            ));

            // --- 1. Tapered top-left neon rim arc (148° -> 312°, peaking sharply at 230° top-left) ---
            let (arc_color, core_alpha, bloom_alpha) = match state {
                PowerButtonVisual::Running => (
                    accent,
                    1.0,
                    if hovered { 1.0 } else { 0.92 },
                ),
                PowerButtonVisual::Error => (
                    accent,
                    if hovered { 1.0 } else { 0.95 },
                    if hovered { 0.95 } else { 0.85 },
                ),
                PowerButtonVisual::Switching { .. } => (accent, 0.78, 0.70),
                PowerButtonVisual::Stopped => {
                    if hovered {
                        (accent, 0.80, 0.65)
                    } else if is_dark {
                        (fg, 0.14, 0.0)
                    } else {
                        (fg, 0.12, 0.0)
                    }
                }
            };

            let arc_radius = (radius - (d * 0.014).max(1.0)).max(2.0);
            let start_rad = 148.0_f32.to_radians();
            let end_rad = 312.0_f32.to_radians();
            let steps: usize = if d >= 64.0 { 48 } else { 24 };
            let step_angle = (end_rad - start_rad) / (steps as f32);

            for i in 0..steps {
                let t = (i as f32 + 0.5) / (steps as f32);
                let bell = (PI * t).sin().powf(1.65);
                if bell < 0.02 {
                    continue;
                }
                let a0 = start_rad + (i as f32) * step_angle;
                let a1 = a0 + step_angle * 1.14;
                let p0 = point(px(cx + arc_radius * a0.cos()), px(cy + arc_radius * a0.sin()));
                let p1 = point(px(cx + arc_radius * a1.cos()), px(cy + arc_radius * a1.sin()));

                if bloom_alpha > 0.01 {
                    let bloom_r = (arc_radius - (d * 0.015).max(0.8)).max(1.0);
                    let bp0 = point(px(cx + bloom_r * a0.cos()), px(cy + bloom_r * a0.sin()));
                    let bp1 = point(px(cx + bloom_r * a1.cos()), px(cy + bloom_r * a1.sin()));
                    let bloom_w = (d * 0.072).max(3.2);
                    let mut pb = PathBuilder::default().with_style(PathStyle::Stroke(StrokeOptions {
                        line_width: bloom_w,
                        line_cap: LineCap::Round,
                        line_join: LineJoin::Round,
                        ..Default::default()
                    }));
                    pb.move_to(bp0);
                    pb.line_to(bp1);
                    if let Ok(path) = pb.build() {
                        window.paint_path(path, arc_color.opacity(bell * bloom_alpha * 0.18));
                    }

                    let mid_w = (d * 0.036).max(2.0);
                    let mut pb = PathBuilder::default().with_style(PathStyle::Stroke(StrokeOptions {
                        line_width: mid_w,
                        line_cap: LineCap::Round,
                        line_join: LineJoin::Round,
                        ..Default::default()
                    }));
                    pb.move_to(p0);
                    pb.line_to(p1);
                    if let Ok(path) = pb.build() {
                        window.paint_path(path, arc_color.opacity(bell * bloom_alpha * 0.48));
                    }
                }

                let core_w = (d * 0.021).max(1.3) * (0.45 + 0.55 * bell);
                let core_col = if bloom_alpha > 0.01 {
                    mix_hsla(gpui::white(), if is_dark { 0.52 } else { 0.30 } * bell, arc_color)
                } else {
                    arc_color
                };
                let mut pb = PathBuilder::default().with_style(PathStyle::Stroke(StrokeOptions {
                    line_width: core_w,
                    line_cap: LineCap::Round,
                    line_join: LineJoin::Round,
                    ..Default::default()
                }));
                pb.move_to(p0);
                pb.line_to(p1);
                if let Ok(path) = pb.build() {
                    window.paint_path(path, core_col.opacity(bell * core_alpha));
                }
            }

            // --- 2. Bold round-capped Power symbol (skipped while switching so spinner renders cleanly) ---
            if switching {
                return;
            }

            let icon_r = d * 0.21;
            let icon_sw = (d * 0.056).max(2.0);
            let (icon_color, icon_glow) = match state {
                PowerButtonVisual::Running => (
                    if hovered {
                        mix_hsla(gpui::white(), 0.12, accent)
                    } else {
                        accent
                    },
                    if hovered { 0.24 } else { 0.18 },
                ),
                PowerButtonVisual::Error => (accent, if hovered { 0.22 } else { 0.16 }),
                PowerButtonVisual::Stopped => {
                    if hovered {
                        (accent, 0.16)
                    } else {
                        (mix_hsla(fg, 0.30, muted_fg), 0.0)
                    }
                }
                PowerButtonVisual::Switching { .. } => unreachable!(),
            };

            let paint_power_glyph = |width: f32, color: gpui::Hsla, window: &mut Window| {
                let g_start = (-50.0_f32).to_radians();
                let g_end = 230.0_f32.to_radians();
                let g_steps: usize = if d >= 64.0 { 40 } else { 24 };
                let mut ring_pb = PathBuilder::default().with_style(PathStyle::Stroke(StrokeOptions {
                    line_width: width,
                    line_cap: LineCap::Round,
                    line_join: LineJoin::Round,
                    ..Default::default()
                }));
                for i in 0..=g_steps {
                    let frac = (i as f32) / (g_steps as f32);
                    let ang = g_start + (g_end - g_start) * frac;
                    let pt = point(px(cx + icon_r * ang.cos()), px(cy + icon_r * ang.sin()));
                    if i == 0 {
                        ring_pb.move_to(pt);
                    } else {
                        ring_pb.line_to(pt);
                    }
                }
                if let Ok(path) = ring_pb.build() {
                    window.paint_path(path, color);
                }

                let mut stem_pb = PathBuilder::default().with_style(PathStyle::Stroke(StrokeOptions {
                    line_width: width,
                    line_cap: LineCap::Round,
                    line_join: LineJoin::Round,
                    ..Default::default()
                }));
                stem_pb.move_to(point(px(cx), px(cy - icon_r * 1.14)));
                stem_pb.line_to(point(px(cx), px(cy - icon_r * 0.08)));
                if let Ok(path) = stem_pb.build() {
                    window.paint_path(path, color);
                }
            };

            if icon_glow > 0.01 {
                paint_power_glyph(icon_sw * 2.0, accent.opacity(icon_glow * 0.42), window);
                paint_power_glyph(icon_sw * 1.4, accent.opacity(icon_glow * 0.60), window);
            }
            paint_power_glyph(icon_sw, icon_color, window);
        },
    )
    .absolute()
    .inset_0();

    let spin_size = (diameter * 0.40).max(16.0);
    let was_running = matches!(
        state,
        PowerButtonVisual::Switching { was_running: true }
    );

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
        .when_some(extra_child, |el, child| el.child(child))
        .child(surface_canvas)
        .when(switching, |el| {
            let spinner = if animate {
                if diameter >= 64.0 {
                    directed_rotating_icon(
                        spin_id,
                        "loader-circle",
                        px(spin_size),
                        accent,
                        was_running,
                        animate,
                    )
                    .into_any_element()
                } else {
                    rotating_icon(spin_id, "loader-circle", px(spin_size), accent, animate)
                        .into_any_element()
                }
            } else {
                lucide_icon("loader-circle", px(spin_size), accent).into_any_element()
            };
            el.child(spinner)
        })
}

#[cfg(test)]
mod tests {
    use super::point_in_circle;
    use gpui::{Bounds, point, px, size};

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
}
