//! QuickRuleDialog and rule candidate generation for the Connections page.

use super::{ConnectionsPageView, extract_domain_suffix};
use crate::components::dialog::{
    DialogBtnTone, dialog_action_btn, dialog_cancel_btn, dialog_card, dialog_close_btn,
    dialog_footer, dialog_header,
};
use crate::components::form::{SelectConfig, emoji_select_pairs, plain_select};
use crate::components::process_icon::process_icon;
use crate::components::{lucide_icon, modal_backdrop};
use crate::i18n::ActiveI18n;
use crate::state::QuickRuleTarget;
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, Styled, div,
    prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt;
use gpui_component::input::Textarea;
use gpui_component::scroll::ScrollableElement as _;

impl ConnectionsPageView {
    pub(super) fn render_quick_rule_dialog(
        &mut self,
        available_groups: Vec<String>,
        target: QuickRuleTarget,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = cx.palette().clone();
        let candidates = quick_rule_candidates(&target);
        let cur_type = self.quick_rule_type.clone();
        let cur_proxy = self.quick_rule_target_proxy.clone();
        let cur_pos = self.quick_rule_position.clone();
        let has_active_profile = self.state.read(cx).profiles_ui.active_id.is_some();
        let payload_now = self.quick_payload_input.read(cx).value().trim().to_string();
        let live_validation_err = if payload_now.is_empty() {
            None
        } else {
            crate::state::rules::validate_rule_pair(&cur_type, &payload_now, &cur_proxy)
                .err()
                .map(|e| crate::error_i18n::localize_error_message(&e, cx.i18n()))
        };
        let payload_valid = !payload_now.is_empty() && live_validation_err.is_none();
        let can_save = has_active_profile && payload_valid;
        let inline_error = self
            .quick_rule_error
            .as_deref()
            .map(|e| crate::error_i18n::localize_error_message(e, cx.i18n()))
            .or(live_validation_err);

        let title = cx.t("connections", "quickRule");
        let type_lbl = cx.t("connections", "ruleType");
        let payload_lbl = cx.t("connections", "rulePayload");
        let action_lbl = cx.t("connections", "ruleAction");
        let pos_lbl = cx.t("connections", "position");
        let close_lbl = cx.t("common", "close");
        let save_lbl = cx.t("connections", "createRule");
        let pos_top_lbl = cx.t("connections", "positionTop");
        let pos_bot_lbl = cx.t("connections", "positionBottom");
        let direct_lbl = cx.t("connections", "directDescription");
        let reject_lbl = cx.t("connections", "rejectDescription");
        let no_profile_lbl = cx.t("connections", "noActiveProfile");

        let type_label_for = |rt: &str, cx: &Context<Self>| -> String {
            match rt {
                "DOMAIN-SUFFIX" => cx.t("connections", "domainSuffixMatch"),
                "DOMAIN" => cx.t("connections", "exactDomainMatch"),
                "PROCESS-NAME" => cx.t("connections", "processName"),
                "PROCESS-PATH" => cx.t("connections", "processPathMatch"),
                "IP-CIDR" | "IP-CIDR6" => cx.t("connections", "destinationIP"),
                other => other.to_string(),
            }
        };

        let type_items: Vec<(String, String)> = candidates
            .iter()
            .map(|(rt, _)| (rt.clone(), type_label_for(rt, cx)))
            .collect();
        let type_payloads = candidates;

        let mut action_options: Vec<(String, String)> =
            Vec::with_capacity(available_groups.len() + 3);
        let mut seen_actions = std::collections::HashSet::new();
        seen_actions.insert("DIRECT".to_string());
        action_options.push(("DIRECT".to_string(), direct_lbl.clone()));
        for g in available_groups {
            if seen_actions.insert(g.clone()) {
                action_options.push((g.clone(), g));
            }
        }
        if seen_actions.insert("GLOBAL".to_string()) {
            action_options.push(("GLOBAL".to_string(), "GLOBAL".to_string()));
        }
        if seen_actions.insert("REJECT".to_string()) {
            action_options.push(("REJECT".to_string(), reject_lbl.clone()));
        }

        let st_cancel = self.state.clone();
        let st_close = self.state.clone();
        let view_type = cx.entity().clone();
        let view_action = cx.entity().clone();
        let view_pos = cx.entity().clone();
        let payload_input = self.quick_payload_input.clone();
        let emoji_paths = self.state.read(cx).emoji_paths.clone();

        modal_backdrop(
            "quick-rule-backdrop",
            self.state.read(cx).closing_dialog,
            dialog_card(&p, px(512.0), 14.0, px(0.0), px(0.0))
                .max_h_full()
                // Header (exact match to Electron QuickRuleDialog.tsx)
                .child(
                    dialog_header(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(if !target.process.is_empty() {
                                div()
                                    .size(px(36.0))
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(process_icon(
                                        &target.process_path,
                                        &target.process,
                                        28.,
                                        p.primary,
                                    ))
                                    .into_any_element()
                            } else {
                                div()
                                    .size(px(36.0))
                                    .flex_shrink_0()
                                    .rounded(px(8.0))
                                    .bg(p.primary.opacity(0.10))
                                    .border_1()
                                    .border_color(p.primary.opacity(0.20))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(lucide_icon("circle-plus", px(18.0), p.primary))
                                    .into_any_element()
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
                                            .text_base()
                                            .font_semibold()
                                            .text_color(p.foreground)
                                            .child(title),
                                    )
                                    .when(!target.process.is_empty(), |col| {
                                        col.child(
                                            div()
                                                .truncate()
                                                .text_xs()
                                                .text_color(p.muted_foreground)
                                                .child(target.process.clone()),
                                        )
                                    }),
                            ),
                        dialog_close_btn(&p, "qr-x", move |cx| {
                            st_close.update(cx, |s, cx| s.close_active_modal(cx));
                        }),
                    )
                    .px(px(20.0))
                    .py(px(14.0))
                    .rounded_t(px(13.0))
                    .border_b_1()
                    .border_color(p.border.opacity(0.6))
                    .bg(p.muted.opacity(0.15)),
                )
                // Body
                .child(
                    div()
                        .id("qr-body-scroll")
                        .flex_1()
                        .min_h(px(0.0))
                        .overflow_y_scrollbar()
                        .p(px(16.0))
                        .pr(px(16.0 + crate::components::SCROLLBAR_GUTTER))
                        .flex()
                        .flex_col()
                        .gap(px(14.0))
                        // 1. Rule Type dropdown
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(p.muted_foreground)
                                        .child(type_lbl),
                                )
                                .child(plain_select(
                                    "qr-type-select",
                                    cur_type,
                                    type_items,
                                    SelectConfig {
                                        height: px(34.0),
                                        menu_min_w: px(360.0),
                                        menu_max_h: px(240.0),
                                        ..Default::default()
                                    },
                                    move |rt_next, cx| {
                                        let pl_next = type_payloads
                                            .iter()
                                            .find(|(rt, _)| rt == &rt_next)
                                            .map(|(_, pl)| pl.clone())
                                            .unwrap_or_default();
                                        view_type.update(cx, |this, cx| {
                                            this.quick_rule_type = rt_next;
                                            this.quick_rule_error = None;
                                            cx.notify();
                                        });
                                        let inp = payload_input.clone();
                                        cx.defer(move |cx| {
                                            if let Some(win) = cx
                                                .active_window()
                                                .or_else(|| cx.windows().into_iter().next())
                                            {
                                                let _ = win.update(cx, |_, window, cx| {
                                                    inp.update(cx, |i, cx| {
                                                        i.set_value(pl_next, window, cx)
                                                    });
                                                });
                                            }
                                        });
                                    },
                                )),
                        )
                        // 2. Editable Payload textarea
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(p.muted_foreground)
                                        .child(payload_lbl),
                                )
                                .child(
                                    Textarea::new(&self.quick_payload_input)
                                        .text_xs()
                                        .line_height(px(18.0))
                                        .h(px(76.0)),
                                ),
                        )
                        // 3. Action & Position 2-column dropdowns
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap(px(12.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(180.0))
                                        .flex()
                                        .flex_col()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(p.muted_foreground)
                                                .child(action_lbl),
                                        )
                                        .child(emoji_select_pairs(
                                            "qr-action-select",
                                            cur_proxy,
                                            action_options,
                                            emoji_paths,
                                            SelectConfig {
                                                height: px(34.0),
                                                menu_min_w: px(220.0),
                                                menu_max_h: px(260.0),
                                                ..Default::default()
                                            },
                                            move |next, cx| {
                                                view_action.update(cx, |this, cx| {
                                                    this.quick_rule_target_proxy = next;
                                                    cx.notify();
                                                });
                                            },
                                        )),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(160.0))
                                        .flex()
                                        .flex_col()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(p.muted_foreground)
                                                .child(pos_lbl),
                                        )
                                        .child(plain_select(
                                            "qr-pos-select",
                                            cur_pos,
                                            vec![
                                                ("top".to_string(), pos_top_lbl),
                                                ("bottom".to_string(), pos_bot_lbl),
                                            ],
                                            SelectConfig {
                                                height: px(34.0),
                                                menu_min_w: px(180.0),
                                                scrollable: false,
                                                ..Default::default()
                                            },
                                            move |val, cx| {
                                                view_pos.update(cx, |this, cx| {
                                                    this.quick_rule_position = val;
                                                    cx.notify();
                                                });
                                            },
                                        )),
                                ),
                        )
                        .when(!has_active_profile, |col| {
                            col.child(
                                div()
                                    .text_xs()
                                    .text_color(p.destructive)
                                    .child(no_profile_lbl),
                            )
                        })
                        .when_some(inline_error, |col, err| {
                            col.child(
                                div()
                                    .p(px(8.0))
                                    .rounded(px(6.0))
                                    .bg(p.destructive.opacity(0.10))
                                    .text_xs()
                                    .text_color(p.destructive)
                                    .child(err),
                            )
                        }),
                )
                // Footer (Close left | Create Rule right, exact match to Electron QuickRuleDialog.tsx)
                .child(
                    dialog_footer(
                        Some(
                            dialog_cancel_btn(&p, "qr-cancel", close_lbl, st_cancel)
                                .into_any_element(),
                        ),
                        [dialog_action_btn(
                            &p,
                            "qr-save",
                            save_lbl,
                            DialogBtnTone::Primary,
                            cx.listener(move |this, _, _, cx| {
                                if this.state.read(cx).profiles_ui.active_id.is_none() {
                                    return;
                                }
                                let payload = this
                                    .quick_payload_input
                                    .read(cx)
                                    .value()
                                    .trim()
                                    .to_string();
                                if payload.is_empty() {
                                    return;
                                }
                                let rt = this.quick_rule_type.clone();
                                let proxy = this.quick_rule_target_proxy.clone();
                                if let Err(err) =
                                    crate::state::rules::validate_rule_pair(&rt, &payload, &proxy)
                                {
                                    this.quick_rule_error = Some(err);
                                    cx.notify();
                                    return;
                                }
                                let pos = this.quick_rule_position.clone();
                                this.quick_rule_error = None;
                                this.state.update(cx, |s, cx| {
                                    s.connections_ui.quick_rule_target = None;
                                    s.add_quick_custom_rule(rt, payload, proxy, pos, cx);
                                });
                            }),
                        )
                        .when(!can_save, |b| b.opacity(0.45).cursor_default())
                        .into_any_element()],
                    )
                    .px(px(16.0))
                    .py(px(12.0))
                    .rounded_b(px(13.0))
                    .border_t_1()
                    .border_color(p.border.opacity(0.6))
                    .bg(p.muted.opacity(0.15)),
                ),
        )
    }
}

pub(super) fn quick_rule_candidates(target: &QuickRuleTarget) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let host_ip = target.host.trim().parse::<std::net::IpAddr>().ok();
    if !target.host.is_empty() && host_ip.is_none() {
        out.push(("DOMAIN-SUFFIX".to_string(), extract_domain_suffix(&target.host)));
        out.push(("DOMAIN".to_string(), target.host.clone()));
    }
    if !target.process.is_empty() {
        out.push(("PROCESS-NAME".to_string(), target.process.clone()));
    }
    if !target.process_path.is_empty() {
        out.push(("PROCESS-PATH".to_string(), target.process_path.clone()));
    }
    let ip_candidate = if !target.dest_ip.is_empty() {
        Some(target.dest_ip.as_str())
    } else if host_ip.is_some() {
        Some(target.host.trim())
    } else {
        None
    };
    if let Some(ip) = ip_candidate {
        if ip.contains(':') {
            out.push(("IP-CIDR6".to_string(), format!("{}/128", ip)));
        } else {
            out.push(("IP-CIDR".to_string(), format!("{}/32", ip)));
        }
    }
    if out.is_empty() {
        out.push(("DOMAIN-SUFFIX".to_string(), String::new()));
    }
    out
}
