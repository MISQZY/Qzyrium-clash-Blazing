//! GitHub-backed WhatsNewDialog and floating SmartClipboardBanner.

use crate::components::dialog::{
    dialog_action_btn, dialog_card, dialog_close_btn, dialog_footer, dialog_header, DialogBtnTone,
};
use crate::components::{app_tooltip, lucide_icon, root_modal_backdrop};
use crate::i18n::ActiveI18n;
use crate::state::AppState;
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    div, prelude::FluentBuilder as _, px, App, Entity, InteractiveElement, IntoElement,
    ParentElement, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::StyledExt;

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

    root_modal_backdrop(
        "whats-new-backdrop",
        state_entity.read(cx).closing_dialog,
        dialog_card(&p, px(540.0), 14.0, px(22.0), px(14.0))
            .id("whats-new-modal")
            .max_h((window.viewport_size().height - px(69.0)).min(px(580.0)))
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
                    .flex_1()
                    .min_h(px(0.0))
                    .w_full()
                    .max_h(px(400.0))
                    .pr(px(crate::components::SCROLLBAR_GUTTER))
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .overflow_y_scrollbar()
                    .when(loading, |col| {
                        col.items_center().justify_center().py(px(40.0)).child(
                            div()
                                .text_xs()
                                .text_color(p.muted_foreground)
                                .child(loading_lbl),
                        )
                    })
                    .when(!loading && has_releases, |col| {
                        col.children(releases.iter().map(|rel| {
                            let heading = match &rel.previous_version {
                                Some(from) => cx.t_args(
                                    "app",
                                    "whatsNewDescription",
                                    &[("from", from.as_str()), ("to", rel.version.as_str())],
                                ),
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
                                .child(
                                    div()
                                        .font_semibold()
                                        .text_color(p.foreground)
                                        .child(heading),
                                )
                                .when(rel.notes.is_empty(), |el| el.child(empty_lbl.clone()))
                                .children(rel.notes.iter().map(|note| {
                                    div()
                                        .flex()
                                        .flex_shrink_0()
                                        .gap(px(8.0))
                                        .child(div().text_color(p.primary).child("\u{2022}"))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w(px(0.))
                                                .whitespace_normal()
                                                .child(note.clone()),
                                        )
                                }))
                        }))
                    })
                    .when(!loading && !has_releases, |col| {
                        col.items_center().justify_center().py(px(36.0)).child(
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

/// Floating bottom-right SmartClipboardBanner matching `SmartClipboardBanner.tsx`.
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

    let url_key = url.clone();
    // Mask credentials, query tokens, and long path tokens when displaying clipboard URLs.
    let masked = mask_subscription_url_for_banner(&url);
    let short = if masked.chars().count() > 48 {
        format!("{}...", masked.chars().take(45).collect::<String>())
    } else {
        masked
    };
    let title_lbl = cx.t("profiles", "subscriptionDetected");
    let import_lbl = cx.t("profiles", "importSubscription");

    let banner = div()
        .id("smart-clipboard-banner")
        .absolute()
        .bottom(px(20.0))
        .right(px(20.0))
        .max_w(px(360.0))
        .occlude()
        .px(px(14.0))
        .py(px(11.0))
        .rounded(px(14.0))
        .bg(p.popover)
        .border_1()
        .border_color(p.primary.opacity(0.35))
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
                        .truncate()
                        .child(title_lbl),
                )
                .child(
                    div()
                        .text_size(px(10.5))
                        .font_family(crate::theme::mono_font(cx))
                        .text_color(p.muted_foreground)
                        .truncate()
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
                .hover(move |s| s.bg(p.primary.opacity(0.9)))
                .active(move |s| s.bg(p.primary.opacity(0.8)))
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
        );
    if crate::components::reduced_motion() {
        banner.into_any_element()
    } else {
        use gpui::AnimationExt as _;
        banner
            .with_animation(
                gpui::SharedString::from(format!("clipboard-banner-in-{}", url_key)),
                gpui::Animation::new(std::time::Duration::from_millis(150))
                    .with_easing(crate::components::ease_ui),
                |el, t| el.bottom(px(20.0 - 8.0 * (1.0 - t))),
            )
            .into_any_element()
    }
}

/// Mask userinfo, query parameters, fragments, and long path tokens in clipboard URLs
/// before rendering them in the floating SmartClipboardBanner.
fn mask_subscription_url_for_banner(raw: &str) -> String {
    let trimmed = raw.trim();
    let Some((scheme, rest)) = trimmed.split_once("://") else {
        return trimmed.to_string();
    };
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let host_only = authority
        .rsplit_once('@')
        .map(|(_, h)| h)
        .unwrap_or(authority);
    let tail = &rest[authority_end..];
    if tail.is_empty() || tail == "/" {
        format!("{scheme}://{host_only}")
    } else {
        let path_part = tail.split(['?', '#']).next().unwrap_or("");
        let has_query_or_frag = tail.contains('?') || tail.contains('#');
        let masked_path = if path_part.len() > 12 {
            let prefix: String = path_part.chars().take(8).collect();
            format!("{prefix}***")
        } else {
            path_part.to_string()
        };
        if has_query_or_frag {
            format!("{scheme}://{host_only}{masked_path}?***")
        } else {
            format!("{scheme}://{host_only}{masked_path}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::mask_subscription_url_for_banner;

    #[test]
    fn masks_subscription_tokens_userinfo_and_query_params() {
        let out = mask_subscription_url_for_banner(
            "https://user:pass@sub.example.com/sub/secret-token-123456789?token=xyz#frag",
        );
        assert!(out.starts_with("https://sub.example.com/"));
        assert!(!out.contains("user:pass"));
        assert!(!out.contains("123456789"));
        assert!(!out.contains("xyz"));
        assert!(!out.contains("frag"));
    }
}
