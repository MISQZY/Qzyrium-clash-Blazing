//! 2-tab ServiceCheckDialog (GeoCheck + Custom Endpoints).

use super::node_card::region_label;
use crate::components::dialog::{
    dialog_cancel_btn, dialog_card, dialog_close_btn, dialog_footer, dialog_header,
};
use crate::components::form::mode_card;
use crate::components::toolbar::segmented_tabs_full;
use crate::components::{
    BadgeTone, app_tooltip, badge_pill, copy_with_feedback, lucide_icon, modal_backdrop,
    reduced_motion, render_emoji_text, rotating_icon,
};
use crate::i18n::ActiveI18n;
use crate::state::{AppState, ServiceCheckTab};
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    App, Entity, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt;
use gpui_component::scroll::ScrollableElement as _;

pub(super) fn render_service_check_dialog(
    state_entity: Entity<AppState>,
    node: String,
    window: &Window,
    cx: &mut App,
) -> impl IntoElement {
    let p = cx.palette().clone();
    let s = state_entity.read(cx);
    let tab = s.proxies_ui.service_check_tab;
    let running = s.proxies_ui.service_check_running;
    let ip_info = s.proxies_ui.service_check_ip_info.clone();
    let results = s.proxies_ui.service_check_results.clone();
    let emoji_paths = s.emoji_paths.clone();

    let geocheck_lbl = cx.t("proxies", "geocheckTab");
    let custom_lbl = cx.t("proxies", "customEndpointsTab");
    let checking_lbl = cx.t("proxies", "testing");
    let close_lbl = cx.t("common", "close");

    let st_close = state_entity.clone();
    let st_tab_geo = state_entity.clone();
    let st_tab_custom = state_entity.clone();
    let node_geo = node.clone();
    let node_custom = node.clone();

    modal_backdrop(
        "service-check-backdrop",
        state_entity.read(cx).closing_dialog,
        dialog_card(&p, px(540.0), 14.0, px(20.0), px(14.0))
            .max_h_full()
            .child(dialog_header(
                div()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .child(
                        div()
                            .text_base()
                            .font_semibold()
                            .text_color(p.foreground)
                            .truncate()
                            .child(cx.t("proxies", "checkServices")),
                    )
                    .child(
                        div()
                            .min_w(px(0.0))
                            .text_xs()
                            .text_color(p.primary)
                            .overflow_hidden()
                            .child(render_emoji_text(&node, &emoji_paths, 13.0)),
                    ),
                dialog_close_btn(&p, "svc-check-close", move |cx| {
                    st_close.update(cx, |s, cx| {
                        s.close_active_modal(cx);
                    });
                }),
            ))
            // 2 Tabs: GeoCheck vs Custom Endpoints
            .child(segmented_tabs_full(
                &p,
                [
                    mode_card(
                        &p,
                        "svc-tab-geocheck",
                        None,
                        geocheck_lbl,
                        tab == ServiceCheckTab::GeoCheck,
                        true,
                        move |_, _, cx| {
                            st_tab_geo.update(cx, |s, cx| {
                                s.run_service_check(
                                    node_geo.clone(),
                                    ServiceCheckTab::GeoCheck,
                                    cx,
                                );
                            });
                        },
                    )
                    .flex_1()
                    .justify_center()
                    .py(px(6.0))
                    .into_any_element(),
                    mode_card(
                        &p,
                        "svc-tab-custom",
                        None,
                        custom_lbl,
                        tab == ServiceCheckTab::Custom,
                        true,
                        move |_, _, cx| {
                            st_tab_custom.update(cx, |s, cx| {
                                s.run_service_check(
                                    node_custom.clone(),
                                    ServiceCheckTab::Custom,
                                    cx,
                                );
                            });
                        },
                    )
                    .flex_1()
                    .justify_center()
                    .py(px(6.0))
                    .into_any_element(),
                ],
            ))
            // Exit IP Info Banner
            .when_some(ip_info, |el, info| {
                let ip_copy = info.ip.clone();
                let st_copy = state_entity.clone();
                let loc = [
                    region_label(info.country_code.as_deref()),
                    info.city.clone().unwrap_or_default(),
                    info.isp.clone().unwrap_or_default(),
                ]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");

                el.child(
                    div()
                        .px(px(12.0))
                        .py(px(9.0))
                        .rounded(px(12.0))
                        .bg(crate::components::tonal_well_bg(&p))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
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
                                        .font_family(crate::theme::mono_font(cx))
                                        .font_semibold()
                                        .text_color(p.foreground)
                                        .child(info.ip),
                                )
                                .child(
                                    div()
                                        .min_w(px(0.0))
                                        .overflow_hidden()
                                        .text_size(px(11.0))
                                        .text_color(p.muted_foreground)
                                        .child(render_emoji_text(&loc, &emoji_paths, 13.0)),
                                ),
                        )
                        .child({
                            let copy_hover = p.muted.opacity(0.8);
                            let copy_active = crate::theme::mix_hsla(p.muted, 0.85, p.background);
                            let ip_copied = state_entity.read(cx).is_copied("svc:copy-ip");
                            div()
                                .id("svc-copy-ip")
                                .flex_shrink_0()
                                .px(px(8.0))
                                .py(px(4.0))
                                .rounded(px(6.0))
                                .bg(p.muted)
                                .flex()
                                .items_center()
                                .gap(px(4.0))
                                .text_size(px(11.0))
                                .whitespace_nowrap()
                                .text_color(if ip_copied {
                                    p.success
                                } else {
                                    p.foreground
                                })
                                .cursor_pointer()
                                .hover(move |st| st.bg(copy_hover))
                                .active(move |st| st.bg(copy_active))
                                .on_click(move |_, _, cx| {
                                    let msg = cx.t("proxies", "ipCopied");
                                    copy_with_feedback(
                                        &st_copy,
                                        "svc:copy-ip",
                                        ip_copy.clone(),
                                        msg,
                                        cx,
                                    );
                                })
                                .child(lucide_icon(
                                    if ip_copied { "check" } else { "copy" },
                                    px(11.0),
                                    if ip_copied {
                                        p.success
                                    } else {
                                        p.muted_foreground
                                    },
                                ))
                                .child(cx.t("proxies", "copyIp"))
                        }),
                )
            })
            // Results list
            .child(
                div()
                    .id("svc-results-scroll")
                    .flex_1()
                    .min_w(px(0.0))
                    .min_h(px(0.0))
                    .pr(px(crate::components::SCROLLBAR_GUTTER))
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .overflow_y_scrollbar()
                    .when(running, |col| {
                        col.items_center()
                            .justify_center()
                            .py(px(36.0))
                            .when(!reduced_motion(), |row| {
                                row.child(rotating_icon(
                                    "checking",
                                    "loader-circle",
                                    px(14.0),
                                    p.muted_foreground,
                                    window.is_window_active(),
                                ))
                            })
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(p.muted_foreground)
                                    .child(checking_lbl),
                            )
                    })
                    .when(!running && results.is_empty(), |col| {
                        col.child(
                            div()
                                .py(px(28.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_xs()
                                .text_color(p.muted_foreground)
                                .child(cx.t("proxies", "serviceStatus_unknown")),
                        )
                    })
                    .when(!running && !results.is_empty(), |col| {
                        col.children(results.into_iter().enumerate().map(|(idx, res)| {
                            let badge_tone = match res.status.as_str() {
                                "available" => BadgeTone::Success,
                                "restricted" | "challenged" => BadgeTone::Warning,
                                _ => BadgeTone::Destructive,
                            };
                            let status_key = format!("serviceStatus_{}", res.status);
                            let status_lbl = cx.t("proxies", &status_key);
                            let detail_subtitle = [
                                region_label(res.region.as_deref()),
                                res.details.clone().unwrap_or_default(),
                            ]
                            .into_iter()
                            .filter(|s| !s.is_empty())
                            .collect::<Vec<_>>()
                            .join(" · ");
                            let delay_str = res.delay.map(|d| {
                                cx.t_args("proxies", "latency", &[("delay", &d.to_string())])
                            });

                            div()
                                .flex_shrink_0()
                                .w_full()
                                .overflow_hidden()
                                .px(px(12.0))
                                .py(px(9.0))
                                .rounded(px(12.0))
                                .bg(crate::components::tonal_well_bg(&p))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .overflow_hidden()
                                        .flex()
                                        .flex_col()
                                        .gap(px(3.0))
                                        .child(
                                            div()
                                                .w_full()
                                                .min_w(px(0.0))
                                                .truncate()
                                                .text_xs()
                                                .font_semibold()
                                                .text_color(p.foreground)
                                                .child(render_emoji_text(
                                                    &res.name,
                                                    &emoji_paths,
                                                    13.0,
                                                )),
                                        )
                                        .when(!detail_subtitle.is_empty(), |col| {
                                            col.child(
                                                div()
                                                    .id(SharedString::from(format!(
                                                        "svc-detail-{idx}"
                                                    )))
                                                    .w_full()
                                                    .min_w(px(0.0))
                                                    .truncate()
                                                    .text_size(px(10.5))
                                                    .font_family(crate::theme::mono_font(cx))
                                                    .text_color(p.muted_foreground)
                                                    .tooltip(app_tooltip(
                                                        detail_subtitle.clone(),
                                                    ))
                                                    .child(render_emoji_text(
                                                        &detail_subtitle,
                                                        &emoji_paths,
                                                        12.0,
                                                    )),
                                            )
                                        }),
                                )
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .when_some(delay_str, |r, d| {
                                            r.child(
                                                div()
                                                    .text_size(px(10.5))
                                                    .font_family(crate::theme::mono_font(cx))
                                                    .text_color(p.muted_foreground)
                                                    .whitespace_nowrap()
                                                    .child(d),
                                            )
                                        })
                                        .child(
                                            badge_pill(&p, status_lbl, badge_tone, false)
                                                .px(px(8.0))
                                                .py(px(2.0))
                                                .rounded(px(5.0))
                                                .text_size(px(11.0))
                                                .font_medium(),
                                        ),
                                )
                        }))
                    }),
            )
            .child({
                let st_recheck = state_entity.clone();
                let node_recheck = node.clone();
                let recheck_lbl = cx.t("rules", "refresh");
                let recheck_btn = div()
                    .id("svc-recheck-btn")
                    .flex_shrink_0()
                    .whitespace_nowrap()
                    .px(px(12.0))
                    .py(px(7.0))
                    .rounded(px(10.0))
                    .bg(crate::components::tonal_control_bg(&p))
                    .text_xs()
                    .text_color(p.foreground)
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .when(running, |b| b.opacity(0.5))
                    .when(!running, |b| {
                        let hover_bg = crate::components::tonal_control_hover_bg(&p);
                        b.cursor_pointer()
                            .hover(move |st| st.bg(hover_bg))
                            .on_click(move |_, _, cx| {
                                st_recheck.update(cx, |s, cx| {
                                    s.run_service_check_opts(
                                        node_recheck.clone(),
                                        tab,
                                        true,
                                        cx,
                                    );
                                });
                            })
                    })
                    .child(lucide_icon("refresh-cw", px(13.0), p.muted_foreground))
                    .child(recheck_lbl);
                dialog_footer(
                    Some(recheck_btn.into_any_element()),
                    [dialog_cancel_btn(&p, "svc-done-btn", close_lbl, state_entity.clone())
                        .into_any_element()],
                )
            }),
    )
}
