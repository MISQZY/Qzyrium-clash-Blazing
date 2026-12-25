//! Interactive 9-step Onboarding Tour Overlay with live spotlight cutout and animated positioning.

use super::get_tour_target;
use super::mascot::{render_tour_mascot, MascotPose};
use crate::components::{app_tooltip, ease_ui, lucide_icon, reduced_motion};
use crate::i18n::ActiveI18n;
use crate::state::{AppState, NavTab};
use crate::theme::{ActiveQzyriumPalette, QzyriumPalette};
use gpui::{
    canvas, div, point, prelude::FluentBuilder as _, px, quad, size, App, BorderStyle, Bounds,
    BoxShadow, Corners, Div, Edges, Entity, InteractiveElement, IntoElement, ParentElement, Pixels,
    Stateful, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::StyledExt;
use serde_json::json;

#[derive(Clone, Copy, PartialEq)]
struct TourBox {
    left: f32,
    top: f32,
    width: f32,
    height: f32,
}

fn move_tour_box(window: &mut Window, cx: &mut App, key: &'static str, target: TourBox) -> TourBox {
    let motion = window.use_keyed_state(key, cx, |_, _| {
        (target, target, target, std::time::Instant::now())
    });
    motion.update(cx, |(from, to, current, started), _| {
        if *to != target {
            *from = *current;
            *to = target;
            *started = std::time::Instant::now();
        }
        let t = started.elapsed().as_secs_f32() / 0.15;
        if t >= 1.0 || *from == target || reduced_motion() {
            *current = target;
        } else {
            window.request_animation_frame();
            let k = ease_ui(t);
            let mix = |a: f32, b: f32| a + (b - a) * k;
            *current = TourBox {
                left: mix(from.left, target.left),
                top: mix(from.top, target.top),
                width: mix(from.width, target.width),
                height: mix(from.height, target.height),
            };
        }
        *current
    })
}

fn overlaps(a: TourBox, b: TourBox, margin: f32) -> bool {
    a.left < b.left + b.width + margin
        && a.left + a.width > b.left - margin
        && a.top < b.top + b.height + margin
        && a.top + a.height > b.top - margin
}

/// Direct Rust port of Electron `lib/tour-layout.ts::placeTourMascot`.
fn place_tour_mascot(area: TourBox, card: TourBox, spotlight: Option<TourBox>) -> Option<TourBox> {
    const PAD: f32 = 16.0;
    const ASPECT: f32 = 200.0 / 220.0;
    let card_cx = card.left + card.width * 0.5;
    let card_cy = card.top + card.height * 0.5;
    let area_cx = area.left + area.width * 0.5;
    let area_cy = area.top + area.height * 0.5;
    let go_right = card_cx < area_cx;
    let go_bottom = card_cy < area_cy;

    for height in [164.0_f32, 136.0, 110.0, 84.0] {
        let width = height * ASPECT;
        let corners = [
            (go_right, go_bottom),
            (!go_right, go_bottom),
            (go_right, !go_bottom),
            (!go_right, !go_bottom),
        ];
        for (right, bottom) in corners {
            let left = if right {
                area.left + area.width - width - PAD
            } else {
                area.left + PAD
            };
            let top = if bottom {
                area.top + area.height - height - PAD
            } else {
                area.top + PAD
            };
            let b = TourBox {
                left,
                top,
                width,
                height,
            };
            if overlaps(b, card, 12.0) {
                continue;
            }
            if let Some(sp) = spotlight {
                if overlaps(b, sp, 8.0) {
                    continue;
                }
            }
            return Some(b);
        }
    }
    None
}

// Exact 9 steps matching Electron `TourProvider.tsx` & `TourOverlay.tsx`
const TOUR_STEPS: &[(&str, &str, NavTab, MascotPose, Option<&'static str>)] = &[
    (
        "tour_welcome_title",
        "tour_welcome_description",
        NavTab::Dashboard,
        MascotPose::Smirk,
        None,
    ),
    (
        "tour_navigation_title",
        "tour_navigation_description",
        NavTab::Dashboard,
        MascotPose::Navigate,
        Some("navigation"),
    ),
    (
        "tour_profiles_title",
        "tour_profiles_description",
        NavTab::Profiles,
        MascotPose::File,
        Some("add-profile"),
    ),
    (
        "tour_proxies_title",
        "tour_proxies_description",
        NavTab::Proxies,
        MascotPose::Cool,
        Some("proxies"),
    ),
    (
        "tour_capture_title",
        "tour_capture_description",
        NavTab::Settings,
        MascotPose::Guard,
        Some("capture"),
    ),
    (
        "tour_connect_title",
        "tour_connect_description",
        NavTab::Dashboard,
        MascotPose::Power,
        Some("connect"),
    ),
    (
        "tour_routing_title",
        "tour_routing_description",
        NavTab::Dashboard,
        MascotPose::Confused,
        Some("routing"),
    ),
    (
        "tour_connections_title",
        "tour_connections_description",
        NavTab::Connections,
        MascotPose::Navigate,
        Some("connections"),
    ),
    (
        "tour_finish_title",
        "tour_finish_description",
        NavTab::Settings,
        MascotPose::Peace,
        Some("restart-tour"),
    ),
];

fn render_tour_card(
    p: &QzyriumPalette,
    state_entity: &Entity<AppState>,
    idx: usize,
    card_w: f32,
    max_height: f32,
    mascot_name: &str,
    cx: &App,
) -> Stateful<Div> {
    let p = p.clone();
    let total = TOUR_STEPS.len();
    let (title_key, desc_key, _, _, _) = TOUR_STEPS[idx];
    let counter_lbl = cx.t_args(
        "app",
        "tourCounter",
        &[
            ("current", &(idx + 1).to_string()),
            ("total", &total.to_string()),
        ],
    );
    let title = cx.t("app", title_key);
    let desc = cx.t_args("app", desc_key, &[("name", mascot_name)]);
    let skip_lbl = cx.t("app", "tourSkip");
    let back_lbl = cx.t("app", "tourBack");
    let next_lbl = cx.t("app", "tourNext");
    let finish_lbl = cx.t("app", "tourFinish");
    let close_tip = cx.t("app", "tourClose");

    let st_close = state_entity.clone();
    let st_skip = state_entity.clone();
    let st_prev = state_entity.clone();
    let st_next = state_entity.clone();

    div()
        .id("tour-card")
        .relative()
        .left_0()
        .top_0()
        .w(px(card_w))
        .max_w_full()
        .max_h(px(max_height))
        .overflow_y_scroll()
        .p(px(20.0))
        .rounded(px(18.0))
        .bg(p.popover)
        .border_1()
        .border_color(p.border)
        .shadow(vec![BoxShadow {
            color: gpui::black().opacity(0.35),
            offset: point(px(0.0), px(24.0)),
            blur_radius: px(80.0),
            spread_radius: px(0.0),
            inset: false,
        }])
        .flex()
        .flex_col()
        .gap(px(16.0))
        // Top row: localized counter ("Шаг X из 9") + Close X button
        .child(
            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_medium()
                        .text_color(p.muted_foreground)
                        .child(counter_lbl),
                )
                .child(
                    div()
                        .id("tour-close-x")
                        .flex_shrink_0()
                        .p(px(5.0))
                        .rounded(px(6.0))
                        .cursor_pointer()
                        .tooltip(app_tooltip(close_tip))
                        .hover(move |s| s.bg(p.muted))
                        .on_click(move |_, _, cx| {
                            st_close.update(cx, |s, cx| {
                                s.tour_open = false;
                                s.save_settings_patch(
                                    json!({ "general": { "tourCompleted": true } }),
                                    cx,
                                );
                                cx.notify();
                            });
                        })
                        .child(lucide_icon("x", px(16.0), p.muted_foreground)),
                ),
        )
        // Title & description
        .child(
            div()
                .id("tour-card-body")
                .flex_1()
                .min_h(px(0.0))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .text_base()
                        .line_height(px(24.0))
                        .font_semibold()
                        .text_color(p.popover_foreground)
                        .child(title),
                )
                .child(
                    div()
                        .min_h(px(104.0))
                        .text_xs()
                        .line_height(px(19.5))
                        .text_color(p.muted_foreground)
                        .child(desc),
                ),
        )
        // 9-segment horizontal progress bar matching `.tour-progress`
        .child(
            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(px(5.0))
                .children((0..total).map(|i| {
                    div().flex_1().h(px(3.0)).rounded(px(2.0)).bg(if i <= idx {
                        p.primary
                    } else {
                        p.muted
                    })
                })),
        )
        // Footer buttons matching Electron `TourOverlay.tsx`
        .child(
            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(if idx > 0 {
                    let prev_tab = TOUR_STEPS[idx - 1].2;
                    div()
                        .id("tour-prev")
                        .flex_shrink_0()
                        .h(px(32.0))
                        .px(px(12.0))
                        .rounded(px(8.0))
                        .bg(p.card.opacity(0.88))
                        .border_1()
                        .border_color(p.border)
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .text_xs()
                        .font_medium()
                        .whitespace_nowrap()
                        .text_color(p.foreground)
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.muted))
                        .on_click(move |_, _, cx| {
                            st_prev.update(cx, |s, cx| {
                                s.tour_step = s.tour_step.saturating_sub(1);
                                s.set_tab(prev_tab, cx);
                                cx.notify();
                            });
                        })
                        .child(lucide_icon("arrow-left", px(14.0), p.foreground))
                        .child(back_lbl)
                        .into_any_element()
                } else {
                    div()
                        .id("tour-skip")
                        .flex_shrink_0()
                        .h(px(32.0))
                        .px(px(10.0))
                        .rounded(px(8.0))
                        .flex()
                        .items_center()
                        .text_xs()
                        .whitespace_nowrap()
                        .text_color(p.muted_foreground)
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.muted).text_color(p.foreground))
                        .on_click(move |_, _, cx| {
                            st_skip.update(cx, |s, cx| {
                                s.tour_open = false;
                                s.save_settings_patch(
                                    json!({ "general": { "tourCompleted": true } }),
                                    cx,
                                );
                                cx.notify();
                            });
                        })
                        .child(skip_lbl)
                        .into_any_element()
                })
                .child(
                    div()
                        .id("tour-next")
                        .flex_shrink_0()
                        .h(px(32.0))
                        .px(px(14.0))
                        .rounded(px(8.0))
                        .bg(p.primary)
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .text_xs()
                        .font_medium()
                        .whitespace_nowrap()
                        .text_color(p.primary_foreground)
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.primary.opacity(0.9)))
                        .active(move |s| s.bg(p.primary.opacity(0.8)))
                        .on_click(move |_, _, cx| {
                            st_next.update(cx, |s, cx| {
                                if s.tour_step + 1 < total {
                                    s.tour_step += 1;
                                    s.set_tab(TOUR_STEPS[s.tour_step].2, cx);
                                } else {
                                    s.tour_open = false;
                                    s.save_settings_patch(
                                        json!({ "general": { "tourCompleted": true } }),
                                        cx,
                                    );
                                }
                                cx.notify();
                            });
                        })
                        .child(if idx + 1 < total {
                            next_lbl
                        } else {
                            finish_lbl
                        })
                        .child(lucide_icon("arrow-right", px(14.0), p.primary_foreground)),
                ),
        )
}

fn render_tour_spotlight(
    p: &QzyriumPalette,
    state_entity: Entity<AppState>,
    target_key: Option<&'static str>,
    prev_target: Option<TourBox>,
    spotlight: Option<TourBox>,
) -> impl IntoElement {
    let spotlight_primary = p.primary;
    canvas(
        |_bounds, _window, _cx| {},
        move |overlay_bounds: Bounds<Pixels>, _, window, _cx| {
            let ox: f32 = overlay_bounds.origin.x.into();
            let oy: f32 = overlay_bounds.origin.y.into();
            let ow: f32 = overlay_bounds.size.width.into();
            let oh: f32 = overlay_bounds.size.height.into();
            let dim = gpui::black().opacity(0.65);

            let live = target_key.and_then(get_tour_target).filter(|b| {
                let bh: f32 = b.size.height.into();
                let bw: f32 = b.size.width.into();
                let by: f32 = b.origin.y.into();
                bw > 4.0 && bh > 4.0 && by + bh > oy + 4.0 && by < oy + oh - 4.0
            });

            // If freshly painted target bounds differ from the bounds used during render,
            // request 1 next-frame layout pass so Card & Mascot snap next to the spotlight.
            if let Some(lb) = live {
                let lx: f32 = lb.origin.x.into();
                let ly: f32 = lb.origin.y.into();
                let lw: f32 = lb.size.width.into();
                let lh: f32 = lb.size.height.into();
                let changed = match prev_target {
                    None => true,
                    Some(pb) => {
                        (pb.left - lx).abs() > 2.0
                            || (pb.top - ly).abs() > 2.0
                            || (pb.width - lw).abs() > 2.0
                            || (pb.height - lh).abs() > 2.0
                    }
                };
                if changed {
                    let st = state_entity.clone();
                    window.on_next_frame(move |_, cx| {
                        st.update(cx, |_, cx| cx.notify());
                    });
                }

                // Cutout padded by 5px on each side (matching `.tour-spotlight`)
                let TourBox {
                    left: lx,
                    top: ly,
                    width: lw,
                    height: lh,
                } = spotlight.unwrap_or(TourBox {
                    left: lx,
                    top: ly,
                    width: lw,
                    height: lh,
                });
                let pad = 5.0_f32;
                let sx = (lx - pad).clamp(ox, ox + ow);
                let sy = (ly - pad).clamp(oy, oy + oh);
                let sr = (lx + lw + pad).clamp(ox, ox + ow);
                let sb = (ly + lh + pad).clamp(oy, oy + oh);
                let sw = (sr - sx).max(0.0);
                let sh = (sb - sy).max(0.0);

                let fill_rect = |x: f32, y: f32, w: f32, h: f32, win: &mut Window| {
                    if w > 0.5 && h > 0.5 {
                        win.paint_quad(quad(
                            Bounds::new(point(px(x), px(y)), size(px(w), px(h))),
                            Corners::default(),
                            dim,
                            Edges::default(),
                            gpui::transparent_black(),
                            BorderStyle::Solid,
                        ));
                    }
                };

                // 4 dimmed bands surrounding the crisp un-dimmed target area
                fill_rect(ox, oy, ow, sy - oy, window);
                fill_rect(ox, sb, ow, (oy + oh) - sb, window);
                fill_rect(ox, sy, sx - ox, sh, window);
                fill_rect(sr, sy, (ox + ow) - sr, sh, window);

                // Crisp 2px primary border frame around the spotlight cutout (matching `.tour-spotlight`)
                let spot_bounds = Bounds::new(point(px(sx), px(sy)), size(px(sw), px(sh)));
                window.paint_quad(quad(
                    spot_bounds,
                    Corners::all(px(12.0)),
                    gpui::transparent_black(),
                    Edges::all(px(2.0)),
                    spotlight_primary,
                    BorderStyle::Solid,
                ));
            } else {
                // Full-screen dimmer (e.g. step 0 Welcome or target temporarily unavailable)
                window.paint_quad(quad(
                    overlay_bounds,
                    Corners::default(),
                    dim,
                    Edges::default(),
                    gpui::transparent_black(),
                    BorderStyle::Solid,
                ));
            }
        },
    )
    .size_full()
}

/// 9-step localized Interactive Onboarding Tour matching `TourProvider.tsx`, `TourOverlay.tsx`,
/// `TourMascot.tsx`, and `tour.css` with live spotlight cutout around the active step's UI target.
pub fn render_tour_overlay(
    state_entity: Entity<AppState>,
    window: &mut Window,
    cx: &mut App,
) -> gpui::AnyElement {
    if !state_entity.read(cx).tour_open {
        return div().into_any_element();
    }
    let p = cx.palette().clone();
    let step = state_entity.read(cx).tour_step;
    let idx = step.min(TOUR_STEPS.len() - 1);
    let (_, _, _, pose, target_key) = TOUR_STEPS[idx];
    let mascot_name = cx.t("app", "tourMascotName");

    let vp = window.viewport_size();
    let win_w: f32 = vp.width.into();
    let win_h: f32 = vp.height.into();
    let titlebar_bottom: f32 = 37.0;

    // Resolve live target bounds recorded on the previous/current paint pass
    let target_box: Option<TourBox> = target_key
        .and_then(get_tour_target)
        .map(|b| TourBox {
            left: b.origin.x.into(),
            top: b.origin.y.into(),
            width: b.size.width.into(),
            height: b.size.height.into(),
        })
        .filter(|b| {
            b.width > 4.0
                && b.height > 4.0
                && b.top + b.height > titlebar_bottom + 4.0
                && b.top < win_h - 4.0
        });

    let card_w = (win_w - 24.0).clamp(1.0, 360.0);
    // Two borders, padding, counter, title, description, progress, controls and gaps.
    let max_height = (win_h - titlebar_bottom - 24.0).max(1.0);
    let card_h = 336.0_f32.min(max_height);
    let min_top = titlebar_bottom + 12.0;
    let clamp_x = |v: f32| v.clamp(12.0, (win_w - card_w - 12.0).max(12.0));
    let clamp_y = |v: f32| v.clamp(min_top, (win_h - card_h - 12.0).max(min_top));

    let card_box = if let Some(rect) = target_box {
        let candidates = [
            (
                rect.left + rect.width + 18.0,
                rect.top + (rect.height - card_h) * 0.5,
            ),
            (
                rect.left - card_w - 18.0,
                rect.top + (rect.height - card_h) * 0.5,
            ),
            (
                rect.left + (rect.width - card_w) * 0.5,
                rect.top + rect.height + 18.0,
            ),
            (
                rect.left + (rect.width - card_w) * 0.5,
                rect.top - card_h - 18.0,
            ),
        ]
        .map(|(l, t)| TourBox {
            left: clamp_x(l),
            top: clamp_y(t),
            width: card_w,
            height: card_h,
        });

        let has_clearance = |gap: f32, c: TourBox| -> bool {
            c.left >= rect.left + rect.width + gap
                || c.left + c.width <= rect.left - gap
                || c.top >= rect.top + rect.height + gap
                || c.top + c.height <= rect.top - gap
        };
        let overlap_area = |c: TourBox| -> f32 {
            let x = ((c.left + c.width).min(rect.left + rect.width + 5.0)
                - c.left.max(rect.left - 5.0))
            .max(0.0);
            let y = ((c.top + c.height).min(rect.top + rect.height + 5.0)
                - c.top.max(rect.top - 5.0))
            .max(0.0);
            x * y
        };

        candidates
            .iter()
            .copied()
            .find(|&c| has_clearance(10.0, c))
            .or_else(|| candidates.iter().copied().find(|&c| has_clearance(5.0, c)))
            .unwrap_or_else(|| {
                candidates
                    .into_iter()
                    .min_by(|a, b| {
                        overlap_area(*a)
                            .partial_cmp(&overlap_area(*b))
                            .unwrap_or(std::cmp::Ordering::Equal)
                    })
                    .unwrap_or(candidates[0])
            })
    } else {
        TourBox {
            left: clamp_x((win_w - card_w) * 0.5),
            top: clamp_y(titlebar_bottom + (win_h - titlebar_bottom - card_h) * 0.5),
            width: card_w,
            height: card_h,
        }
    };

    let mascot_box = place_tour_mascot(
        TourBox {
            left: 16.0,
            top: titlebar_bottom + 16.0,
            width: (win_w - 32.0).max(120.0),
            height: (win_h - titlebar_bottom - 32.0).max(120.0),
        },
        card_box,
        target_box,
    );

    let card_box = move_tour_box(window, cx, "tour-card-motion", card_box);
    let mascot_box = mascot_box.map(|b| move_tour_box(window, cx, "tour-mascot-motion", b));
    let spotlight = target_box.map(|b| move_tour_box(window, cx, "tour-spotlight-motion", b));
    let card_el = render_tour_card(&p, &state_entity, idx, card_w, card_h, &mascot_name, cx);

    // Full-viewport overlay starting below TitleBar (y = 37px) so window controls stay usable,
    // painting a 4-quadrant dimmed cutout around the live target bounds + glowing 2px primary ring.
    div()
        .id("tour-overlay-backdrop")
        .absolute()
        .top(px(titlebar_bottom))
        .left_0()
        .right_0()
        .bottom_0()
        .occlude()
        .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .child(render_tour_spotlight(
            &p,
            state_entity,
            target_key,
            target_box,
            spotlight,
        ))
        // Mascot placed in opposite viewport corner (offset by -titlebar_bottom since parent starts at titlebar_bottom)
        .when_some(mascot_box, |root, mb| {
            root.child(
                div()
                    .absolute()
                    .left(px(mb.left))
                    .top(px((mb.top - titlebar_bottom).max(8.0)))
                    .child(render_tour_mascot(&p, pose, &mascot_name, mb.height)),
            )
        })
        // Tour Card positioned cleanly beside/opposite spotlight
        .child(
            div()
                .absolute()
                .left(px(card_box.left))
                .top(px((card_box.top - titlebar_bottom).max(8.0)))
                .child(card_el),
        )
        .into_any_element()
}
