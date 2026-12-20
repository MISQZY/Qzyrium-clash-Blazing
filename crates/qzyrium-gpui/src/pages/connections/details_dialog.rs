//! 5-section ConnectionDetailsDialog with copy actions.

use super::traffic_value::{TrafficDirection, TrafficPulse, render_traffic_value};
use crate::components::dialog::{
    DialogBtnTone, dialog_action_btn, dialog_card, dialog_close_btn, dialog_footer, dialog_header,
};
use crate::components::process_icon::process_icon;
use crate::components::{BadgeTone, badge_pill, copy_with_toast, lucide_icon, modal_backdrop};
use crate::format::format_elapsed_since_rfc3339_locale;
use crate::i18n::ActiveI18n;
use crate::state::{AppState, QuickRuleTarget};
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    App, Entity, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt;
use gpui_component::scroll::ScrollableElement as _;
use qzyrium_core::ConnectionItem;

#[allow(clippy::too_many_arguments)]
pub(super) fn render_connection_details_dialog(
    state_entity: Entity<AppState>,
    conn: ConnectionItem,
    dl_pulse: Option<TrafficPulse>,
    ul_pulse: Option<TrafficPulse>,
    animate_pulse: bool,
    window: &Window,
    cx: &mut App,
) -> impl IntoElement {
    let p = cx.palette().clone();
    let st_close = state_entity.clone();
    let st_kill = state_entity.clone();
    let st_qr = state_entity.clone();
    let cid = conn.id.clone();

    let qt = QuickRuleTarget::from_connection(&conn);
    let is_udp = conn.network.eq_ignore_ascii_case("udp");
    let net_color = if is_udp { p.warning } else { p.info };

    let mono = crate::theme::mono_font(cx);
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
                    .font_family(mono.clone())
                    .text_color(p.foreground)
                    .cursor_pointer()
                    .hover(move |st| st.text_color(p.primary))
                    .on_click(move |_, _, cx| {
                        if !copy_val.is_empty() && copy_val != "-" {
                            let copied_lbl = cx.t("connections", "copied");
                            copy_with_toast(&st_cp, copy_val.clone(), copied_lbl, cx);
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
            .max_h((window.viewport_size().height - px(32.0)).min(px(620.0)))
            // Header
            .child(dialog_header(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .child(
                        div()
                            .size(px(38.0))
                            .rounded(px(9.0))
                            .flex_shrink_0()
                            .bg(crate::theme::mix_hsla(p.muted, 0.55, p.background))
                            .border_1()
                            .border_color(p.border.opacity(0.65))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(process_icon(
                                &conn.process_path,
                                conn.display_process(),
                                24.,
                                p.muted_foreground,
                            )),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .text_base()
                                    .font_semibold()
                                    .text_color(p.foreground)
                                    .child(cx.t("connections", "connectionDetails")),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .min_w(px(0.0))
                                    .overflow_hidden()
                                    .child(
                                        badge_pill(
                                            &p,
                                            conn.network.to_ascii_uppercase(),
                                            BadgeTone::Custom(net_color.opacity(0.14), net_color),
                                            true,
                                        )
                                        .px(px(6.0))
                                        .py(px(1.0))
                                        .border_1()
                                        .border_color(net_color.opacity(0.28))
                                        .font_semibold(),
                                    )
                                    .when(!conn.conn_type.is_empty(), |row| {
                                        row.child(
                                            badge_pill(
                                                &p,
                                                conn.conn_type.to_ascii_uppercase(),
                                                BadgeTone::MutedSubtle,
                                                true,
                                            )
                                            .px(px(5.0))
                                            .py(px(1.0))
                                            .border_1()
                                            .border_color(p.border.opacity(0.7)),
                                        )
                                    })
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w(px(0.0))
                                            .truncate()
                                            .text_xs()
                                            .font_family(mono.clone())
                                            .text_color(p.muted_foreground)
                                            .child(conn.display_host().to_string()),
                                    ),
                            ),
                    ),
                dialog_close_btn(&p, "conn-det-x", move |cx| {
                    st_close.update(cx, |s, cx| s.close_active_modal(cx));
                }),
            ))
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
                            .gap(px(4.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(4.0))
                                    .text_size(px(10.5))
                                    .text_color(p.muted_foreground)
                                    .child(lucide_icon("arrow-down", px(12.0), p.muted_foreground))
                                    .child(cx.t("connections", "download")),
                            )
                            .child(render_traffic_value(
                                &p,
                                &format!("detail:{}:dl", conn.id),
                                conn.download,
                                TrafficDirection::Download,
                                dl_pulse,
                                false,
                                px(14.0),
                                true,
                                animate_pulse,
                                cx.locale(),
                                mono.clone(),
                            )),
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
                            .gap(px(4.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(4.0))
                                    .text_size(px(10.5))
                                    .text_color(p.muted_foreground)
                                    .child(lucide_icon("arrow-up", px(12.0), p.muted_foreground))
                                    .child(cx.t("connections", "upload")),
                            )
                            .child(render_traffic_value(
                                &p,
                                &format!("detail:{}:ul", conn.id),
                                conn.upload,
                                TrafficDirection::Upload,
                                ul_pulse,
                                false,
                                px(14.0),
                                true,
                                animate_pulse,
                                cx.locale(),
                                mono.clone(),
                            )),
                    ),
            )
            // 5 Structured Sections
            .child(
                div()
                    .id("conn-det-scroll")
                    .flex_1()
                    .min_h(px(160.0))
                    .max_h(px(370.0))
                    .pr(px(crate::components::SCROLLBAR_GUTTER))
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
                dialog_footer(
                    Some(
                        dialog_action_btn(
                            &p,
                            "conn-det-close-conn",
                            cx.t("connections", "closeConnection"),
                            DialogBtnTone::SoftDestructive,
                            move |_, _, cx| {
                                st_kill.update(cx, |s, cx| s.close_connection(cid.clone(), cx));
                            },
                        )
                        .whitespace_nowrap()
                        .into_any_element(),
                    ),
                    [dialog_action_btn(
                        &p,
                        "conn-det-create-rule",
                        cx.t("connections", "createRule"),
                        DialogBtnTone::Primary,
                        move |_, _, cx| {
                            st_qr.update(cx, |s, cx| {
                                s.connections_ui.selected_id = None;
                                s.connections_ui.quick_rule_target = Some(qt.clone());
                                cx.notify();
                            });
                        },
                    )
                    .into_any_element()],
                )
                .pt(px(6.0)),
            ),
    )
}
