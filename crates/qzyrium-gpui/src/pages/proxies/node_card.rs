//! Proxy node card, delay badge, and region label helpers.

use super::ProxiesPageView;
use crate::components::{
    app_tooltip, hover_reveal_spring, lucide_icon, render_emoji_text, render_latency_spinner,
};
use crate::i18n::ActiveI18n;
use crate::state::{AppState, ServiceCheckTab};
use crate::theme::QzyriumPalette;
use gpui::{
    App, Entity, InteractiveElement, IntoElement, ObjectFit, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, StyledImage, div, img, prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt;
use std::collections::HashMap;

fn wrap_svc_check_spring(
    node_key: &str,
    is_hovered: bool,
    inner: gpui::Stateful<gpui::Div>,
) -> gpui::AnyElement {
    hover_reveal_spring(
        SharedString::from(format!("proxy-svc-spring-{node_key}")),
        26.0,
        4.0,
        is_hovered,
        inner,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_proxy_node_card(
    p: &QzyriumPalette,
    state_entity: Entity<AppState>,
    view: &Entity<ProxiesPageView>,
    hovered_node: Option<&str>,
    st_read: &AppState,
    copy_idx: usize,
    group_name: &str,
    active_node: &str,
    node_name: &str,
    running: bool,
    protocols_hidden: bool,
    timeout_lbl: &str,
    cx: &App,
    result_opacity: &HashMap<String, f32>,
    spin_phase: f32,
    border_pulse: f32,
) -> impl IntoElement {
    let is_selected = active_node == node_name;
    let is_pinned = st_read.proxies_ui.pinned_nodes.contains(node_name.trim());
    let node_meta = st_read.proxies_ui.nodes.get(node_name);
    let group_meta = st_read
        .proxies_ui
        .groups
        .iter()
        .find(|g| g.name == node_name);
    let node_type = node_meta
        .map(|n| n.node_type.clone())
        .or_else(|| group_meta.map(|g| g.group_type.clone()))
        .unwrap_or_default();
    let node_icon_path = node_meta
        .and_then(|n| n.icon.as_deref())
        .or_else(|| group_meta.and_then(|g| g.icon.as_deref()))
        .map(str::trim)
        .and_then(|u| st_read.profiles_ui.logo_paths.get(u).cloned());
    let is_builtin = qzyrium_core::is_builtin_outbound(node_name)
        || node_name.eq_ignore_ascii_case("REJECTDROP")
        || qzyrium_core::is_builtin_outbound(&node_type)
        || node_type.eq_ignore_ascii_case("rejectdrop");
    let is_nested_group = group_meta.is_some()
        || matches!(
            node_type.to_ascii_lowercase().as_str(),
            "selector"
                | "select"
                | "urltest"
                | "url-test"
                | "fallback"
                | "loadbalance"
                | "load-balance"
                | "relay"
        );
    let delay = st_read.proxies_ui.delays.get(node_name).copied();
    let is_testing = st_read.proxies_ui.testing_nodes.contains(node_name);

    let gname_sel = group_name.to_string();
    let nname_sel = node_name.to_string();
    let nname_ping = node_name.to_string();
    let nname_svc = node_name.to_string();
    let nname_pin = node_name.to_string();
    let st_sel = state_entity.clone();
    let st_ping = state_entity.clone();
    let st_pin = state_entity.clone();
    let st_svc = state_entity;
    let p_c = p.clone();
    let p_h = p.clone();

    let hover_key = format!("{group_name}:{node_name}");
    let node_key = format!("{copy_idx}:{group_name}:{node_name}");
    let is_hovered = hovered_node == Some(hover_key.as_str());
    let id = SharedString::from(format!("proxy-node-{}", node_key));
    let mono = crate::theme::mono_font(cx);
    let show_services = running && node_meta.is_some() && !is_builtin && !is_nested_group;
    let show_pin = !is_builtin;
    let view_h = view.clone();
    let key_h = hover_key;
    let has_node_icon = node_icon_path.is_some();
    div()
        .id(id)
        .w_full()
        .min_w(px(0.0))
        .h(px(56.0))
        .px(px(12.0))
        .rounded(px(12.0))
        .bg(if is_selected {
            crate::theme::mix_hsla(p_c.primary, 0.08, p_c.card)
        } else {
            p_c.card
        })
        .border_1()
        .border_color(if is_selected {
            p_c.primary.opacity(0.60)
        } else if is_pinned {
            p_c.primary.opacity(0.40)
        } else {
            crate::components::card_border_color(&p_c)
        })
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .cursor_pointer()
        .when(is_selected, |card| {
            let p_sel = p_h.clone();
            let p_sel_a = p_h.clone();
            card.hover(move |st| st.bg(crate::theme::mix_hsla(p_sel.primary, 0.14, p_sel.card)))
                .active(move |st| st.bg(crate::theme::mix_hsla(p_sel_a.primary, 0.19, p_sel_a.card)))
        })
        .when(!is_selected, |card| {
            let p_act = p_h.clone();
            card.hover(move |st| {
                st.bg(crate::theme::mix_hsla(p_h.primary, 0.06, p_h.card))
                    .border_color(if is_pinned {
                        p_h.primary.opacity(0.55)
                    } else {
                        p_h.border.opacity(0.8)
                    })
            })
            .active(move |st| {
                st.bg(crate::theme::mix_hsla(p_act.primary, 0.10, p_act.card))
            })
        })
        .when(show_services || show_pin, |card| {
            card.on_hover(move |hovered, _, cx| {
                view_h.update(cx, |this, cx| {
                    this.set_node_hover(key_h.clone(), *hovered, cx);
                });
            })
        })
        .on_click(move |_, _, cx| {
            st_sel.update(cx, |s, cx| {
                s.select_proxy(gname_sel.clone(), nname_sel.clone(), cx);
            });
        })
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .items_center()
                .gap(px(8.0))
                .when_some(node_icon_path, |r, ip| {
                    r.child(
                        img(ip)
                            .size(px(20.0))
                            .rounded(px(5.0))
                            .flex_shrink_0()
                            .object_fit(ObjectFit::Contain),
                    )
                })
                .when(!has_node_icon && is_selected, |r| {
                    r.child(
                        div()
                            .size(px(6.0))
                            .rounded_full()
                            .bg(p_c.primary)
                            .flex_shrink_0(),
                    )
                })
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .w_full()
                                .min_w(px(0.0))
                                .text_xs()
                                .when(is_selected, |el| el.font_semibold())
                                .when(!is_selected, |el| el.font_medium())
                                .text_color(if is_selected {
                                    p_c.primary
                                } else {
                                    p_c.foreground
                                })
                                .overflow_hidden()
                                .child(render_emoji_text(node_name, &st_read.emoji_paths, 14.0)),
                        )
                        .when(!protocols_hidden && !node_type.is_empty(), |col| {
                            col.child(
                                div()
                                    .text_size(px(10.5))
                                    .font_family(mono.clone())
                                    .text_color(p_c.muted_foreground.opacity(0.85))
                                    .child(node_type.to_uppercase()),
                            )
                        }),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .child(render_delay_badge(
                    &p_c,
                    node_key.clone(),
                    delay,
                    is_testing,
                    running,
                    timeout_lbl,
                    spin_phase,
                    border_pulse,
                    cx,
                    result_opacity.get(node_name).copied().unwrap_or(1.0),
                    move |cx| {
                        st_ping.update(cx, |s, cx| {
                            s.test_node_delay(nname_ping.clone(), cx);
                        });
                    },
                ))
                .when(show_services, |row| {
                    let p_sv = p_c.clone();
                    let svc_btn = div()
                        .id(SharedString::from(format!("svc-check-{}", node_key)))
                        .w(px(26.0))
                        .h(px(26.0))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .cursor_pointer()
                        .tooltip(app_tooltip(cx.t_args(
                            "proxies",
                            "checkNodeServices",
                            &[("name", node_name)],
                        )))
                        .hover(move |st| st.bg(crate::components::ghost_hover_bg(&p_sv)))
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            st_svc.update(cx, |s, cx| {
                                s.run_service_check(
                                    nname_svc.clone(),
                                    ServiceCheckTab::GeoCheck,
                                    cx,
                                );
                            });
                        })
                        .child(lucide_icon("globe", px(14.0), p_c.muted_foreground));
                    row.child(wrap_svc_check_spring(&node_key, is_hovered, svc_btn))
                })
                .when(show_pin, |row| {
                    let p_pin = p_c.clone();
                    let p_pin_h = p_c.clone();
                    let pin_color = if is_pinned {
                        p_c.primary
                    } else {
                        p_c.muted_foreground
                    };
                    let pin_tooltip = cx.t("proxies", if is_pinned { "unpinNode" } else { "pinNode" });
                    let pin_btn = div()
                        .id(SharedString::from(format!("pin-node-{}", node_key)))
                        .w(px(26.0))
                        .h(px(26.0))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .when(is_pinned, |b| b.bg(p_pin.primary.opacity(0.14)))
                        .cursor_pointer()
                        .tooltip(app_tooltip(pin_tooltip))
                        .hover(move |st| {
                            st.bg(if is_pinned {
                                p_pin_h.primary.opacity(0.22)
                            } else {
                                p_pin_h.muted.opacity(0.75)
                            })
                        })
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            st_pin.update(cx, |s, cx| {
                                s.toggle_pin_proxy(nname_pin.clone(), cx);
                            });
                        })
                        .child(lucide_icon("pin", px(14.0), pin_color));
                    if is_pinned {
                        row.child(div().ml(px(4.0)).flex_shrink_0().child(pin_btn))
                    } else {
                        row.child(hover_reveal_spring(
                            SharedString::from(format!("proxy-pin-spring-{node_key}")),
                            26.0,
                            4.0,
                            is_hovered,
                            pin_btn,
                        ))
                    }
                }),
        )
}

#[allow(clippy::too_many_arguments)]
fn render_delay_badge(
    p: &QzyriumPalette,
    id: String,
    delay: Option<i64>,
    testing: bool,
    running: bool,
    timeout_label: &str,
    spin_phase: f32,
    _border_pulse: f32,
    cx: &App,
    opacity: f32,
    on_click: impl Fn(&mut App) + 'static,
) -> gpui::AnyElement {
    let mono = crate::theme::mono_font(cx);
    if testing {
        return div()
            .id(SharedString::from(format!("delay-badge-{}", id)))
            .min_w(px(40.0))
            .h(px(22.0))
            .px(px(4.0))
            .flex()
            .items_center()
            .justify_center()
            .child(render_latency_spinner(p.primary, 12.0, spin_phase))
            .into_any_element();
    }

    let Some(d) = delay else {
        if !running {
            return div().into_any_element();
        }
        let hover_fg = p.foreground;
        return div()
            .id(SharedString::from(format!("delay-badge-{}", id)))
            .min_w(px(32.0))
            .h(px(22.0))
            .px(px(4.0))
            .flex()
            .items_center()
            .justify_end()
            .text_size(px(11.0))
            .font_family(mono)
            .font_medium()
            .text_color(p.muted_foreground.opacity(0.65))
            .cursor_pointer()
            .hover(move |st| st.text_color(hover_fg))
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                on_click(cx);
            })
            .child("—")
            .into_any_element();
    };

    let (text, color) = if d <= 0 {
        (timeout_label.to_string(), p.destructive)
    } else if d < 200 {
        (
            cx.t_args("proxies", "latency", &[("delay", &d.to_string())]),
            p.primary,
        )
    } else if d < 500 {
        (
            cx.t_args("proxies", "latency", &[("delay", &d.to_string())]),
            p.warning,
        )
    } else {
        (
            cx.t_args("proxies", "latency", &[("delay", &d.to_string())]),
            p.destructive,
        )
    };

    div()
        .id(SharedString::from(format!("delay-badge-{}", id)))
        .min_w(px(40.0))
        .h(px(22.0))
        .px(px(4.0))
        .flex()
        .items_center()
        .justify_end()
        .text_size(px(11.0))
        .font_family(mono)
        .font_medium()
        .whitespace_nowrap()
        .opacity(opacity)
        .text_color(color)
        .when(running, |el| {
            el.cursor_pointer().on_click(move |_, _, cx| {
                cx.stop_propagation();
                on_click(cx);
            })
        })
        .child(text)
        .into_any_element()
}

pub(super) fn region_label(region: Option<&str>) -> String {
    let code = region.unwrap_or_default().trim();
    match qzyrium_core::converter::country_flag(code) {
        Some(flag) if crate::assets::bundled_flag(&flag).is_some() => format!("{flag} {code}"),
        _ => code.to_owned(),
    }
}
