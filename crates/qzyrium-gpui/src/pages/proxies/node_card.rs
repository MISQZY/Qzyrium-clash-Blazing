//! Proxy node card, delay badge, and region label helpers.

use super::ProxiesPageView;
use crate::components::{app_tooltip, lucide_icon, render_emoji_text, render_latency_spinner};
use crate::i18n::ActiveI18n;
use crate::state::{AppState, ServiceCheckTab};
use crate::theme::QzyriumPalette;
use gpui::{
    div, img, prelude::FluentBuilder as _, px, App, Entity, InteractiveElement, IntoElement,
    ObjectFit, ParentElement, SharedString, StatefulInteractiveElement, Styled, StyledImage,
};
use gpui_component::StyledExt;
use std::collections::HashMap;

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
                | "smart"
        );
    let parent_group = st_read
        .proxies_ui
        .groups
        .iter()
        .find(|g| g.name == group_name);
    let is_selectable =
        parent_group.is_some_and(|g| qzyrium_core::is_manually_selectable_group(&g.group_type));
    let is_fixed_node = parent_group.is_some_and(|g| {
        qzyrium_core::is_manual_override_group(&g.group_type)
            && g.fixed.as_deref() == Some(node_name)
    });
    let delay = st_read.proxies_ui.delays.get(node_name).copied();
    let is_testing = st_read.proxies_ui.testing_nodes.contains(node_name);

    let gname_sel = group_name.to_string();
    let nname_sel = node_name.to_string();
    let nname_ping = node_name.to_string();
    let nname_svc = node_name.to_string();
    let nname_pin = node_name.to_string();
    let st_sel = state_entity.clone();
    let st_unfix = state_entity.clone();
    let st_ping = state_entity.clone();
    let st_pin = state_entity.clone();
    let st_svc = state_entity;
    let p_c = p.clone();
    let accent = if is_fixed_node {
        p_c.warning
    } else {
        p_c.primary
    };
    let selected_bg = crate::theme::mix_hsla(accent, 0.08, p_c.card);
    let selected_hover_bg = crate::theme::mix_hsla(accent, 0.12, p_c.card);
    let selected_active_bg = crate::theme::mix_hsla(accent, 0.16, p_c.card);
    let unselected_hover_bg = crate::components::tonal_well_bg(&p_c);
    let unselected_active_bg = crate::components::tonal_control_bg(&p_c);
    let overlay_bg = if is_selected || is_fixed_node {
        selected_hover_bg
    } else {
        unselected_hover_bg
    };
    let ghost_hover = crate::components::ghost_hover_bg(&p_c);

    let hover_key = format!("{group_name}:{node_name}");
    let node_key = format!("{copy_idx}:{group_name}:{node_name}");
    let is_hovered = hovered_node == Some(hover_key.as_str());
    let id = SharedString::from(format!("proxy-node-{}", node_key));
    let mono = crate::theme::mono_font(cx);
    let show_services = running && node_meta.is_some() && !is_builtin && !is_nested_group;
    let show_pin = !is_builtin;
    let view_h = view.clone();
    let key_h = hover_key;
    div()
        .id(id)
        .relative()
        .w_full()
        .min_w(px(0.0))
        .h(px(56.0))
        .overflow_hidden()
        .px(px(12.0))
        .rounded(px(12.0))
        .bg(if is_selected || is_fixed_node {
            selected_bg
        } else {
            p_c.card
        })
        .border_1()
        .border_color(if is_fixed_node {
            p_c.warning.opacity(0.60)
        } else if is_selected {
            p_c.primary.opacity(0.55)
        } else if is_pinned {
            p_c.primary.opacity(0.35)
        } else {
            crate::components::card_border_color(&p_c)
        })
        .when(p_c.seasonal_effect.is_some(), |card| {
            card.child(crate::components::seasonal::card_seasonal_overlay(
                &p_c, 12.0, true,
            ))
        })
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .when(is_selectable, |card| {
            card.cursor_pointer()
                .when(is_selected || is_fixed_node, |card| {
                    card.hover(move |st| st.bg(selected_hover_bg))
                        .active(move |st| st.bg(selected_active_bg))
                })
                .when(!is_selected && !is_fixed_node, |card| {
                    card.hover(move |st| st.bg(unselected_hover_bg))
                        .active(move |st| st.bg(unselected_active_bg))
                })
                .on_click(move |_, _, cx| {
                    st_sel.update(cx, |s, cx| {
                        s.select_proxy(gname_sel.clone(), nname_sel.clone(), cx);
                    });
                })
        })
        .when(show_services || show_pin, |card| {
            card.on_hover(move |hovered, _, cx| {
                view_h.update(cx, |this, cx| {
                    this.set_node_hover(key_h.clone(), *hovered, cx);
                });
            })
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
                                .when(is_selected || is_fixed_node, |el| el.font_semibold())
                                .when(!is_selected && !is_fixed_node, |el| el.font_medium())
                                .text_color(if is_fixed_node {
                                    p_c.warning
                                } else if is_selected {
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
                                    .min_w(px(0.0))
                                    .truncate()
                                    .text_size(px(10.5))
                                    .font_family(mono.clone())
                                    .text_color(p_c.muted_foreground.opacity(0.85))
                                    .child(node_type.to_uppercase()),
                            )
                        }),
                ),
        )
        .child({
            let show_hover_overlay = is_hovered && (show_services || (show_pin && !is_pinned));
            let pin_color = if is_pinned {
                p_c.primary
            } else {
                p_c.muted_foreground
            };
            let pin_hover_bg = if is_pinned {
                p_c.primary.opacity(0.22)
            } else {
                ghost_hover
            };
            let pin_tooltip = cx.t("proxies", if is_pinned { "unpinNode" } else { "pinNode" });
            let svc_tooltip = cx.t_args("proxies", "checkNodeServices", &[("name", node_name)]);
            let build_pin_btn = |st_pin: Entity<AppState>, nname_pin: String| {
                div()
                    .id(SharedString::from(format!("pin-node-{}", node_key)))
                    .w(px(24.0))
                    .h(px(24.0))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .when(is_pinned, |b| b.bg(p_c.primary.opacity(0.14)))
                    .cursor_pointer()
                    .tooltip(app_tooltip(pin_tooltip.clone()))
                    .hover(move |st| st.bg(pin_hover_bg))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        st_pin.update(cx, |s, cx| {
                            s.toggle_pin_proxy(nname_pin.clone(), cx);
                        });
                    })
                    .child(lucide_icon("pin", px(13.0), pin_color))
            };

            div()
                .relative()
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(px(4.0))
                .when(is_fixed_node, |row| {
                    let gname_unfix = group_name.to_string();
                    let unfix_tooltip = cx.t("proxies", "resetToAutoTooltip");
                    let unfix_hover_bg = p_c.warning.opacity(0.22);
                    row.child(
                        div()
                            .id(SharedString::from(format!("unfix-node-{}", node_key)))
                            .w(px(24.0))
                            .h(px(24.0))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .bg(p_c.warning.opacity(0.14))
                            .cursor_pointer()
                            .tooltip(app_tooltip(unfix_tooltip))
                            .hover(move |st| st.bg(unfix_hover_bg))
                            .on_click(move |_, _, cx| {
                                cx.stop_propagation();
                                st_unfix.update(cx, |s, cx| {
                                    s.clear_fixed_proxy(gname_unfix.clone(), cx);
                                });
                            })
                            .child(lucide_icon("rotate-ccw", px(12.5), p_c.warning)),
                    )
                })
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
                .when(show_pin && is_pinned, |row| {
                    row.child(build_pin_btn(st_pin.clone(), nname_pin.clone()))
                })
                .when(show_hover_overlay, |row| {
                    let pill = div()
                        .h(px(28.0))
                        .px(px(3.0))
                        .rounded_full()
                        .bg(overlay_bg)
                        .flex()
                        .items_center()
                        .gap(px(2.0))
                        .when(show_services, |el| {
                            el.child(
                                div()
                                    .id(SharedString::from(format!("svc-check-{}", node_key)))
                                    .w(px(24.0))
                                    .h(px(24.0))
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded_full()
                                    .cursor_pointer()
                                    .tooltip(app_tooltip(svc_tooltip))
                                    .hover(move |st| st.bg(ghost_hover))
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
                                    .child(lucide_icon("globe", px(13.0), p_c.muted_foreground)),
                            )
                        })
                        .when(show_pin && !is_pinned, |el| {
                            el.child(build_pin_btn(st_pin, nname_pin))
                        });
                    row.child(
                        div()
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .right(gpui::relative(1.0))
                            .mr(px(4.0))
                            .flex()
                            .items_center()
                            .child(pill),
                    )
                })
        })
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
    const DELAY_BADGE_MIN_W: f32 = 48.0;
    let mono = crate::theme::mono_font(cx);
    if testing {
        return div()
            .id(SharedString::from(format!("delay-badge-{}", id)))
            .min_w(px(DELAY_BADGE_MIN_W))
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
            .min_w(px(DELAY_BADGE_MIN_W))
            .h(px(22.0))
            .px(px(4.0))
            .flex()
            .items_center()
            .justify_center()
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
            p.success,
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
        .min_w(px(DELAY_BADGE_MIN_W))
        .h(px(22.0))
        .px(px(4.0))
        .flex()
        .items_center()
        .justify_center()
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
