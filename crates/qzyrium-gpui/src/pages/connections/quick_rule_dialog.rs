//! QuickRuleDialog and rule candidate generation for the Connections page.

use super::{ConnectionsPageView, extract_domain_suffix};
use crate::components::dialog::dialog_close_btn;
use crate::components::process_icon::process_icon;
use crate::components::{lucide_icon, modal_backdrop, render_emoji_text};
use crate::i18n::ActiveI18n;
use crate::state::QuickRuleTarget;
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    div, prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt;
use gpui_component::button::Button;
use gpui_component::input::Textarea;
use gpui_component::menu::{DropdownMenu, PopupMenuItem};
use std::rc::Rc;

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
            qzyrium_core::rule_editor::validate_rule_payload(&cur_type, &payload_now)
                .and_then(|()| qzyrium_core::rule_editor::validate_rule_proxy(&cur_proxy))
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

        let type_options: Vec<(String, String, String)> = candidates
            .into_iter()
            .map(|(rt, pl)| {
                let lbl = type_label_for(&rt, cx);
                (rt, lbl, pl)
            })
            .collect();
        let cur_type_lbl = type_options
            .iter()
            .find(|(rt, _, _)| *rt == cur_type)
            .map(|(_, lbl, _)| lbl.clone())
            .unwrap_or_else(|| type_label_for(&cur_type, cx));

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
        let cur_action_lbl = action_options
            .iter()
            .find(|(val, _)| *val == cur_proxy)
            .map(|(_, lbl)| lbl.clone())
            .unwrap_or_else(|| cur_proxy.clone());

        let cur_pos_lbl = if cur_pos == "bottom" {
            pos_bot_lbl.clone()
        } else {
            pos_top_lbl.clone()
        };

        let st_cancel = self.state.clone();
        let st_close = self.state.clone();
        let view_type = cx.entity().clone();
        let view_action = cx.entity().clone();
        let view_pos = cx.entity().clone();

        modal_backdrop(
            "quick-rule-backdrop",
            self.state.read(cx).closing_dialog,
            div()
                .w(px(512.0))
                .max_w_full()
                .max_h_full()
                .overflow_hidden()
                .rounded(px(14.0))
                .bg(p.card)
                .border_1()
                .border_color(p.border)
                .shadow_lg()
                .flex()
                .flex_col()
                // Header (exact match to Electron QuickRuleDialog.tsx)
                .child(
                    div()
                        .px(px(20.0))
                        .py(px(14.0))
                        .border_b_1()
                        .border_color(p.border.opacity(0.6))
                        .bg(p.muted.opacity(0.15))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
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
                        )
                        .child(dialog_close_btn(&p, "qr-x", move |cx| {
                            st_close.update(cx, |s, cx| {
                                s.close_active_modal(cx);
                            });
                        })),
                )
                // Body
                .child(
                    div()
                        .p(px(16.0))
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
                                .child(
                                    Button::new("qr-type-select")
                                        .w_full()
                                        .h(px(34.0))
                                        .px(px(10.0))
                                        .text_xs()
                                        .outline()
                                        .dropdown_caret(true)
                                        .label(cur_type_lbl)
                                        .dropdown_menu(move |mut menu, _, _| {
                                            menu = menu
                                                .min_w(px(360.0))
                                                .max_h(px(240.0))
                                                .scrollable(true);
                                            for (rt, lbl, pl) in &type_options {
                                                let rt_c = rt.clone();
                                                let pl_c = pl.clone();
                                                let view_c = view_type.clone();
                                                menu = menu.item(
                                                    PopupMenuItem::new(lbl.clone())
                                                        .checked(*rt == cur_type)
                                                        .on_click(move |_, window, cx| {
                                                            let rt_next = rt_c.clone();
                                                            let pl_next = pl_c.clone();
                                                            view_c.update(cx, |this, cx| {
                                                                this.quick_rule_type = rt_next;
                                                                this.quick_rule_error = None;
                                                                this.quick_payload_input.update(
                                                                    cx,
                                                                    |inp, cx| {
                                                                        inp.set_value(
                                                                            pl_next, window, cx,
                                                                        );
                                                                    },
                                                                );
                                                                cx.notify();
                                                            });
                                                        }),
                                                );
                                            }
                                            menu
                                        }),
                                ),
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
                                        .child({
                                            let emoji_btn =
                                                Rc::new(self.state.read(cx).emoji_paths.clone());
                                            let emoji_menu = emoji_btn.clone();
                                            Button::new("qr-action-select")
                                                .w_full()
                                                .h(px(34.0))
                                                .px(px(10.0))
                                                .text_xs()
                                                .outline()
                                                .dropdown_caret(true)
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w(px(0.0))
                                                        .overflow_hidden()
                                                        .child(render_emoji_text(
                                                            &cur_action_lbl,
                                                            &emoji_btn,
                                                            13.0,
                                                        )),
                                                )
                                                .dropdown_menu(move |mut menu, _, _| {
                                                    menu = menu
                                                        .min_w(px(220.0))
                                                        .max_h(px(260.0))
                                                        .scrollable(true);
                                                    for (val, lbl) in &action_options {
                                                        let val_c = val.clone();
                                                        let lbl_c = lbl.clone();
                                                        let em = emoji_menu.clone();
                                                        let view_c = view_action.clone();
                                                        menu = menu.item(
                                                            PopupMenuItem::element(move |_, _| {
                                                                div()
                                                                    .flex()
                                                                    .items_center()
                                                                    .min_w(px(0.0))
                                                                    .text_xs()
                                                                    .child(render_emoji_text(
                                                                        &lbl_c, &em, 13.0,
                                                                    ))
                                                            })
                                                            .checked(*val == cur_proxy)
                                                            .on_click(move |_, _, cx| {
                                                                let next = val_c.clone();
                                                                view_c.update(cx, |this, cx| {
                                                                    this.quick_rule_target_proxy =
                                                                        next;
                                                                    cx.notify();
                                                                });
                                                            }),
                                                        );
                                                    }
                                                    menu
                                                })
                                        }),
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
                                        .child(
                                            Button::new("qr-pos-select")
                                                .w_full()
                                                .h(px(34.0))
                                                .px(px(10.0))
                                                .text_xs()
                                                .outline()
                                                .dropdown_caret(true)
                                                .label(cur_pos_lbl)
                                                .dropdown_menu(move |mut menu, _, _| {
                                                    menu = menu.min_w(px(180.0));
                                                    for (val, lbl) in [
                                                        ("top", pos_top_lbl.clone()),
                                                        ("bottom", pos_bot_lbl.clone()),
                                                    ] {
                                                        let view_c = view_pos.clone();
                                                        menu = menu.item(
                                                            PopupMenuItem::new(lbl)
                                                                .checked(cur_pos == val)
                                                                .on_click(move |_, _, cx| {
                                                                    view_c.update(cx, |this, cx| {
                                                                        this.quick_rule_position =
                                                                            val.to_string();
                                                                        cx.notify();
                                                                    });
                                                                }),
                                                        );
                                                    }
                                                    menu
                                                }),
                                        ),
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
                    div()
                        .px(px(16.0))
                        .py(px(12.0))
                        .border_t_1()
                        .border_color(p.border.opacity(0.6))
                        .bg(p.muted.opacity(0.15))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("qr-cancel")
                                .h(px(32.0))
                                .px(px(12.0))
                                .rounded(px(7.0))
                                .flex()
                                .items_center()
                                .text_xs()
                                .font_medium()
                                .text_color(p.foreground)
                                .cursor_pointer()
                                .hover(move |st| st.bg(p.muted))
                                .on_click(move |_, _, cx| {
                                    st_cancel.update(cx, |s, cx| {
                                        s.close_active_modal(cx);
                                    });
                                })
                                .child(close_lbl),
                        )
                        .child(
                            div()
                                .id("qr-save")
                                .h(px(32.0))
                                .px(px(14.0))
                                .rounded(px(7.0))
                                .bg(p.primary)
                                .flex()
                                .items_center()
                                .text_xs()
                                .font_medium()
                                .text_color(p.primary_foreground)
                                .when(!can_save, |b| b.opacity(0.45))
                                .when(can_save, |b| {
                                    b.cursor_pointer()
                                        .hover(move |st| st.opacity(0.9))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            let payload = this
                                                .quick_payload_input
                                                .read(cx)
                                                .value()
                                                .trim()
                                                .to_string();
                                            let rt = this.quick_rule_type.clone();
                                            if let Err(err) =
                                                qzyrium_core::rule_editor::validate_rule_payload(
                                                    &rt, &payload,
                                                )
                                            {
                                                this.quick_rule_error = Some(err);
                                                cx.notify();
                                                return;
                                            }
                                            let proxy = this.quick_rule_target_proxy.clone();
                                            let pos = this.quick_rule_position.clone();
                                            this.quick_rule_error = None;
                                            this.state.update(cx, |s, cx| {
                                                s.connections_ui.quick_rule_target = None;
                                                s.add_quick_custom_rule(
                                                    rt, payload, proxy, pos, cx,
                                                );
                                            });
                                        }))
                                })
                                .child(save_lbl),
                        ),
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
