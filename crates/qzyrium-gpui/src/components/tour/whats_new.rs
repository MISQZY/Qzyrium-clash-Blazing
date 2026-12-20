//! GitHub-backed WhatsNewDialog and floating SmartClipboardBanner.

use crate::components::dialog::{
    DialogBtnTone, dialog_action_btn, dialog_card, dialog_close_btn, dialog_footer, dialog_header,
};
use crate::components::{app_tooltip, lucide_icon, modal_backdrop};
use crate::i18n::ActiveI18n;
use crate::state::AppState;
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    App, Entity, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement,
    Styled, Window, div, prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt;
use gpui_component::scroll::ScrollableElement as _;

/// Real GitHub-backed WhatsNewDialog matching `WhatsNewDialog.tsx`.
pub fn render_whats_new_dialog(
    state_entity: Entity<AppState>,
    window: &mut Window,
    cx: &mut App,
) -> gpui::AnyElement {
    if !state_entity.read(cx).whats_new_open {
        return div().into_any_element();
    }
    let p = cx.palette().clone();
    let s = state_entity.read(cx);
    let loading = s.whats_new_loading;
    let releases = &s.whats_new_releases;
    let st_close = state_entity.clone();
    let st_ok = state_entity.clone();

    let title = cx.t("app", "whatsNewTitle");
    let loading_lbl = cx.t("app", "whatsNewLoading");
    let empty_lbl = cx.t("app", "whatsNewEmpty");
    let close_lbl = cx.t("common", "close");
    let current_ver = state_entity.read(cx).services.app_version.clone();
    let has_releases = !releases.is_empty();

    modal_backdrop(
        "whats-new-backdrop",
        state_entity.read(cx).closing_dialog,
        dialog_card(&p, px(540.0), 14.0, px(22.0), px(14.0))
            .id("whats-new-modal")
            .max_h((window.viewport_size().height - px(32.0)).min(px(580.0)))
            .child(dialog_header(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(lucide_icon("sparkles", px(18.0), p.primary))
                    .child(
                        div()
                            .text_base()
                            .font_semibold()
                            .text_color(p.foreground)
                            .child(title),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .px(px(8.0))
                            .py(px(2.0))
                            .rounded(px(6.0))
                            .bg(p.primary.opacity(0.14))
                            .text_size(px(11.0))
                            .font_medium()
                            .text_color(p.primary)
                            .child(format!("v{}", current_ver)),
                    ),
                dialog_close_btn(&p, "whats-new-x", move |cx| {
                    st_close.update(cx, |s, cx| {
                        s.close_active_modal(cx);
                    });
                }),
            ))
            .child(
                div()
                    .id("whats-new-scroll")
                    .w_full()
                    .min_h(px(160.0))
                    .max_h(px(400.0))
                    .pr(px(crate::components::SCROLLBAR_GUTTER))
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .overflow_y_scrollbar()
                    .when(loading, |col| {
                        col.items_center()
                            .justify_center()
                            .py(px(40.0))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(p.muted_foreground)
                                    .child(loading_lbl),
                            )
                    })
                    .when(!loading && has_releases, |col| {
                        col.children(releases.iter().map(|rel| {
                            let heading = match &rel.previous_version {
                                Some(from) => cx.t_args("app", "whatsNewDescription", &[
                                    ("from", from.as_str()), ("to", rel.version.as_str()),
                                ]),
                                None => format!("v{}", rel.version),
                            };
                            div()
                                .flex_shrink_0()
                                .w_full()
                                .flex()
                                .flex_col()
                                .gap(px(8.0))
                                .text_size(px(13.0))
                                .text_color(p.muted_foreground)
                                .child(div().font_semibold().text_color(p.foreground).child(heading))
                                .when(rel.notes.is_empty(), |el| el.child(empty_lbl.clone()))
                                .children(rel.notes.iter().map(|note| {
                                    div()
                                        .flex()
                                        .flex_shrink_0()
                                        .gap(px(8.0))
                                        .child(div().text_color(p.primary).child("\u{2022}"))
                                        .child(div().flex_1().min_w(px(0.)).whitespace_normal().child(note.clone()))
                                }))
                        }))
                    })
                    .when(!loading && !has_releases, |col| {
                        col.items_center()
                            .justify_center()
                            .py(px(36.0))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(p.muted_foreground)
                                    .child(empty_lbl),
                            )
                    }),
            )
            .child(dialog_footer(
                None,
                [dialog_action_btn(
                    &p,
                    "whats-new-ok",
                    close_lbl,
                    DialogBtnTone::Primary,
                    move |_, _, cx| {
                        st_ok.update(cx, |s, cx| {
                            s.close_active_modal(cx);
                        });
                    },
                )
                .px(px(18.0))
                .py(px(8.0))
                .into_any_element()],
            )),
    )
    .into_any_element()
}

/// Floating top-right SmartClipboardBanner matching `SmartClipboardBanner.tsx`.
pub fn render_smart_clipboard_banner(
    state_entity: Entity<AppState>,
    _window: &mut Window,
    cx: &mut App,
) -> gpui::AnyElement {
    let Some(url) = state_entity.read(cx).clipboard_url.clone() else {
        return div().into_any_element();
    };
    let p = cx.palette().clone();
    let st_import = state_entity.clone();
    let st_dismiss = state_entity.clone();

    div()
        .id("smart-clipboard-banner")
        .when_some(Some(url), |el, url| {
            let short = if url.chars().count() > 48 {
                format!("{}...", url.chars().take(45).collect::<String>())
            } else {
                url.clone()
            };
            let title_lbl = cx.t("profiles", "subscriptionDetected");
            let import_lbl = cx.t("profiles", "importSubscription");

            el.absolute()
                .top(px(52.0))
                .right(px(20.0))
                .w(px(360.0))
                .px(px(14.0))
                .py(px(11.0))
                .rounded(px(10.0))
                .bg(p.popover)
                .border_1()
                .border_color(p.primary.opacity(0.45))
                .shadow_lg()
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(lucide_icon("sparkles", px(16.0), p.primary))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_xs()
                                .font_semibold()
                                .text_color(p.foreground)
                                .child(title_lbl),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .font_family(crate::theme::mono_font(cx))
                                .text_color(p.muted_foreground)
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .child(short),
                        ),
                )
                .child(
                    div()
                        .id("clipboard-import-btn")
                        .flex_shrink_0()
                        .px(px(10.0))
                        .py(px(5.0))
                        .rounded(px(6.0))
                        .bg(p.primary)
                        .text_size(px(11.0))
                        .font_medium()
                        .whitespace_nowrap()
                        .text_color(p.primary_foreground)
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            st_import.update(cx, |s, cx| s.import_from_clipboard_banner(cx));
                        })
                        .child(import_lbl),
                )
                .child(
                    div()
                        .id("clipboard-dismiss-btn")
                        .flex_shrink_0()
                        .p(px(4.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .tooltip(app_tooltip(cx.t("profiles", "dismiss")))
                        .hover(move |s| s.bg(p.muted))
                        .on_click(move |_, _, cx| {
                            st_dismiss.update(cx, |s, cx| s.dismiss_clipboard(cx));
                        })
                        .child(lucide_icon("x", px(14.0), p.muted_foreground)),
                )
        })
        .into_any_element()
}
