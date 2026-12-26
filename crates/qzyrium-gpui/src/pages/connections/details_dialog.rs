//! 5-section ConnectionDetailsDialog with copy actions.

use super::traffic_value::{render_traffic_value, TrafficDirection, TrafficPulse};
use crate::components::dialog::{
    dialog_action_btn, dialog_card, dialog_close_btn, dialog_footer, dialog_header, DialogBtnTone,
};
use crate::components::process_icon::process_icon;
use crate::components::{copy_with_feedback, lucide_icon, modal_backdrop};
use crate::format::format_elapsed_since_rfc3339_locale;
use crate::i18n::ActiveI18n;
use crate::state::{AppState, QuickRuleTarget};
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    div, prelude::FluentBuilder as _, px, App, Entity, InteractiveElement, IntoElement,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::StyledExt;
use qzyrium_core::ConnectionItem;

#[allow(clippy::too_many_arguments)]
pub(super) fn render_connection_details_dialog(
    state_entity: Entity<AppState>,
    conn: ConnectionItem,
    dl_pulse: Option<TrafficPulse>,
    ul_pulse: Option<TrafficPulse>,
    animate_pulse: bool,
    _window: &Window,
    cx: &mut App,
) -> impl IntoElement {
    let p = cx.palette().clone();
    let st_close = state_entity.clone();
    let st_kill = state_entity.clone();
    let st_qr = state_entity.clone();
    let cid = conn.id.clone();

    let qt = QuickRuleTarget::from_connection(&conn);

    let mono = crate::theme::mono_font(cx);
    let render_kv = |label: String, value: String, key_id: String| {
        let copy_val = value.clone();
        let st_cp = state_entity.clone();
        let kv_copy_key = format!("conn-kv:{key_id}");
        let is_kv_copied = state_entity.read(cx).is_copied(&kv_copy_key);
        let kv_copy_key_c = kv_copy_key.clone();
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
            .child({
                let display_val = if value.is_empty() {
                    "-".to_string()
                } else {
                    value.clone()
                };
                let tip_val = (display_val.chars().count() > 24).then(|| display_val.clone());
                let is_copyable = !copy_val.is_empty() && copy_val != "-";
                div()
                    .id(SharedString::from(format!("kv-copy-{}", key_id)))
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(5.0))
                    .overflow_hidden()
                    .text_size(px(11.0))
                    .font_family(mono.clone())
                    .text_color(if is_kv_copied {
                        p.success
                    } else {
                        p.foreground
                    })
                    .when(is_copyable, |el| {
                        el.cursor_pointer()
                            .hover(move |st| st.text_color(p.primary))
                    })
                    .when_some(tip_val, |el, t| {
                        el.tooltip(crate::components::app_tooltip(t))
                    })
                    .on_click(move |_, _, cx| {
                        if !copy_val.is_empty() && copy_val != "-" {
                            let copied_lbl = cx.t("connections", "copied");
                            copy_with_feedback(
                                &st_cp,
                                kv_copy_key_c.clone(),
                                copy_val.clone(),
                                copied_lbl,
                                cx,
                            );
                        }
                    })
                    .child(if crate::components::has_flag(&display_val) {
                        div()
                            .min_w(px(0.0))
                            .max_w_full()
                            .overflow_hidden()
                            .child(crate::components::flag_text(&display_val))
                            .into_any_element()
                    } else {
                        div()
                            .min_w(px(0.0))
                            .max_w_full()
                            .truncate()
                            .text_right()
                            .child(display_val)
                            .into_any_element()
                    })
                    .children(is_kv_copied.then(|| lucide_icon("check", px(11.0), p.success)))
            })
    };

    let render_section = |title: String, rows: Vec<(String, String, String)>| {
        div()
            .p(px(12.0))
            .rounded(px(12.0))
            .bg(crate::components::tonal_well_bg(&p))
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
            .max_h_full()
            // Header
            .child(dialog_header(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .child(
                        div()
                            .size(px(34.0))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(process_icon(
                                &conn.process_path,
                                conn.display_process(),
                                28.,
                                p.muted_foreground,
                            )),
                    )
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
                                    .min_w(px(0.0))
                                    .truncate()
                                    .text_xs()
                                    .font_family(mono.clone())
                                    .text_color(p.muted_foreground)
                                    .child(conn.display_host().to_string()),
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
                            .min_w(px(0.0))
                            .p(px(10.0))
                            .rounded(px(12.0))
                            .bg(crate::components::tonal_well_bg(&p))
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
                            .min_w(px(0.0))
                            .p(px(10.0))
                            .rounded(px(12.0))
                            .bg(crate::components::tonal_well_bg(&p))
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
                    .flex_1()
                    .min_w(px(0.0))
                    .min_h(px(0.0))
                    .pr(px(crate::components::SCROLLBAR_GUTTER))
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .overflow_y_scrollbar()
                    .id(SharedString::from(format!("conn-det-scroll-{}", conn.id)))
                    .child(render_section(
                        cx.t("connections", "destination"),
                        vec![
                            (
                                cx.t("connections", "host"),
                                conn.host.clone(),
                                "host".into(),
                            ),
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
                            (
                                cx.t("connections", "rule"),
                                conn.rule.clone(),
                                "rule".into(),
                            ),
                            (
                                cx.t("connections", "rulePayload"),
                                conn.rule_payload.clone(),
                                "rpay".into(),
                            ),
                            (
                                cx.t("connections", "chains"),
                                super::format_chain(&conn.chains),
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
                                s.connections_ui.selected_snapshot = None;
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
