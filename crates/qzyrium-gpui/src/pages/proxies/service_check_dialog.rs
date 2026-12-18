//! 2-tab ServiceCheckDialog (GeoCheck + Custom Endpoints).

use super::node_card::region_label;
use crate::components::dialog::{dialog_card, dialog_close_btn};
use crate::components::{
    lucide_icon, modal_backdrop, reduced_motion, render_emoji_text, rotating_icon,
};
use crate::i18n::ActiveI18n;
use crate::state::{AppState, ServiceCheckTab};
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    App, Entity, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement,
    Styled, div, prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt;
use gpui_component::scroll::ScrollableElement as _;

pub(super) fn render_service_check_dialog(
    state_entity: Entity<AppState>,
    node: String,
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
            .max_h(px(600.0))
            .child(
                div()
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex()
                            .flex_col()
                            .gap(px(3.0))
                            .child(
                                div()
                                    .text_base()
                                    .font_semibold()
                                    .text_color(p.foreground)
                                    .child(render_emoji_text(
                                        &cx.t_args(
                                            "proxies",
                                            "checkNodeServices",
                                            &[("name", &node)],
                                        ),
                                        &emoji_paths,
                                        13.0,
                                    )),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(p.primary)
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .child(render_emoji_text(&node, &emoji_paths, 13.0)),
                            ),
                    )
                    .child(dialog_close_btn(&p, "svc-check-close", move |cx| {
                        st_close.update(cx, |s, cx| {
                            s.close_active_modal(cx);
                        });
                    })),
            )
            // 2 Tabs: GeoCheck vs Custom Endpoints
            .child(
                div()
                    .flex()
                    .gap(px(6.0))
                    .p(px(4.0))
                    .rounded(px(9.0))
                    .bg(p.background)
                    .border_1()
                    .border_color(p.border)
                    .child(
                        div()
                            .id("svc-tab-geocheck")
                            .flex_1()
                            .py(px(6.0))
                            .rounded(px(6.0))
                            .text_center()
                            .text_xs()
                            .font_medium()
                            .cursor_pointer()
                            .when(tab == ServiceCheckTab::GeoCheck, |b| {
                                b.bg(p.card).text_color(p.primary)
                            })
                            .when(tab != ServiceCheckTab::GeoCheck, |b| {
                                b.text_color(p.muted_foreground)
                            })
                            .on_click(move |_, _, cx| {
                                st_tab_geo.update(cx, |s, cx| {
                                    s.run_service_check(
                                        node_geo.clone(),
                                        ServiceCheckTab::GeoCheck,
                                        cx,
                                    );
                                });
                            })
                            .child(geocheck_lbl),
                    )
                    .child(
                        div()
                            .id("svc-tab-custom")
                            .flex_1()
                            .py(px(6.0))
                            .rounded(px(6.0))
                            .text_center()
                            .text_xs()
                            .font_medium()
                            .cursor_pointer()
                            .when(tab == ServiceCheckTab::Custom, |b| {
                                b.bg(p.card).text_color(p.primary)
                            })
                            .when(tab != ServiceCheckTab::Custom, |b| {
                                b.text_color(p.muted_foreground)
                            })
                            .on_click(move |_, _, cx| {
                                st_tab_custom.update(cx, |s, cx| {
                                    s.run_service_check(
                                        node_custom.clone(),
                                        ServiceCheckTab::Custom,
                                        cx,
                                    );
                                });
                            })
                            .child(custom_lbl),
                    ),
            )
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
                        .rounded(px(9.0))
                        .bg(p.background)
                        .border_1()
                        .border_color(p.border)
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
                                        .font_family("Consolas")
                                        .font_semibold()
                                        .text_color(p.foreground)
                                        .child(info.ip),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(p.muted_foreground)
                                        .child(render_emoji_text(&loc, &emoji_paths, 13.0)),
                                ),
                        )
                        .child(
                            div()
                                .id("svc-copy-ip")
                                .flex_shrink_0()
                                .px(px(8.0))
                                .py(px(4.0))
                                .rounded(px(6.0))
                                .bg(p.muted)
                                .text_size(px(11.0))
                                .whitespace_nowrap()
                                .text_color(p.foreground)
                                .cursor_pointer()
                                .on_click(move |_, _, cx| {
                                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                        ip_copy.clone(),
                                    ));
                                    st_copy.update(cx, |s, cx| {
                                        s.push_toast(
                                            cx.t("proxies", "ipCopied"),
                                            crate::state::ToastKind::Info,
                                            cx,
                                        );
                                    });
                                })
                                .child(cx.t("proxies", "copyIp")),
                        ),
                )
            })
            // Results list
            .child(
                div()
                    .id("svc-results-scroll")
                    .flex_1()
                    .min_h(px(160.0))
                    .max_h(px(340.0))
                    .pr(px(10.0))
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
                                ))
                            })
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(p.muted_foreground)
                                    .child(checking_lbl),
                            )
                    })
                    .children(results.into_iter().map(|res| {
                        let badge_color = match res.status.as_str() {
                            "available" => p.success,
                            "restricted" | "challenged" => p.warning,
                            _ => p.destructive,
                        };
                        let status_key = format!("serviceStatus_{}", res.status);
                        let status_lbl = cx.t("proxies", &status_key);
                        let detail_str = [
                            region_label(res.region.as_deref()),
                            res.details.clone().unwrap_or_default(),
                            res.delay
                                .map(|d| {
                                    cx.t_args("proxies", "latency", &[("delay", &d.to_string())])
                                })
                                .unwrap_or_default(),
                        ]
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(" · ");

                        div()
                            .px(px(12.0))
                            .py(px(9.0))
                            .rounded(px(8.0))
                            .bg(p.background)
                            .border_1()
                            .border_color(p.border)
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .text_xs()
                                    .font_medium()
                                    .text_color(p.foreground)
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .child(render_emoji_text(&res.name, &emoji_paths, 13.0)),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .when(!detail_str.is_empty(), |r| {
                                        r.child(
                                            div()
                                                .text_size(px(10.5))
                                                .font_family("Consolas")
                                                .text_color(p.muted_foreground)
                                                .child(render_emoji_text(
                                                    &detail_str,
                                                    &emoji_paths,
                                                    13.0,
                                                )),
                                        )
                                    })
                                    .child(
                                        div()
                                            .px(px(8.0))
                                            .py(px(2.0))
                                            .rounded(px(5.0))
                                            .bg(badge_color.opacity(0.15))
                                            .text_size(px(11.0))
                                            .font_medium()
                                            .text_color(badge_color)
                                            .child(status_lbl),
                                    ),
                            )
                    })),
            )
            .child({
                let st_recheck = state_entity.clone();
                let node_recheck = node.clone();
                let recheck_lbl = cx.t("rules", "refresh");
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .id("svc-recheck-btn")
                            .px(px(12.0))
                            .py(px(7.0))
                            .rounded(px(8.0))
                            .border_1()
                            .border_color(p.border)
                            .bg(p.background)
                            .text_xs()
                            .text_color(p.foreground)
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .when(running, |b| b.opacity(0.5))
                            .when(!running, |b| {
                                b.cursor_pointer()
                                    .hover(move |st| st.bg(p.muted))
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
                            .child(recheck_lbl),
                    )
                    .child(
                        div()
                            .id("svc-done-btn")
                            .px(px(14.0))
                            .py(px(7.0))
                            .rounded(px(8.0))
                            .bg(p.muted)
                            .text_xs()
                            .text_color(p.foreground)
                            .cursor_pointer()
                            .on_click(move |_, _, cx| {
                                state_entity.update(cx, |s, cx| {
                                    s.close_active_modal(cx);
                                });
                            })
                            .child(close_lbl),
                    )
            }),
    )
}
