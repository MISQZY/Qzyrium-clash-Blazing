//! 5-section ConnectionDetailsDialog with copy actions.

use crate::components::dialog::{dialog_card, dialog_close_btn};
use crate::components::modal_backdrop;
use crate::components::process_icon::process_icon;
use crate::format::{format_bytes_locale, format_elapsed_since_rfc3339_locale};
use crate::i18n::ActiveI18n;
use crate::state::{AppState, QuickRuleTarget, ToastKind};
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    App, Entity, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, px,
};
use gpui_component::StyledExt;
use gpui_component::scroll::ScrollableElement as _;
use qzyrium_core::ConnectionItem;

pub(super) fn render_connection_details_dialog(
    state_entity: Entity<AppState>,
    conn: ConnectionItem,
    cx: &mut App,
) -> impl IntoElement {
    let p = cx.palette().clone();
    let st_close = state_entity.clone();
    let st_kill = state_entity.clone();
    let st_qr = state_entity.clone();
    let cid = conn.id.clone();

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

    let render_kv = |label: String, value: String, key_id: String| {
        let copy_val = value.clone();
        let st_cp = state_entity.clone();
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .py(px(4.0))
            .border_b_1()
            .border_color(p.border.opacity(0.4))
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(px(11.0))
                    .text_color(p.muted_foreground)
                    .child(label),
            )
            .child(
                div()
                    .id(SharedString::from(format!("kv-copy-{}", key_id)))
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(5.0))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_size(px(11.0))
                    .font_family("Consolas")
                    .text_color(p.foreground)
                    .cursor_pointer()
                    .hover(move |st| st.text_color(p.primary))
                    .on_click(move |_, _, cx| {
                        if !copy_val.is_empty() && copy_val != "-" {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy_val.clone()));
                            let copied_lbl = cx.t("connections", "copied");
                            st_cp.update(cx, |s, cx| s.push_toast(copied_lbl, ToastKind::Info, cx));
                        }
                    })
                    .child(crate::components::flag_text(if value.is_empty() { "-" } else { &value })),
            )
    };

    let render_section = |title: String, rows: Vec<(String, String, String)>| {
        div()
            .p(px(12.0))
            .rounded(px(10.0))
            .bg(p.background)
            .border_1()
            .border_color(p.border)
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                div()
                    .text_xs()
                    .font_semibold()
                    .text_color(p.primary)
                    .pb(px(4.0))
                    .child(title),
            )
            .children(rows.into_iter().map(|(l, v, id)| render_kv(l, v, id)))
    };

    modal_backdrop(
        "conn-details-backdrop",
        state_entity.read(cx).closing_dialog,
        dialog_card(&p, px(560.0), 14.0, px(20.0), px(12.0))
            .max_h(px(620.0))
            // Header
            .child(
                div()
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap(px(12.0))
                    .child(process_icon(
                        &conn.process_path,
                        conn.display_process(),
                        28.,
                        p.muted_foreground,
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_base()
                                    .font_semibold()
                                    .text_color(p.foreground)
                                    .child(cx.t("connections", "connectionDetails")),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_family("Consolas")
                                    .text_color(p.muted_foreground)
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .child(conn.display_host().to_string()),
                            ),
                    )
                    .child(dialog_close_btn(&p, "conn-det-x", move |cx| {
                        st_close.update(cx, |s, cx| {
                            s.close_active_modal(cx);
                        });
                    })),
            )
            // Download / Upload Summary Cards
            .child(
                div()
                    .flex()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex_1()
                            .p(px(10.0))
                            .rounded(px(9.0))
                            .bg(p.background)
                            .border_1()
                            .border_color(p.border)
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(p.muted_foreground)
                                    .child(cx.t("connections", "download")),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .font_family("Consolas")
                                    .font_semibold()
                                    .text_color(p.primary)
                                    .child(format_bytes_locale(conn.download, cx.locale())),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .p(px(10.0))
                            .rounded(px(9.0))
                            .bg(p.background)
                            .border_1()
                            .border_color(p.border)
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(p.muted_foreground)
                                    .child(cx.t("connections", "upload")),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .font_family("Consolas")
                                    .font_semibold()
                                    .text_color(p.info)
                                    .child(format_bytes_locale(conn.upload, cx.locale())),
                            ),
                    ),
            )
            // 5 Structured Sections
            .child(
                div()
                    .id("conn-det-scroll")
                    .flex_1()
                    .min_h(px(160.0))
                    .max_h(px(370.0))
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .overflow_y_scrollbar()
                    .child(render_section(
                        cx.t("connections", "destination"),
                        vec![
                            (cx.t("connections", "host"), conn.host.clone(), "host".into()),
                            (
                                cx.t("connections", "sniffHost"),
                                conn.sniff_host.clone(),
                                "sniff".into(),
                            ),
                            (
                                cx.t("connections", "destinationIP"),
                                conn.destination_ip.clone(),
                                "dip".into(),
                            ),
                            (
                                cx.t("connections", "destinationPort"),
                                conn.destination_port.clone(),
                                "dport".into(),
                            ),
                            (
                                cx.t("connections", "remoteDestination"),
                                conn.remote_destination.clone(),
                                "rdest".into(),
                            ),
                            ("ASN".into(), conn.destination_ip_asn.clone(), "asn".into()),
                            (
                                "GeoIP".into(),
                                conn.destination_geoip.join(", "),
                                "geo".into(),
                            ),
                        ],
                    ))
                    .child(render_section(
                        cx.t("connections", "source"),
                        vec![
                            (
                                cx.t("connections", "sourceIP"),
                                conn.source_ip.clone(),
                                "sip".into(),
                            ),
                            (
                                cx.t("connections", "sourcePort"),
                                conn.source_port.clone(),
                                "sport".into(),
                            ),
                            (
                                cx.t("connections", "inboundName"),
                                conn.inbound_name.clone(),
                                "iname".into(),
                            ),
                            (
                                cx.t("connections", "inboundIP"),
                                conn.inbound_ip.clone(),
                                "iip".into(),
                            ),
                            (
                                cx.t("connections", "inboundPort"),
                                conn.inbound_port.clone(),
                                "iport".into(),
                            ),
                        ],
                    ))
                    .child(render_section(
                        cx.t("connections", "networkApp"),
                        vec![
                            (
                                cx.t("connections", "processName"),
                                conn.process.clone(),
                                "pname".into(),
                            ),
                            (
                                cx.t("connections", "processPath"),
                                conn.process_path.clone(),
                                "ppath".into(),
                            ),
                        ],
                    ))
                    .child(render_section(
                        cx.t("connections", "route"),
                        vec![
                            (cx.t("connections", "rule"), conn.rule.clone(), "rule".into()),
                            (
                                cx.t("connections", "rulePayload"),
                                conn.rule_payload.clone(),
                                "rpay".into(),
                            ),
                            (
                                cx.t("connections", "chains"),
                                conn.chains.join(" <- "),
                                "chains".into(),
                            ),
                            (
                                cx.t("connections", "network"),
                                conn.network.clone(),
                                "net".into(),
                            ),
                            (
                                cx.t("connections", "type"),
                                conn.conn_type.clone(),
                                "ctype".into(),
                            ),
                        ],
                    ))
                    .child(render_section(
                        cx.t("connections", "metadata"),
                        vec![
                            (
                                cx.t("connections", "connectionId"),
                                conn.id.clone(),
                                "cid".into(),
                            ),
                            (
                                cx.t("connections", "dnsMode"),
                                conn.dns_mode.clone(),
                                "dnsm".into(),
                            ),
                            (
                                cx.t("connections", "startTime"),
                                conn.start.clone(),
                                "start".into(),
                            ),
                            (
                                cx.t("connections", "duration"),
                                format_elapsed_since_rfc3339_locale(&conn.start, cx.locale()),
                                "dur".into(),
                            ),
                        ],
                    )),
            )
            // Footer Actions: Close Connection + Create Rule
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .pt(px(6.0))
                    .child(
                        div()
                            .id("conn-det-close-conn")
                            .flex_shrink_0()
                            .px(px(12.0))
                            .py(px(7.0))
                            .rounded(px(8.0))
                            .bg(p.destructive.opacity(0.15))
                            .text_xs()
                            .font_medium()
                            .whitespace_nowrap()
                            .text_color(p.destructive)
                            .cursor_pointer()
                            .on_click(move |_, _, cx| {
                                st_kill.update(cx, |s, cx| s.close_connection(cid.clone(), cx));
                            })
                            .child(cx.t("connections", "closeConnection")),
                    )
                    .child(
                        div()
                            .id("conn-det-create-rule")
                            .px(px(14.0))
                            .py(px(7.0))
                            .rounded(px(8.0))
                            .bg(p.primary)
                            .text_xs()
                            .font_medium()
                            .text_color(p.primary_foreground)
                            .cursor_pointer()
                            .on_click(move |_, _, cx| {
                                st_qr.update(cx, |s, cx| {
                                    s.connections_ui.selected_id = None;
                                    s.connections_ui.quick_rule_target = Some(qt.clone());
                                    cx.notify();
                                });
                            })
                            .child(cx.t("connections", "createRule")),
                    ),
            ),
    )
}
