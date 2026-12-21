use super::{RulesPageView, filtered_indices};
use crate::components::form::{SelectConfig, plain_select};
use crate::components::toolbar::{icon_btn, outline_btn};
use crate::components::{
    BadgeTone, app_tooltip, badge_pill, badge_pill_el, card_frame, lucide_icon,
    proxy_target_colors, render_emoji_text,
};
use crate::i18n::ActiveI18n;
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    Context, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    Window, div, prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt;
use gpui_component::input::Input;
use qzyrium_core::rule_editor::{match_rules, parse_match_target};
use std::rc::Rc;

impl RulesPageView {
    pub(super) fn jump_to_rule(
        &mut self,
        rule_index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.highlighted_rule_idx = Some(rule_index);

        if let Some(pos) = self.indices.iter().position(|&idx| idx == rule_index) {
            self.rows.scroll_to_reveal_item(pos);
            cx.notify();
            return;
        }

        // Clear incompatible search/type filters so the matched row is visible.
        self.search_input
            .update(cx, |inp, cx| inp.set_value("", window, cx));
        let (rules_version, indices) = self.state.update(cx, |s, cx| {
            s.rule_search.clear();
            s.rule_type_filter = "all".to_string();
            let indices = filtered_indices(&s.rules, "all", "");
            cx.notify();
            (s.rules_version, indices)
        });
        self.rows
            .reset_with_uniform_height(indices.len(), px(41.0));
        self.indices = Rc::new(indices);
        self.filter_key = Some((rules_version, "all".to_string(), String::new()));

        if let Some(pos) = self.indices.iter().position(|&idx| idx == rule_index) {
            self.rows.scroll_to_reveal_item(pos);
        }
        cx.notify();
    }

    pub(super) fn render_matcher_bar(
        &mut self,
        _window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = cx.palette().clone();
        let mono = crate::theme::mono_font(cx);

        let target_raw = self.matcher_target_input.read(cx).value().to_string();
        let port_raw = self.matcher_port_input.read(cx).value().to_string();
        let network = self.matcher_network.clone();

        let mut query = parse_match_target(&target_raw);
        let explicit_port = port_raw.trim().parse::<u16>().ok();
        if let Some(port) = explicit_port {
            query.port = Some(port);
        }
        if network != "any" {
            query.network = Some(network.clone());
        }

        let has_input = !query.target.is_empty()
            || query.port.is_some()
            || query.network.is_some();

        let (rules, emoji_paths) = {
            let s = self.state.read(cx);
            (s.rules.clone(), s.emoji_paths.clone())
        };
        let matched = has_input.then(|| match_rules(&rules, &query)).flatten();

        let view_net = cx.entity().clone();
        let network_items = vec![
            ("any".to_string(), cx.t("rules", "matcherNetworkAny")),
            ("tcp".to_string(), "TCP".to_string()),
            ("udp".to_string(), "UDP".to_string()),
        ];

        card_frame(&p)
            .flex_shrink_0()
            .p(px(14.0))
            .gap(px(10.0))
            // Input controls row
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(220.0))
                            .child(
                                Input::new(&self.matcher_target_input)
                                    .cleanable(true)
                                    .prefix(
                                        div()
                                            .flex()
                                            .items_center()
                                            .pr(px(2.0))
                                            .child(lucide_icon(
                                                "globe",
                                                px(14.0),
                                                p.muted_foreground.opacity(0.8),
                                            )),
                                    )
                                    .bg(p.card.opacity(0.92))
                                    .rounded(px(8.0)),
                            ),
                    )
                    .child(
                        div()
                            .w(px(96.0))
                            .flex_shrink_0()
                            .child(
                                Input::new(&self.matcher_port_input)
                                    .cleanable(true)
                                    .bg(p.card.opacity(0.92))
                                    .rounded(px(8.0)),
                            ),
                    )
                    .child(plain_select(
                        "rules-matcher-network-btn",
                        network,
                        network_items,
                        SelectConfig {
                            width: Some(px(108.0)),
                            menu_min_w: px(120.0),
                            menu_max_h: px(160.0),
                            scrollable: false,
                            ..Default::default()
                        },
                        move |net, cx| {
                            view_net.update(cx, |this, cx| {
                                this.matcher_network = net;
                                cx.notify();
                            });
                        },
                    ))
                    .child(
                        icon_btn(&p, "rules-matcher-close-btn", "x", 32.0)
                            .tooltip(app_tooltip(cx.t("rules", "matcherClose")))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.matcher_open = false;
                                this.highlighted_rule_idx = None;
                                cx.notify();
                            })),
                    ),
            )
            // Evaluation result area
            .child(if !has_input {
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .text_xs()
                    .text_color(p.muted_foreground)
                    .child(lucide_icon("route", px(13.0), p.muted_foreground.opacity(0.75)))
                    .child(cx.t("rules", "matcherEnterTarget"))
                    .into_any_element()
            } else if let Some(res) = matched {
                let rule_index = res.rule_index;
                let skipped = res.skipped_dynamic_rules;
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .px(px(10.0))
                            .py(px(8.0))
                            .rounded(px(8.0))
                            .bg(p.muted.opacity(0.55))
                            .border_1()
                            .border_color(p.border)
                            .child(
                                div()
                                    .flex()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .items_center()
                                    .gap(px(8.0))
                                    .overflow_hidden()
                                    .child(lucide_icon("circle-check", px(14.0), p.success))
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .text_xs()
                                            .font_family(mono.clone())
                                            .font_medium()
                                            .text_color(p.muted_foreground)
                                            .child(format!("#{}", rule_index + 1)),
                                    )
                                    .child(
                                        badge_pill(
                                            &p,
                                            res.rule_type,
                                            BadgeTone::Muted,
                                            true,
                                        )
                                        .font_family(mono.clone())
                                        .px(px(8.0))
                                        .py(px(1.0)),
                                    )
                                    .child(
                                        div()
                                            .min_w(px(0.0))
                                            .truncate()
                                            .text_xs()
                                            .font_family(mono)
                                            .text_color(p.foreground)
                                            .child(if res.payload.is_empty() {
                                                "—".to_string()
                                            } else {
                                                res.payload
                                            }),
                                    )
                                    .child(lucide_icon(
                                        "arrow-right",
                                        px(13.0),
                                        p.muted_foreground.opacity(0.8),
                                    ))
                                    .child(
                                        badge_pill_el(
                                            &p,
                                            render_emoji_text(&res.proxy, &emoji_paths, 12.0),
                                            proxy_target_colors(&p, &res.proxy).into(),
                                            false,
                                        )
                                        .px(px(7.0))
                                        .py(px(2.0))
                                        .rounded(px(6.0))
                                        .text_size(px(11.0))
                                        .font_medium()
                                        .max_w(px(220.0))
                                        .overflow_hidden(),
                                    ),
                            )
                            .child(
                                outline_btn(&p, "rules-matcher-jump-btn", 28.0)
                                    .child(lucide_icon(
                                        "arrow-right",
                                        px(12.0),
                                        p.muted_foreground,
                                    ))
                                    .child(cx.t("rules", "matcherJumpToRule"))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.jump_to_rule(rule_index, window, cx);
                                    })),
                            ),
                    )
                    .when(skipped > 0, |col| {
                        col.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .text_size(px(11.0))
                                .text_color(p.warning)
                                .child(lucide_icon("triangle-alert", px(13.0), p.warning))
                                .child(cx.t_plural("rules", "matcherSkippedDynamic", skipped)),
                        )
                    })
                    .into_any_element()
            } else {
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .text_xs()
                    .text_color(p.muted_foreground)
                    .child(lucide_icon("route", px(13.0), p.muted_foreground.opacity(0.75)))
                    .child(cx.t("rules", "matcherNoMatch"))
                    .into_any_element()
            })
    }
}
