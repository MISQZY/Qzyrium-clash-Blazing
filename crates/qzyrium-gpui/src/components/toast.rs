use super::lucide_icon;
use crate::i18n::ActiveI18n;
use crate::state::{AppState, ToastKind};
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    App, Entity, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement,
    Styled, Window, div, prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt;
use gpui_component::scroll::ScrollableElement as _;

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
    let toasts = state_entity.read(cx).toasts.clone();

    div()
        .absolute()
        .bottom(px(16.0))
        .right(px(16.0))
        .flex()
        .flex_col()
        .gap(px(8.0))
        .w(px(384.0))
        .max_w(window.viewport_size().width - px(32.0))
        .children(toasts.into_iter().map(|toast| {
            let (accent, icon_name) = match toast.kind {
                ToastKind::Success => (p.success, "circle-check"),
                ToastKind::Warning => (p.warning, "triangle-alert"),
                ToastKind::Error => (p.destructive, "circle-alert"),
                ToastKind::Info => (p.primary, "info"),
            };
            let entity_close = state_entity.clone();
            let entity_details = state_entity.clone();
            let entity_admin = state_entity.clone();
            let entity_copy = state_entity.clone();
            let tid = toast.id;
            let details_label = if toast.details_expanded {
                cx.t("common", "hideDetails")
            } else {
                cx.t("common", "details")
            };
            let copy_label = cx.t("connections", "copy");
            let admin_label = cx.t("common", "restartAsAdministrator");
            let show_copy = matches!(toast.kind, ToastKind::Error | ToastKind::Warning);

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
                .occlude()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .p(px(14.0))
                .rounded(px(8.0))
                .bg(p.card)
                .border_1()
                .border_color(if matches!(toast.kind, ToastKind::Info) {
                    p.border
                } else {
                    accent.opacity(0.40)
                })
                .shadow_xl()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .border_b_1()
                        .border_color(p.border.opacity(0.4))
                        .pb(px(6.0))
                        .pr(px(28.0))
                        .text_xs()
                        .font_semibold()
                        .text_color(accent)
                        .child(lucide_icon(icon_name, px(16.0), accent))
                        .child(crate::components::flag_text(&title)),
                )
                .child(
                    div()
                        .id(("toast-close", tid as usize))
                        .absolute()
                        .top(px(10.0))
                        .right(px(10.0))
                        .p(px(4.0))
                        .rounded(px(6.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.muted.opacity(0.6)))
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
                                .child(crate::components::flag_text(&message)),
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
                            .p(px(8.0))
                            .rounded(px(6.0))
                            .bg(p.muted.opacity(0.4))
                            .border_1()
                            .border_color(p.border.opacity(0.5))
                            .text_size(px(11.0))
                            .line_height(px(17.875))
                            .font_family("Consolas")
                            .text_color(p.foreground)
                            .child(crate::components::flag_text(det));
                        if est_lines > 7 {
                            card.child(
                                div()
                                    .id(("toast-details-wrap", tid as usize))
                                    .w_full()
                                    .h(px(160.0))
                                    .occlude()
                                    .child(
                                        content
                                            .h(px(160.0))
                                            .pr(px(12.0))
                                            .overflow_y_scrollbar()
                                            .id(("toast-details", tid as usize)),
                                    ),
                            )
                        } else {
                            card.child(content)
                        }
                    } else {
                        card
                    }
                })
                .when(details.is_some() || toast.show_admin_restart || show_copy, |card| {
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
                                row.child(
                                    div()
                                        .id(("toast-copy", tid as usize))
                                        .flex()
                                        .items_center()
                                        .gap(px(4.0))
                                        .text_size(px(11.0))
                                        .font_medium()
                                        .text_color(p.muted_foreground)
                                        .cursor_pointer()
                                        .hover(move |s| s.text_color(p.foreground))
                                        .on_click(move |_, _, cx| {
                                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                                copy_payload.clone(),
                                            ));
                                            entity_copy.update(cx, |s, cx| {
                                                s.push_toast(cx.t("logs", "copied"), ToastKind::Info, cx);
                                            });
                                        })
                                        .child(lucide_icon("copy", px(11.0), p.muted_foreground))
                                        .child(copy_label),
                                )
                            })
                            .when(toast.show_admin_restart, |row| {
                                row.child(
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
                                        .on_click(move |_, _, cx| {
                                            entity_admin.update(cx, |s, cx| s.restart_as_admin(cx));
                                        })
                                        .child(admin_label),
                                )
                            }),
                    )
                });
            if super::reduced_motion() {
                return card.into_any_element();
            }
            use gpui::AnimationExt;
            card.with_animation(
                ("toast-in", tid as usize),
                gpui::Animation::new(std::time::Duration::from_millis(280)),
                |el, t| {
                    let t = super::cubic_bezier(t, 0.16, 1.0, 0.3, 1.0);
                    el.opacity(t).top(px(16.0 * (1.0 - t)))
                },
            )
            .into_any_element()
        }))
        .into_any_element()
}
