//! Scoped ProvidersDialog (Proxy Providers / Rule Providers).

use crate::components::dialog::{dialog_card, dialog_close_btn, dialog_header, dialog_title_block};
use crate::components::{badge_pill, lucide_icon, modal_backdrop, BadgeTone};
use crate::i18n::ActiveI18n;
use crate::state::AppState;
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    div, prelude::FluentBuilder as _, px, App, Entity, InteractiveElement, IntoElement,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::StyledExt;

pub fn render_providers_dialog(
    state_entity: Entity<AppState>,
    _window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let p = cx.palette().clone();
    let s = state_entity.read(cx);
    let is_proxy = s.proxies_ui.providers_is_proxy;
    let list = s.proxies_ui.providers_list.clone();
    let is_loading = s.proxies_ui.providers_loading;
    let load_error = s.proxies_ui.providers_error.clone();
    let updating = s.proxies_ui.updating_providers.clone();

    let title = if is_proxy {
        cx.t("common", "proxyProviders")
    } else {
        cx.t("common", "ruleProviders")
    };
    let desc = if is_proxy {
        cx.t("common", "proxyProvidersDescription")
    } else {
        cx.t("common", "ruleProvidersDescription")
    };
    let refresh_lbl = cx.t("common", "providerRefresh");
    let update_lbl = cx.t("common", "providerUpdate");
    let no_prov_lbl = cx.t("common", "noProviders");
    let never_lbl = cx.t("common", "providerNeverUpdated");

    let st_close = state_entity.clone();
    let st_refresh = state_entity.clone();

    modal_backdrop(
        "providers-dialog-backdrop",
        state_entity.read(cx).closing_dialog,
        dialog_card(&p, px(580.0), 14.0, px(20.0), px(14.0))
            .max_h_full()
            .child(dialog_header(
                dialog_title_block(&p, format!("{} ({})", title, list.len()), Some(desc)),
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child({
                        let hover_bg = p.muted.opacity(0.8);
                        div()
                            .id("providers-refresh-btn")
                            .px(px(10.0))
                            .py(px(5.0))
                            .rounded(px(6.0))
                            .bg(p.muted)
                            .text_xs()
                            .whitespace_nowrap()
                            .text_color(p.foreground)
                            .when(is_loading, |b| b.opacity(0.5))
                            .when(!is_loading, |b| {
                                b.cursor_pointer().hover(move |st| st.bg(hover_bg))
                            })
                            .on_click(move |_, _, cx| {
                                if !is_loading {
                                    st_refresh.update(cx, |s, cx| s.fetch_providers(cx));
                                }
                            })
                            .child(refresh_lbl)
                    })
                    .child(dialog_close_btn(&p, "providers-close-btn", move |cx| {
                        st_close.update(cx, |s, cx| {
                            s.close_active_modal(cx);
                        });
                    })),
            ))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .min_h(px(0.0))
                    .pr(px(crate::components::SCROLLBAR_GUTTER))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .overflow_y_scrollbar()
                    .id(if is_proxy {
                        "providers-scroll-proxy"
                    } else {
                        "providers-scroll-rule"
                    })
                    .when(list.is_empty(), |col| {
                        let is_err = !is_loading && load_error.is_some();
                        let empty_msg = if is_loading {
                            cx.t("common", "loading")
                        } else if let Some(err) = load_error {
                            err
                        } else {
                            no_prov_lbl
                        };
                        col.items_center()
                            .justify_center()
                            .gap(px(8.0))
                            .py(px(36.0))
                            .when(is_err, |c| {
                                c.child(lucide_icon("circle-alert", px(20.0), p.destructive))
                            })
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(if is_err {
                                        p.destructive
                                    } else {
                                        p.muted_foreground
                                    })
                                    .child(empty_msg),
                            )
                    })
                    .children(list.into_iter().map(|item| {
                        let is_upd = updating.contains(&(item.is_proxy, item.name.clone()));
                        let is_http = item.vehicle_type.eq_ignore_ascii_case("HTTP");
                        let v_label = match item.vehicle_type.as_str() {
                            "HTTP" => cx.t("common", "providerVehicleHttp"),
                            "File" => cx.t("common", "providerVehicleFile"),
                            "Inline" => cx.t("common", "providerVehicleInline"),
                            _ => item.vehicle_type.clone(),
                        };
                        let updated_text = if item.updated_at.is_empty() {
                            never_lbl.clone()
                        } else {
                            item.updated_at
                                .split('.')
                                .next()
                                .unwrap_or(&item.updated_at)
                                .replace('T', " ")
                        };
                        let pname = item.name.clone();
                        let st_u = state_entity.clone();

                        div()
                            .flex_shrink_0()
                            .p(px(12.0))
                            .rounded(px(10.0))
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
                                    .gap(px(3.0))
                                    .child(
                                        div()
                                            .min_w(px(0.0))
                                            .flex()
                                            .items_center()
                                            .gap(px(6.0))
                                            .child(
                                                div()
                                                    .min_w(px(0.0))
                                                    .text_xs()
                                                    .font_semibold()
                                                    .text_color(p.foreground)
                                                    .truncate()
                                                    .child(crate::components::flag_text(
                                                        &item.name,
                                                    )),
                                            )
                                            .child(badge_pill(
                                                &p,
                                                v_label,
                                                BadgeTone::MutedSubtle,
                                                false,
                                            )),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.0))
                                            .text_color(p.muted_foreground)
                                            .child(format!("{} · {}", item.count, updated_text)),
                                    ),
                            )
                            .when(is_http, |row| {
                                row.child(
                                    div()
                                        .id(SharedString::from(format!(
                                            "upd-prov-{}",
                                            pname.clone()
                                        )))
                                        .flex_shrink_0()
                                        .px(px(10.0))
                                        .py(px(5.0))
                                        .rounded(px(6.0))
                                        .bg(p.primary)
                                        .text_xs()
                                        .font_medium()
                                        .whitespace_nowrap()
                                        .text_color(p.primary_foreground)
                                        .when(is_upd, |b| b.opacity(0.6).cursor_default())
                                        .when(!is_upd, |b| {
                                            b.cursor_pointer()
                                                .hover(move |s| s.bg(p.primary.opacity(0.9)))
                                                .active(move |s| s.bg(p.primary.opacity(0.8)))
                                                .on_click(move |_, _, cx| {
                                                    st_u.update(cx, |s, cx| {
                                                        s.update_provider(
                                                            pname.clone(),
                                                            item.is_proxy,
                                                            cx,
                                                        );
                                                    });
                                                })
                                        })
                                        .child(if is_upd {
                                            cx.t("common", "loading")
                                        } else {
                                            update_lbl.clone()
                                        }),
                                )
                            })
                    })),
            ),
    )
}
