//! Grouped process rows and flat connection rows rendering for the Connections page.

use super::traffic_value::{render_traffic_value, TrafficDirection, TrafficPulse};
use super::ConnectionsPageView;
use crate::components::process_icon::process_icon;
use crate::components::{
    app_tooltip, badge_pill, badge_pill_el, copy_with_feedback, hover_reveal_spring, lucide_icon,
    proxy_target_colors, render_emoji_text, BadgeTone,
};
use crate::format::format_elapsed_since_rfc3339_locale;
use crate::i18n::ActiveI18n;
use crate::state::{AppState, QuickRuleTarget};
use crate::theme::QzyriumPalette;
use gpui::{
    div, prelude::FluentBuilder as _, px, svg, App, Div, Entity, InteractiveElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled,
};
use gpui_component::StyledExt;
use qzyrium_core::ConnectionItem;
use std::collections::HashMap;
use std::path::PathBuf;

fn wrap_row_actions_spring(row_key: &str, is_hovered: bool, inner: gpui::Div) -> gpui::AnyElement {
    hover_reveal_spring(
        SharedString::from(format!("conn-act-spring-{row_key}")),
        52.0,
        8.0,
        is_hovered,
        inner,
    )
}

fn process_icon_slot(
    proc_path: &str,
    proc_name: &str,
    slot_px: f32,
    icon_px: f32,
    p: &QzyriumPalette,
) -> Div {
    div()
        .size(px(slot_px))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .child(process_icon(
            proc_path,
            proc_name,
            icon_px,
            p.muted_foreground,
        ))
}

#[allow(clippy::too_many_arguments)]
fn row_hover_actions(
    p: &QzyriumPalette,
    qr_id: SharedString,
    qr_group: &'static str,
    qr_tip: String,
    close_id: SharedString,
    close_group: &'static str,
    close_tip: String,
    on_quick_rule: impl Fn(&mut App) + 'static,
    on_close: impl Fn(&mut App) + 'static,
) -> Div {
    let qr_hover_bg = p.primary.opacity(0.16);
    let qr_hover_fg = p.primary;
    let close_hover_bg = p.destructive.opacity(0.16);
    let close_hover_fg = p.destructive;
    div()
        .flex()
        .items_center()
        .gap(px(4.0))
        .child(
            div()
                .id(qr_id)
                .group(qr_group)
                .p(px(5.0))
                .rounded_full()
                .cursor_pointer()
                .tooltip(app_tooltip(qr_tip))
                .hover(move |st| st.bg(qr_hover_bg))
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    on_quick_rule(cx);
                })
                .child(
                    svg()
                        .path("icons/circle-plus.svg")
                        .size(px(14.0))
                        .flex_shrink_0()
                        .text_color(p.muted_foreground)
                        .group_hover(qr_group, move |st| st.text_color(qr_hover_fg)),
                ),
        )
        .child(
            div()
                .id(close_id)
                .group(close_group)
                .p(px(5.0))
                .rounded_full()
                .cursor_pointer()
                .tooltip(app_tooltip(close_tip))
                .hover(move |st| st.bg(close_hover_bg))
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    on_close(cx);
                })
                .child(
                    svg()
                        .path("icons/x.svg")
                        .size(px(14.0))
                        .flex_shrink_0()
                        .text_color(p.muted_foreground)
                        .group_hover(close_group, move |st| st.text_color(close_hover_fg)),
                ),
        )
}

#[allow(clippy::too_many_arguments)]
fn row_traffic_tail(
    p: &QzyriumPalette,
    dl: u64,
    ul: u64,
    traffic_key_prefix: &str,
    dl_pulse: Option<TrafficPulse>,
    ul_pulse: Option<TrafficPulse>,
    animate_pulse: bool,
    elapsed: Option<&str>,
    row_key: &str,
    is_hovered: bool,
    actions: Div,
    locale: &str,
    mono: SharedString,
) -> Div {
    div()
        .flex_shrink_0()
        .flex()
        .items_center()
        .when_some(elapsed.filter(|s| !s.is_empty()), |tail, dur| {
            tail.child(
                div()
                    .min_w(px(52.0))
                    .mr(px(12.0))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(4.0))
                    .text_size(px(10.5))
                    .font_family(mono.clone())
                    .text_color(p.muted_foreground.opacity(0.85))
                    .child(dur.to_string()),
            )
        })
        .child(
            div()
                .min_w(px(78.0))
                .flex()
                .flex_col()
                .items_end()
                .gap(px(2.0))
                .child(render_traffic_value(
                    p,
                    &format!("{traffic_key_prefix}:dl"),
                    dl,
                    TrafficDirection::Download,
                    dl_pulse,
                    true,
                    px(11.0),
                    false,
                    animate_pulse,
                    locale,
                    mono.clone(),
                ))
                .child(render_traffic_value(
                    p,
                    &format!("{traffic_key_prefix}:ul"),
                    ul,
                    TrafficDirection::Upload,
                    ul_pulse,
                    true,
                    px(11.0),
                    false,
                    animate_pulse,
                    locale,
                    mono,
                )),
        )
        .child(wrap_row_actions_spring(row_key, is_hovered, actions))
        .child(
            div()
                .ml(px(8.0))
                .flex_shrink_0()
                .flex()
                .items_center()
                .child(lucide_icon(
                    "chevron-right",
                    px(14.0),
                    p.muted_foreground.opacity(0.7),
                )),
        )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_process_group_row(
    idx: usize,
    proc_name: &str,
    proc_path: &str,
    count: usize,
    dl: u64,
    ul: u64,
    p: &QzyriumPalette,
    state: &Entity<AppState>,
    view: &Entity<ConnectionsPageView>,
    hovered_row: Option<&str>,
    dl_pulse: Option<TrafficPulse>,
    ul_pulse: Option<TrafficPulse>,
    animate_pulse: bool,
    cx: &App,
) -> gpui::Stateful<gpui::Div> {
    let st_open = state.clone();
    let st_qr = state.clone();
    let st_cl = state.clone();
    let p_open = proc_name.to_string();
    let p_qr = proc_name.to_string();
    let pp_qr = proc_path.to_string();
    let p_cl = proc_name.to_string();
    let p_c = p.clone();
    let p_h = p.clone();
    let sess_lbl = cx.t_plural("connections", "sessions", count);
    let row_key = format!("proc:{}", proc_name);
    let is_hovered = hovered_row == Some(row_key.as_str());
    let view_h = view.clone();
    let key_h = row_key.clone();
    let view_open = view.clone();

    let actions = row_hover_actions(
        &p_c,
        SharedString::from(format!("proc-qr-{}", p_qr)),
        "proc-qr-btn",
        cx.t("connections", "quickRule"),
        SharedString::from(format!("proc-close-{}", p_cl)),
        "proc-close-btn",
        cx.t("connections", "closeProcessConnections"),
        move |cx| {
            st_qr.update(cx, |s, cx| {
                s.prepare_open_modal();
                s.connections_ui.quick_rule_target = Some(QuickRuleTarget {
                    host: String::new(),
                    process: p_qr.clone(),
                    process_path: pp_qr.clone(),
                    dest_ip: String::new(),
                });
                cx.notify();
            });
        },
        move |cx| {
            st_cl.update(cx, |s, cx| {
                s.close_process_connections(p_cl.clone(), cx);
            });
        },
    );

    div()
        .id(("proc-group-wrap", idx))
        .w_full()
        .h(px(74.0))
        .pb(px(8.0))
        .child(
            div()
                .id(SharedString::from(format!("proc-group-{}", proc_name)))
                .relative()
                .w_full()
                .h_full()
                .px(px(14.0))
                .rounded(px(14.0))
                .bg(p_c.card)
                .border_1()
                .border_color(crate::components::card_border_color(&p_c))
                .when(p_c.seasonal_effect.is_some(), |el| {
                    el.child(crate::components::seasonal::card_seasonal_overlay(
                        &p_c, 14.0, false,
                    ))
                })
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .cursor_pointer()
                .hover(move |st| {
                    st.bg(crate::theme::mix_hsla(p_h.primary, 0.06, p_h.card))
                        .border_color(p_h.primary.opacity(0.45))
                })
                .on_hover(move |hovered, _, cx| {
                    view_h.update(cx, |this, cx| {
                        this.set_row_hover(key_h.clone(), *hovered, cx);
                    });
                })
                .on_click(move |_, _, cx| {
                    view_open.update(cx, |this, _| {
                        this.clear_row_hover();
                    });
                    st_open.update(cx, |s, cx| {
                        s.connections_ui.selected_process = Some(p_open.clone());
                        cx.notify();
                    });
                })
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .overflow_hidden()
                        .flex()
                        .items_center()
                        .gap(px(12.0))
                        .child(process_icon_slot(proc_path, proc_name, 38.0, 28.0, &p_c))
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
                                        .min_w(px(0.0))
                                        .overflow_hidden()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .min_w(px(0.0))
                                                .truncate()
                                                .text_sm()
                                                .font_semibold()
                                                .text_color(p_c.foreground)
                                                .child(proc_name.to_string()),
                                        )
                                        .child(
                                            badge_pill(&p_c, sess_lbl, BadgeTone::Primary, false)
                                                .px(px(7.0))
                                                .py(px(1.5))
                                                .rounded(px(5.0))
                                                .text_size(px(10.5))
                                                .font_medium(),
                                        ),
                                )
                                .when(!proc_path.is_empty(), |c| {
                                    c.child(
                                        div()
                                            .min_w(px(0.0))
                                            .truncate()
                                            .text_size(px(10.5))
                                            .font_family(crate::theme::mono_font(cx))
                                            .text_color(p_c.muted_foreground.opacity(0.78))
                                            .child(proc_path.to_string()),
                                    )
                                }),
                        ),
                )
                .child(row_traffic_tail(
                    &p_c,
                    dl,
                    ul,
                    &format!("proc:{proc_name}"),
                    dl_pulse,
                    ul_pulse,
                    animate_pulse,
                    None,
                    &row_key,
                    is_hovered,
                    actions,
                    cx.locale(),
                    crate::theme::mono_font(cx),
                )),
        )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_flat_connection_row(
    idx: usize,
    conn: &ConnectionItem,
    p: &QzyriumPalette,
    state: &Entity<AppState>,
    view: &Entity<ConnectionsPageView>,
    hovered_row: Option<&str>,
    emoji_paths: &HashMap<String, PathBuf>,
    dl_pulse: Option<TrafficPulse>,
    ul_pulse: Option<TrafficPulse>,
    animate_pulse: bool,
    in_process_drilldown: bool,
    cx: &App,
) -> gpui::Stateful<gpui::Div> {
    let p_c = p.clone();
    let p_h = p.clone();
    let is_udp = conn.network.eq_ignore_ascii_case("udp");
    let net_color = if is_udp { p_c.warning } else { p_c.info };
    let host_disp = if !conn.destination_port.is_empty() {
        format!("{}:{}", conn.display_host(), conn.destination_port)
    } else {
        conn.display_host().to_string()
    };
    let chain_str = super::format_chain(&conn.chains);
    let final_target = conn
        .chains
        .first()
        .map(String::as_str)
        .unwrap_or(&chain_str);
    let elapsed = format_elapsed_since_rfc3339_locale(&conn.start, cx.locale());
    let mono = crate::theme::mono_font(cx);
    let host_hover_fg = p_c.primary;

    let cid_det = conn.id.clone();
    let cid_close = conn.id.clone();
    let host_copy = host_disp.clone();
    let host_tip = host_disp.clone();
    let qt = QuickRuleTarget::from_connection(conn);
    let st_det = state.clone();
    let st_copy = state.clone();
    let st_qr = state.clone();
    let st_close = state.clone();
    let row_key = format!("conn:{}", conn.id);
    let is_hovered = hovered_row == Some(row_key.as_str());
    let view_h = view.clone();
    let key_h = row_key.clone();

    let actions = row_hover_actions(
        &p_c,
        SharedString::from(format!("conn-qr-{}", conn.id)),
        "conn-qr-btn",
        cx.t("connections", "quickRule"),
        SharedString::from(format!("conn-close-{}", cid_close)),
        "conn-close-btn",
        cx.t("connections", "closeConnection"),
        move |cx| {
            st_qr.update(cx, |s, cx| {
                s.prepare_open_modal();
                s.connections_ui.quick_rule_target = Some(qt.clone());
                cx.notify();
            });
        },
        move |cx| {
            st_close.update(cx, |s, cx| {
                s.close_connection(cid_close.clone(), cx);
            });
        },
    );

    div()
        .id(("conn-row-wrap", idx))
        .w_full()
        .h(px(76.0))
        .pb(px(8.0))
        .child(
            div()
                .id(SharedString::from(format!("conn-row-{}", conn.id)))
                .relative()
                .w_full()
                .h_full()
                .px(px(14.0))
                .rounded(px(14.0))
                .bg(p_c.card)
                .border_1()
                .border_color(crate::components::card_border_color(&p_c))
                .when(p_c.seasonal_effect.is_some(), |el| {
                    el.child(crate::components::seasonal::card_seasonal_overlay(
                        &p_c, 14.0, false,
                    ))
                })
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .cursor_pointer()
                .hover(move |st| {
                    st.bg(crate::theme::mix_hsla(p_h.primary, 0.06, p_h.card))
                        .border_color(p_h.primary.opacity(0.45))
                })
                .on_hover(move |hovered, _, cx| {
                    view_h.update(cx, |this, cx| {
                        this.set_row_hover(key_h.clone(), *hovered, cx);
                    });
                })
                .on_click({
                    let conn_snap = conn.clone();
                    move |_, _, cx| {
                        st_det.update(cx, |s, cx| {
                            s.prepare_open_modal();
                            s.connections_ui.selected_id = Some(cid_det.clone());
                            s.connections_ui.selected_snapshot = Some(conn_snap.clone());
                            cx.notify();
                        });
                    }
                })
                .child(process_icon_slot(
                    &conn.process_path,
                    conn.display_process(),
                    36.0,
                    26.0,
                    &p_c,
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .overflow_hidden()
                        .flex()
                        .flex_col()
                        .gap(px(5.0))
                        // Top line: Process name (outside drilldown), Network, Type, Rule
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .min_w(px(0.0))
                                .overflow_hidden()
                                .when(!in_process_drilldown, |row| {
                                    row.child(
                                        div()
                                            .min_w(px(64.0))
                                            .max_w(px(360.0))
                                            .truncate()
                                            .text_xs()
                                            .font_semibold()
                                            .text_color(p_c.foreground)
                                            .child(conn.display_process().to_string()),
                                    )
                                })
                                .child(
                                    badge_pill(
                                        &p_c,
                                        conn.network.to_ascii_uppercase(),
                                        BadgeTone::Custom(net_color.opacity(0.14), net_color),
                                        true,
                                    )
                                    .font_family(mono.clone())
                                    .px(px(6.0))
                                    .py(px(1.0))
                                    .font_semibold(),
                                )
                                .when(!conn.conn_type.is_empty(), |row| {
                                    row.child(
                                        badge_pill(
                                            &p_c,
                                            conn.conn_type.to_ascii_uppercase(),
                                            BadgeTone::MutedSubtle,
                                            true,
                                        )
                                        .font_family(mono.clone())
                                        .px(px(5.0))
                                        .py(px(1.0)),
                                    )
                                })
                                .when(!conn.rule.is_empty(), |row| {
                                    row.child(
                                        badge_pill(
                                            &p_c,
                                            conn.rule.clone(),
                                            BadgeTone::Muted,
                                            false,
                                        )
                                        .flex_shrink_1()
                                        .min_w(px(0.0))
                                        .max_w(px(160.0))
                                        .overflow_hidden()
                                        .px(px(6.0))
                                        .py(px(1.0))
                                        .text_color(p_c.muted_foreground),
                                    )
                                })
                                .when(!chain_str.is_empty(), |row| {
                                    row.child(
                                        badge_pill_el(
                                            &p_c,
                                            render_emoji_text(&chain_str, emoji_paths, 11.5),
                                            proxy_target_colors(&p_c, final_target).into(),
                                            false,
                                        )
                                        .flex_shrink_1()
                                        .px(px(7.0))
                                        .py(px(2.0))
                                        .rounded(px(6.0))
                                        .text_size(px(10.5))
                                        .font_medium()
                                        .min_w(px(40.0))
                                        .max_w(px(420.0))
                                        .overflow_hidden(),
                                    )
                                }),
                        )
                        // Bottom line: Destination code-chip (click to copy)
                        .child({
                            let host_copy_key = format!("conn-host:{}", conn.id);
                            let host_copied = st_copy.read(cx).is_copied(&host_copy_key);
                            let host_copy_key_c = host_copy_key.clone();
                            div()
                                .w_full()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .min_w(px(0.0))
                                .overflow_hidden()
                                .child(
                                    div()
                                        .id(SharedString::from(format!("copy-host-{}", conn.id)))
                                        .group("conn-host")
                                        .max_w_full()
                                        .min_w(px(0.0))
                                        .overflow_hidden()
                                        .flex()
                                        .items_center()
                                        .gap(px(5.0))
                                        .cursor_pointer()
                                        .text_color(p_c.foreground)
                                        .hover(move |st| st.text_color(host_hover_fg))
                                        .tooltip(app_tooltip(host_tip))
                                        .on_click(move |_, _, cx| {
                                            cx.stop_propagation();
                                            let copied_lbl = cx.t("connections", "copied");
                                            copy_with_feedback(
                                                &st_copy,
                                                host_copy_key_c.clone(),
                                                host_copy.clone(),
                                                copied_lbl,
                                                cx,
                                            );
                                        })
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w(px(0.0))
                                                .truncate()
                                                .text_size(px(11.5))
                                                .font_family(mono.clone())
                                                .child(crate::components::flag_text(&host_disp)),
                                        )
                                        .child(
                                            div()
                                                .flex_shrink_0()
                                                .when(host_copied, |ic| ic.opacity(1.0))
                                                .when(!host_copied, |ic| {
                                                    ic.opacity(0.0).group_hover("conn-host", |st| {
                                                        st.opacity(0.8)
                                                    })
                                                })
                                                .child(lucide_icon(
                                                    if host_copied { "check" } else { "copy" },
                                                    px(11.0),
                                                    if host_copied {
                                                        p_c.success
                                                    } else {
                                                        p_c.muted_foreground
                                                    },
                                                )),
                                        ),
                                )
                        }),
                )
                .child(row_traffic_tail(
                    &p_c,
                    conn.download,
                    conn.upload,
                    &format!("conn:{}", conn.id),
                    dl_pulse,
                    ul_pulse,
                    animate_pulse,
                    Some(elapsed.as_str()),
                    &row_key,
                    is_hovered,
                    actions,
                    cx.locale(),
                    mono,
                )),
        )
}
