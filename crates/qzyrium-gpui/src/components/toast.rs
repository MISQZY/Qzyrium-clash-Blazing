use super::{copy_with_feedback, lucide_icon, maybe_scroll_box};
use crate::i18n::ActiveI18n;
use crate::state::{AppState, ToastKind};
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    canvas, div, point, prelude::FluentBuilder as _, px, quad, size, AnimationExt as _, App,
    BorderStyle, Bounds, ContentMask, Corners, Edges, Entity, Hsla, InteractiveElement,
    IntoElement, ParentElement, Pixels, SharedString, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::StyledExt;

fn render_toast_countdown_canvas(
    frac: f32,
    track_color: Hsla,
    fill_color: Hsla,
    card_bg: Hsla,
) -> gpui::AnyElement {
    let frac = frac.clamp(0.0, 1.0);
    canvas(
        |_, _, _| {},
        move |bounds: Bounds<Pixels>, _, window, _| {
            let radii = Corners {
                top_left: px(13.0),
                top_right: px(13.0),
                bottom_left: px(0.0),
                bottom_right: px(0.0),
            };
            // 1. Track hugging full width and rounded top corners
            window.paint_quad(quad(
                bounds,
                radii,
                track_color,
                Edges::default(),
                Hsla::transparent_black(),
                BorderStyle::default(),
            ));
            // 2. Clipped progress fill following the exact same rounded top corners
            if frac > 0.001 {
                window.with_content_mask(
                    Some(ContentMask {
                        bounds: Bounds::new(
                            bounds.origin,
                            size(bounds.size.width * frac, bounds.size.height),
                        ),
                    }),
                    |window| {
                        window.paint_quad(quad(
                            bounds,
                            radii,
                            fill_color,
                            Edges::default(),
                            Hsla::transparent_black(),
                            BorderStyle::default(),
                        ));
                    },
                );
            }
            // 3. Inner card mask carving out a crisp 2px rounded strip flush to both borders
            window.paint_quad(quad(
                Bounds::new(
                    point(bounds.origin.x, bounds.origin.y + px(2.0)),
                    size(
                        bounds.size.width,
                        (bounds.size.height - px(2.0)).max(px(0.0)),
                    ),
                ),
                radii,
                card_bg,
                Edges::default(),
                Hsla::transparent_black(),
                BorderStyle::default(),
            ));
        },
    )
    .size_full()
    .into_any_element()
}

/// Rich bottom-right notification stack matching `ToastNotification.tsx`
/// (supports title, expandable technical details box, and inline Restart as Administrator button).
pub fn render_toasts(
    state_entity: Entity<AppState>,
    window: &mut Window,
    cx: &mut App,
) -> gpui::AnyElement {
    if state_entity.read(cx).toasts.is_empty() {
        return div().into_any_element();
    }
    let p = cx.palette().clone();
    let (toasts, sidebar_pos, sidebar_open) = {
        let s = state_entity.read(cx);
        (s.toasts.clone(), s.sidebar_position, s.sidebar_open)
    };
    let bottom_offset = if sidebar_pos == crate::state::SidebarPosition::Bottom {
        64.0
    } else {
        16.0
    };
    let right_offset = if sidebar_pos == crate::state::SidebarPosition::Right {
        if sidebar_open {
            272.0
        } else {
            80.0
        }
    } else {
        16.0
    };
    let max_stack_h =
        (f32::from(window.viewport_size().height) - 37.0 - bottom_offset - 16.0).max(180.0);

    div()
        .absolute()
        .bottom(px(bottom_offset))
        .right(px(right_offset))
        .max_h(px(max_stack_h))
        .overflow_hidden()
        .flex()
        .flex_col()
        .justify_end()
        .gap(px(8.0))
        .w(px(384.0))
        .max_w(window.viewport_size().width - px(right_offset + 16.0))
        .children(toasts.into_iter().map(|toast| {
            let (accent, icon_name) = match toast.kind {
                ToastKind::Success => (p.success, "circle-check"),
                ToastKind::Warning => (p.warning, "triangle-alert"),
                ToastKind::Error => (p.destructive, "circle-alert"),
                ToastKind::Info => (p.primary, "info"),
            };
            let entity_close = state_entity.clone();
            let entity_details = state_entity.clone();
            let entity_copy = state_entity.clone();
            let entity_hover = state_entity.clone();
            let tid = toast.id;
            let toast_copy_key = format!("toast-copy:{tid}");
            let is_toast_copied = state_entity.read(cx).is_copied(&toast_copy_key);
            let start_frac = if toast.duration_ms > 0 {
                (toast.remaining_ms as f32 / toast.duration_ms as f32).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let show_countdown = !toast.details_expanded && toast.duration_ms > 0;
            let toast_hovered = toast.hovered;
            let track_color = p.background.opacity(0.45);
            let fill_color = if toast_hovered {
                crate::theme::mix_hsla(accent, 0.16, p.muted)
            } else {
                crate::theme::mix_hsla(accent, 0.28, p.muted)
            };
            let bar_epoch = toast.anim_epoch;
            let bar_remaining_ms = toast.remaining_ms;
            let details_label = if toast.details_expanded {
                cx.t("common", "hideDetails")
            } else {
                cx.t("common", "details")
            };
            let copy_label = cx.t("connections", "copy");
            let show_copy = matches!(toast.kind, ToastKind::Error | ToastKind::Warning);
            #[cfg(windows)]
            let admin_btn = toast.show_admin_restart.then(|| {
                let entity_admin = state_entity.clone();
                let admin_label = cx.t("common", "restartAsAdministrator");
                div()
                    .id(("toast-admin-restart", tid as usize))
                    .px(px(10.0))
                    .py(px(4.0))
                    .rounded(px(6.0))
                    .bg(p.warning.opacity(0.18))
                    .border_1()
                    .border_color(p.warning.opacity(0.45))
                    .text_size(px(11.0))
                    .font_medium()
                    .text_color(p.warning)
                    .cursor_pointer()
                    .hover(move |st| st.bg(p.warning.opacity(0.28)))
                    .active(move |st| st.bg(p.warning.opacity(0.36)))
                    .on_click(move |_, _, cx| {
                        entity_admin.update(cx, |s, cx| s.restart_as_admin(cx));
                    })
                    .child(admin_label)
            });
            #[cfg(not(windows))]
            let admin_btn: Option<gpui::Stateful<gpui::Div>> = None;

            let title = toast
                .title
                .filter(|title| !title.is_empty())
                .unwrap_or_else(|| {
                    cx.t(
                        "common",
                        match toast.kind {
                            ToastKind::Warning => "attention",
                            ToastKind::Error => "error",
                            _ => "info",
                        },
                    )
                });
            let message = toast.message.trim();
            let message = message
                .strip_prefix("Error:")
                .unwrap_or(message)
                .trim()
                .to_owned();
            let long = message.encode_utf16().count() > 120 || message.contains('\n');
            let details = toast.details.or_else(|| long.then(|| message.clone()));
            let card = div()
                .id(("toast", tid as usize))
                .relative()
                .overflow_hidden()
                .occlude()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .p(px(14.0))
                .rounded(px(14.0))
                .bg(p.popover)
                .border_1()
                .border_color(if matches!(toast.kind, ToastKind::Info) {
                    super::card_border_color(&p)
                } else {
                    accent.opacity(0.30)
                })
                .shadow_lg()
                .on_hover(move |hovered, _, cx| {
                    entity_hover.update(cx, |s, cx| s.set_toast_hovered(tid, *hovered, cx));
                })
                .when(show_countdown, |card| {
                    let card_bg = p.popover;
                    let bar_wrap = div()
                        .absolute()
                        .top(px(0.0))
                        .left(px(0.0))
                        .right(px(0.0))
                        .h(px(12.0));
                    let bar_el =
                        if toast_hovered || super::reduced_motion() || !window.is_window_active() {
                            bar_wrap
                                .child(render_toast_countdown_canvas(
                                    start_frac,
                                    track_color,
                                    fill_color,
                                    card_bg,
                                ))
                                .into_any_element()
                        } else {
                            bar_wrap
                                .with_animation(
                                    SharedString::from(format!("toast-bar-{tid}-{bar_epoch}")),
                                    gpui::Animation::new(std::time::Duration::from_millis(
                                        bar_remaining_ms.max(1),
                                    )),
                                    move |el, t| {
                                        let frac = (start_frac * (1.0 - t)).clamp(0.0, 1.0);
                                        el.child(render_toast_countdown_canvas(
                                            frac,
                                            track_color,
                                            fill_color,
                                            card_bg,
                                        ))
                                    },
                                )
                                .into_any_element()
                        };
                    card.child(bar_el)
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .border_b_1()
                        .border_color(p.foreground.opacity(0.06))
                        .pb(px(6.0))
                        .pr(px(28.0))
                        .text_xs()
                        .font_semibold()
                        .text_color(accent)
                        .child(lucide_icon(icon_name, px(16.0), accent))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .truncate()
                                .child(crate::components::flag_text(&title)),
                        ),
                )
                .child(
                    div()
                        .id(("toast-close", tid as usize))
                        .absolute()
                        .top(px(10.0))
                        .right(px(10.0))
                        .size(px(24.0))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover({
                            let hover_bg = super::ghost_hover_bg(&p);
                            move |s| s.bg(hover_bg)
                        })
                        .on_click(move |_, _, cx| {
                            entity_close.update(cx, |s, cx| s.dismiss_toast(tid, cx));
                        })
                        .child(lucide_icon("x", px(14.0), p.muted_foreground)),
                )
                .when(
                    !long || !toast.details_expanded || details.as_ref() != Some(&message),
                    |card| {
                        card.child(
                            div()
                                .text_xs()
                                .font_medium()
                                .line_height(px(19.5))
                                .text_color(p.foreground)
                                .when(long, |el| el.line_clamp(2).overflow_hidden())
                                .child(crate::components::flag_text_wrap(&message)),
                        )
                    },
                )
                .when(toast.details_expanded, |card| {
                    if let Some(ref det) = details {
                        let est_lines = det
                            .lines()
                            .map(|l| (l.chars().count() / 42).max(1))
                            .sum::<usize>()
                            .max(1);
                        let content = div()
                            .w_full()
                            .min_w(px(0.0))
                            .overflow_x_hidden()
                            .p(px(8.0))
                            .rounded(px(8.0))
                            .bg(super::tonal_well_bg(&p))
                            .text_size(px(11.0))
                            .line_height(px(17.875))
                            .font_family(crate::theme::mono_font(cx))
                            .text_color(p.foreground)
                            .child(crate::components::flag_text_wrap(det));
                        let det_box = maybe_scroll_box(
                            ("toast-details-wrap", tid as usize),
                            ("toast-details", tid as usize),
                            est_lines > 7,
                            px(160.0),
                            content,
                        );
                        card.child(super::animate_enter(
                            ("toast-det-in", tid as usize),
                            -2.0,
                            120,
                            div().w_full().child(det_box),
                        ))
                    } else {
                        card
                    }
                })
                .when(
                    details.is_some() || admin_btn.is_some() || show_copy,
                    |card| {
                        let copy_payload = match &details {
                            Some(det) if det != &message => format!("{}\n\n{}", message, det),
                            _ => message.clone(),
                        };
                        card.child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap(px(8.0))
                                .when(details.is_some(), |row| {
                                    row.child(
                                        div()
                                            .id(("toast-toggle-details", tid as usize))
                                            .flex()
                                            .items_center()
                                            .gap(px(4.0))
                                            .text_size(px(11.0))
                                            .font_semibold()
                                            .text_color(if toast.details_expanded {
                                                p.muted_foreground
                                            } else {
                                                p.primary
                                            })
                                            .cursor_pointer()
                                            .hover(move |s| s.text_color(p.foreground))
                                            .on_click(move |_, _, cx| {
                                                entity_details.update(cx, |s, cx| {
                                                    s.toggle_toast_details(tid, cx)
                                                });
                                            })
                                            .child(details_label)
                                            .child(lucide_icon(
                                                if toast.details_expanded {
                                                    "chevron-up"
                                                } else {
                                                    "chevron-down"
                                                },
                                                px(12.0),
                                                if toast.details_expanded {
                                                    p.muted_foreground
                                                } else {
                                                    p.primary
                                                },
                                            )),
                                    )
                                })
                                .when(show_copy, |row| {
                                    let copy_key_c = toast_copy_key.clone();
                                    row.child(
                                        div()
                                            .id(("toast-copy", tid as usize))
                                            .flex()
                                            .items_center()
                                            .gap(px(4.0))
                                            .text_size(px(11.0))
                                            .font_medium()
                                            .text_color(if is_toast_copied {
                                                p.success
                                            } else {
                                                p.muted_foreground
                                            })
                                            .cursor_pointer()
                                            .hover(move |s| s.text_color(p.foreground))
                                            .on_click(move |_, _, cx| {
                                                let copied_msg = cx.t("logs", "copied");
                                                copy_with_feedback(
                                                    &entity_copy,
                                                    copy_key_c.clone(),
                                                    copy_payload.clone(),
                                                    copied_msg,
                                                    cx,
                                                );
                                            })
                                            .child(lucide_icon(
                                                if is_toast_copied { "check" } else { "copy" },
                                                px(11.0),
                                                if is_toast_copied {
                                                    p.success
                                                } else {
                                                    p.muted_foreground
                                                },
                                            ))
                                            .child(copy_label),
                                    )
                                })
                                .when_some(admin_btn, |row, btn| row.child(btn)),
                        )
                    },
                );
            if super::reduced_motion() || !window.is_window_active() {
                return card.into_any_element();
            }
            card.with_animation(
                ("toast-in", tid as usize),
                gpui::Animation::new(std::time::Duration::from_millis(280)),
                |el, t| {
                    let t = super::cubic_bezier(t, 0.16, 1.0, 0.3, 1.0);
                    el.opacity(0.88 + 0.12 * t).top(px(12.0 * (1.0 - t)))
                },
            )
            .into_any_element()
        }))
        .into_any_element()
}
