//! Grouped process rows and flat connection rows rendering for the Connections page.

use super::ConnectionsPageView;
use crate::components::process_icon::process_icon;
use crate::components::{copy_with_toast, lucide_icon, render_emoji_text};
use crate::format::{format_bytes_locale, format_elapsed_since_rfc3339_locale};
use crate::i18n::ActiveI18n;
use crate::state::{AppState, QuickRuleTarget};
use crate::theme::QzyriumPalette;
use gpui::{
    AnimationExt as _, App, Entity, InteractiveElement, IntoElement, ParentElement, SharedString,
    SpringAnimation, SpringConfig, StatefulInteractiveElement, Styled, div,
    prelude::FluentBuilder as _, px, svg,
};
use gpui_component::StyledExt;
use qzyrium_core::ConnectionItem;
use std::collections::HashMap;
use std::path::PathBuf;

fn wrap_row_actions_spring(
    row_key: &str,
    is_hovered: bool,
    inner: gpui::Div,
) -> gpui::AnyElement {
    const ACTIONS_W: f32 = 52.0;
    const ACTIONS_ML: f32 = 8.0;
    let base = div()
        .flex_shrink_0()
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_start();
    if crate::components::reduced_motion() {
        return if is_hovered {
            base.w(px(ACTIONS_W))
                .ml(px(ACTIONS_ML))
                .child(inner.w(px(ACTIONS_W)).flex_shrink_0())
                .into_any_element()
        } else {
            base.w(px(0.0)).into_any_element()
        };
    }
    let target = if is_hovered { 1.0_f32 } else { 0.0_f32 };
    // Critically damped spring (~180ms settle, zero bounce, velocity-preserving on mid-flight hover changes).
    let spring = SpringAnimation::new(SpringConfig::new(500.0, 45.0, 1.0))
        .to(target)
        .with_epsilon(0.004);
    base.with_spring(
        SharedString::from(format!("conn-act-spring-{row_key}")),
        spring,
        move |el, value| {
            let t = value.clamp(0.0, 1.0);
            if t <= 0.002 {
                el.w(px(0.0)).ml(px(0.0)).opacity(0.0)
            } else {
                el.w(px(ACTIONS_W * t))
                    .ml(px(ACTIONS_ML * t))
                    .opacity(t)
                    .child(inner.w(px(ACTIONS_W)).flex_shrink_0())
            }
        },
    )
    .into_any_element()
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
    let p_h2 = p.clone();
    let p_h3 = p.clone();
    let sess_lbl = cx.t_plural("connections", "sessions", count);
    let row_key = format!("proc:{}", proc_name);
    let is_hovered = hovered_row == Some(row_key.as_str());
    let view_h = view.clone();
    let key_h = row_key.clone();
    let view_open = view.clone();

    let actions = div()
        .flex()
        .items_center()
        .gap(px(4.0))
        .child(
            div()
                .id(SharedString::from(format!("proc-qr-{}", p_qr)))
                .group("proc-qr-btn")
                .p(px(5.0))
                .rounded(px(6.0))
                .cursor_pointer()
                .hover({
                    let hover_bg = p_h2.primary.opacity(0.20);
                    move |st| st.bg(hover_bg)
                })
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    st_qr.update(cx, |s, cx| {
                        s.connections_ui.quick_rule_target = Some(QuickRuleTarget {
                            host: String::new(),
                            process: p_qr.clone(),
                            process_path: pp_qr.clone(),
                            dest_ip: String::new(),
                        });
                        cx.notify();
                    });
                })
                .child(
                    svg()
                        .path("icons/circle-plus.svg")
                        .size(px(14.0))
                        .flex_shrink_0()
                        .text_color(p_c.muted_foreground)
                        .group_hover("proc-qr-btn", move |st| st.text_color(p_h2.primary)),
                ),
        )
        .child(
            div()
                .id(SharedString::from(format!("proc-close-{}", p_cl)))
                .group("proc-close-btn")
                .p(px(5.0))
                .rounded(px(6.0))
                .cursor_pointer()
                .hover({
                    let hover_bg = p_h3.destructive.opacity(0.20);
                    move |st| st.bg(hover_bg)
                })
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    st_cl.update(cx, |s, cx| {
                        s.close_process_connections(p_cl.clone(), cx);
                    });
                })
                .child(
                    svg()
                        .path("icons/x.svg")
                        .size(px(14.0))
                        .flex_shrink_0()
                        .text_color(p_c.muted_foreground)
                        .group_hover("proc-close-btn", move |st| {
                            st.text_color(p_h3.destructive)
                        }),
                ),
        );

    div()
        .id(("proc-group-wrap", idx))
        .w_full()
        .h(px(68.0))
        .pb(px(8.0))
        .child(
            div()
                .id(SharedString::from(format!("proc-group-{}", proc_name)))
                .w_full()
                .h_full()
                .px(px(14.0))
                .rounded(px(11.0))
                .bg(p_c.card)
                .border_1()
                .border_color(p_c.border)
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .cursor_pointer()
                .hover(move |st| {
                    st.bg(crate::theme::mix_hsla(p_h.muted, 0.42, p_h.card))
                        .border_color(p_h.primary.opacity(0.5))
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
                        .child(process_icon(proc_path, proc_name, 28., p_c.muted_foreground))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .overflow_hidden()
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .truncate()
                                                .text_sm()
                                                .font_semibold()
                                                .text_color(p_c.foreground)
                                                .child(proc_name.to_string()),
                                        )
                                        .child(
                                            div()
                                                .flex_shrink_0()
                                                .whitespace_nowrap()
                                                .text_size(px(11.0))
                                                .text_color(p_c.muted_foreground)
                                                .child(sess_lbl),
                                        ),
                                )
                                .when(!proc_path.is_empty(), |c| {
                                    c.child(
                                        div()
                                            .truncate()
                                            .text_size(px(10.5))
                                            .font_family("Consolas")
                                            .text_color(p_c.muted_foreground)
                                            .child(proc_path.to_string()),
                                    )
                                }),
                        ),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .items_end()
                                .text_size(px(11.0))
                                .font_family("Consolas")
                                .child(
                                    div()
                                        .text_color(p_c.foreground)
                                        .child(format!("↓ {}", format_bytes_locale(dl, cx.locale()))),
                                )
                                .child(
                                    div()
                                        .text_color(p_c.muted_foreground)
                                        .child(format!("↑ {}", format_bytes_locale(ul, cx.locale()))),
                                ),
                        )
                        .child(wrap_row_actions_spring(&row_key, is_hovered, actions))
                        .child(
                            div()
                                .ml(px(8.0))
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .child(lucide_icon("chevron-right", px(14.0), p_c.muted_foreground)),
                        ),
                ),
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
    cx: &App,
) -> gpui::Stateful<gpui::Div> {
    let p_c = p.clone();
    let p_h = p.clone();
    let p_h2 = p.clone();
    let p_h3 = p.clone();
    let is_udp = conn.network.eq_ignore_ascii_case("udp");
    let net_color = if is_udp { p_c.warning } else { p_c.info };
    let host_disp = if !conn.destination_port.is_empty() {
        format!("{}:{}", conn.display_host(), conn.destination_port)
    } else {
        conn.display_host().to_string()
    };
    let chain_str = conn
        .chains
        .iter()
        .rev()
        .cloned()
        .collect::<Vec<_>>()
        .join(" → ");
    let elapsed = format_elapsed_since_rfc3339_locale(&conn.start, cx.locale());

    let cid_det = conn.id.clone();
    let cid_close = conn.id.clone();
    let host_copy = host_disp.clone();
    let qt = QuickRuleTarget {
        host: if !conn.host.is_empty() {
            conn.host.clone()
        } else {
            conn.sniff_host.clone()
        },
        process: conn.process.clone(),
        process_path: conn.process_path.clone(),
        dest_ip: conn.destination_ip.clone(),
    };
    let st_det = state.clone();
    let st_copy = state.clone();
    let st_qr = state.clone();
    let st_close = state.clone();
    let row_key = format!("conn:{}", conn.id);
    let is_hovered = hovered_row == Some(row_key.as_str());
    let view_h = view.clone();
    let key_h = row_key.clone();

    let actions = div()
        .flex()
        .items_center()
        .gap(px(4.0))
        .child(
            div()
                .id(SharedString::from(format!("conn-qr-{}", conn.id)))
                .group("conn-qr-btn")
                .p(px(5.0))
                .rounded(px(5.0))
                .cursor_pointer()
                .hover({
                    let hover_bg = p_h2.primary.opacity(0.20);
                    move |st| st.bg(hover_bg)
                })
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    st_qr.update(cx, |s, cx| {
                        s.connections_ui.quick_rule_target = Some(qt.clone());
                        cx.notify();
                    });
                })
                .child(
                    svg()
                        .path("icons/circle-plus.svg")
                        .size(px(14.0))
                        .flex_shrink_0()
                        .text_color(p_c.muted_foreground)
                        .group_hover("conn-qr-btn", move |st| st.text_color(p_h2.primary)),
                ),
        )
        .child(
            div()
                .id(SharedString::from(format!("conn-close-{}", cid_close)))
                .group("conn-close-btn")
                .p(px(5.0))
                .rounded(px(5.0))
                .cursor_pointer()
                .hover({
                    let hover_bg = p_h3.destructive.opacity(0.20);
                    move |st| st.bg(hover_bg)
                })
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    st_close.update(cx, |s, cx| {
                        s.close_connection(cid_close.clone(), cx);
                    });
                })
                .child(
                    svg()
                        .path("icons/x.svg")
                        .size(px(14.0))
                        .flex_shrink_0()
                        .text_color(p_c.muted_foreground)
                        .group_hover("conn-close-btn", move |st| {
                            st.text_color(p_h3.destructive)
                        }),
                ),
        );

    div()
        .id(("conn-row-wrap", idx))
        .w_full()
        .h(px(64.0))
        .pb(px(6.0))
        .child(
            div()
                .id(SharedString::from(format!("conn-row-{}", conn.id)))
                .w_full()
                .h_full()
                .px(px(14.0))
                .rounded(px(10.0))
                .bg(p_c.card)
                .border_1()
                .border_color(p_c.border)
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .cursor_pointer()
                .hover(move |st| {
                    st.bg(crate::theme::mix_hsla(p_h.muted, 0.42, p_h.card))
                        .border_color(p_h.primary.opacity(0.5))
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
                            s.connections_ui.selected_id = Some(cid_det.clone());
                            s.connections_ui.selected_snapshot = Some(conn_snap.clone());
                            cx.notify();
                        });
                    }
                })
                .child(process_icon(
                    &conn.process_path,
                    conn.display_process(),
                    22.,
                    p_c.muted_foreground,
                ))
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
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .px(px(5.0))
                                        .py(px(1.0))
                                        .rounded(px(4.0))
                                        .bg(net_color.opacity(0.14))
                                        .text_size(px(10.0))
                                        .font_family("Consolas")
                                        .font_semibold()
                                        .text_color(net_color)
                                        .child(conn.network.to_ascii_uppercase()),
                                )
                                .child(
                                    div()
                                        .id(SharedString::from(format!("copy-host-{}", conn.id)))
                                        .min_w(px(0.0))
                                        .truncate()
                                        .text_xs()
                                        .font_family("Consolas")
                                        .font_medium()
                                        .text_color(p_c.foreground)
                                        .on_click(move |_, _, cx| {
                                            cx.stop_propagation();
                                            let copied_lbl = cx.t("connections", "copied");
                                            copy_with_toast(
                                                &st_copy,
                                                host_copy.clone(),
                                                copied_lbl,
                                                cx,
                                            );
                                        })
                                        .child(crate::components::flag_text(&host_disp)),
                                ),
                        )
                        .child(
                            div()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .text_size(px(11.0))
                                .text_color(p_c.muted_foreground)
                                .child(conn.display_process().to_string())
                                .when(!conn.rule.is_empty(), |r| {
                                    r.child(format!("· {}", conn.rule))
                                })
                                .when(!chain_str.is_empty(), |r| {
                                    r.child(
                                        div().text_color(p_c.primary).child(render_emoji_text(
                                            &chain_str,
                                            emoji_paths,
                                            12.0,
                                        )),
                                    )
                                })
                                .when(!elapsed.is_empty(), |r| {
                                    r.child(
                                        div()
                                            .font_family("Consolas")
                                            .child(format!("· {}", elapsed)),
                                    )
                                }),
                        ),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .items_end()
                                .text_size(px(11.0))
                                .font_family("Consolas")
                                .child(
                                    div().text_color(p_c.foreground).child(format!(
                                        "↓ {}",
                                        format_bytes_locale(conn.download, cx.locale())
                                    )),
                                )
                                .child(
                                    div().text_color(p_c.muted_foreground).child(format!(
                                        "↑ {}",
                                        format_bytes_locale(conn.upload, cx.locale())
                                    )),
                                ),
                        )
                        .child(wrap_row_actions_spring(&row_key, is_hovered, actions))
                        .child(
                            div()
                                .ml(px(8.0))
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .child(lucide_icon("chevron-right", px(14.0), p_c.muted_foreground)),
                        ),
                ),
        )
}
