use super::{filtered_indices, RuleMatcherCacheKey, RulesPageView};
use crate::components::dialog::{
    dialog_action_btn, dialog_card, dialog_close_btn, dialog_footer, dialog_header,
    dialog_title_block, DialogBtnTone,
};
use crate::components::form::{mode_card, plain_select, settings_input, SelectConfig};
use crate::components::toolbar::segmented_tabs_full;
use crate::components::{
    badge_pill, badge_pill_el, copy_with_feedback, lucide_icon, modal_backdrop,
    proxy_target_colors, render_emoji_text, BadgeTone,
};
use crate::i18n::ActiveI18n;
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    div, prelude::FluentBuilder as _, px, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window,
};
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::StyledExt;
use qzyrium_core::rule_editor::{
    match_rules_with_providers, parse_match_target, RuleMatchQuery, RuleProviderIndex,
};
use std::rc::Rc;
use std::sync::Arc;

impl RulesPageView {
    pub(super) fn ensure_matcher_providers_loaded(&mut self, cx: &mut Context<Self>) {
        let (key, services) = {
            let s = self.state.read(cx);
            let prof_id = s.active_profile().map(|p| p.id.clone());
            let core_running = s.core_status == crate::state::CoreState::Running;
            (
                (
                    s.rules_version,
                    s.geodata_version,
                    s.providers_version,
                    prof_id,
                    core_running,
                ),
                s.services.clone(),
            )
        };
        if self.provider_requested_key.as_ref() == Some(&key)
            || self.provider_loaded_key.as_ref() == Some(&key)
        {
            return;
        }
        if let Some((ref failed_key, at)) = self.provider_failed_at {
            if failed_key == &key && at.elapsed() < std::time::Duration::from_secs(5) {
                return;
            }
        }
        // Drop any stale index from a previous profile/GeoIP/provider revision so matches
        // are never cached against mismatched data while the new index is loading.
        self.provider_index = None;
        self.provider_loaded_key = None;
        self.matcher_cache = None;
        self.provider_requested_key = Some(key.clone());
        let handle = services.tokio.clone();
        let data_dir = services.data_dir.clone();
        let profiles = services.profiles.clone();
        let prof_id = key.3.clone();
        let use_run_config = key.4;

        cx.spawn(async move |this, cx| {
            let loaded = handle
                .spawn(async move {
                    let fallback_yaml = match prof_id {
                        Some(id) => profiles.get_profile_content(&id).await.ok(),
                        None => None,
                    };
                    tokio::task::spawn_blocking(move || {
                        let run_dir = data_dir.join("run");
                        Arc::new(RuleProviderIndex::load_from_run_dir_with_mode(
                            &run_dir,
                            fallback_yaml.as_deref(),
                            use_run_config,
                        ))
                    })
                    .await
                    .ok()
                })
                .await
                .ok()
                .flatten();

            let _ = this.update(cx, |this, cx| {
                if this.provider_requested_key.as_ref() != Some(&key) {
                    return;
                }
                match loaded {
                    Some(index) => {
                        this.provider_index = Some(index);
                        this.provider_loaded_key = Some(key);
                        this.provider_failed_at = None;
                        this.matcher_cache = None;
                        cx.notify();
                    }
                    None => {
                        // Allow retrying after a short cooldown instead of pinning the key forever.
                        this.provider_requested_key = None;
                        this.provider_failed_at = Some((key, std::time::Instant::now()));
                    }
                }
            });
        })
        .detach();
    }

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
        self.rows.reset_with_uniform_height(indices.len(), px(45.0));
        self.indices = Rc::new(indices);
        self.filter_key = Some((rules_version, "all".to_string(), String::new()));

        if let Some(pos) = self.indices.iter().position(|&idx| idx == rule_index) {
            self.rows.scroll_to_reveal_item(pos);
        }
        cx.notify();
    }

    pub(super) fn render_matcher_dialog(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        self.ensure_matcher_providers_loaded(cx);
        let p = cx.palette().clone();
        let mono = crate::theme::mono_font(cx);

        if self.matcher_placeholder_type != self.matcher_target_type {
            self.matcher_placeholder_type = self.matcher_target_type.clone();
            let ph = match self.matcher_target_type.as_str() {
                "ip" => cx.t("rules", "matcherIpPlaceholder"),
                "process" => cx.t("rules", "matcherProcessPlaceholder"),
                _ => cx.t("rules", "matcherDomainPlaceholder"),
            };
            self.matcher_target_input
                .update(cx, |inp, cx| inp.set_placeholder(ph, window, cx));
        }

        let target_raw = self.matcher_target_input.read(cx).value().to_string();
        let port_raw = self.matcher_port_input.read(cx).value().to_string();
        let target_type = self.matcher_target_type.clone();
        let is_ip = target_type == "ip";
        let network = self.matcher_network.clone();

        let mut query = match target_type.as_str() {
            "process" => {
                let mut q = RuleMatchQuery::default();
                let proc_val = target_raw.trim();
                if !proc_val.is_empty() {
                    q.process = Some(proc_val.to_string());
                }
                q
            }
            _ => parse_match_target(&target_raw),
        };
        if is_ip {
            if let Ok(port) = port_raw.trim().parse::<u16>() {
                query.port = Some(port);
            }
            if network != "any" {
                query.network = Some(network.clone());
            }
        }

        let has_input = !query.target.is_empty()
            || query.port.is_some()
            || query.network.is_some()
            || query.process.is_some();

        let (live_rules, rules_version, emoji_paths, closing_dialog) = {
            let s = self.state.read(cx);
            (
                s.rules.clone(),
                s.rules_version,
                s.emoji_paths.clone(),
                s.closing_dialog,
            )
        };
        let matched = if !has_input {
            None
        } else if self.provider_loaded_key.is_none() {
            // Providers are still loading; avoid caching an incomplete result under a stale key.
            match_rules_with_providers(live_rules.as_slice(), &query, None)
        } else {
            let cache_key = RuleMatcherCacheKey {
                rules_version,
                provider_loaded_key: self.provider_loaded_key.clone(),
                target_type: target_type.clone(),
                target_raw,
                port_raw,
                network: network.clone(),
            };
            match self.matcher_cache.as_ref() {
                Some((k, res)) if k == &cache_key => res.clone(),
                _ => {
                    let res = match_rules_with_providers(
                        live_rules.as_slice(),
                        &query,
                        self.provider_index.as_deref(),
                    );
                    self.matcher_cache = Some((cache_key, res.clone()));
                    res
                }
            }
        };

        let active_field_label = match target_type.as_str() {
            "ip" => cx.t("rules", "matcherTypeIp"),
            "process" => cx.t("rules", "matcherTypeProcess"),
            _ => cx.t("rules", "matcherTypeDomain"),
        };

        let view_net = cx.entity().clone();
        let network_items = vec![
            ("any".to_string(), cx.t("rules", "matcherNetworkAny")),
            ("tcp".to_string(), "TCP".to_string()),
            ("udp".to_string(), "UDP".to_string()),
        ];

        let st_close = self.state.clone();
        let st_copy = self.state.clone();
        let view_jump = cx.entity().clone();
        let jump_rule_index = matched.as_ref().map(|res| res.rule_index);

        let result_section = if !has_input {
            div()
                .text_xs()
                .text_color(p.muted_foreground)
                .child(cx.t("rules", "matcherEnterTarget"))
                .into_any_element()
        } else if let Some(res) = matched {
            let rule_index = res.rule_index;
            let skipped = res.skipped_dynamic_rules;
            let payload_empty = res.payload.is_empty();
            let payload_text = if payload_empty {
                "—".to_string()
            } else {
                res.payload.clone()
            };
            let copy_key = format!("matcher-payload:{}:{}", rule_index, res.payload);
            let is_copied = self.state.read(cx).is_copied(&copy_key);
            let payload_copy = res.payload;
            let p_hover = p.clone();

            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_xs()
                                .text_color(p.muted_foreground)
                                .child(cx.t("rules", "outbound")),
                        )
                        .child(
                            badge_pill_el(
                                &p,
                                render_emoji_text(&res.proxy, &emoji_paths, 12.0),
                                proxy_target_colors(&p, &res.proxy).into(),
                                false,
                            )
                            .px(px(8.0))
                            .py(px(2.0))
                            .rounded(px(6.0))
                            .text_xs()
                            .font_medium()
                            .max_w(px(260.0))
                            .overflow_hidden(),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_xs()
                                .text_color(p.muted_foreground)
                                .child(cx.t("rules", "matcherRuleLabel")),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_family(mono.clone())
                                        .text_color(p.muted_foreground)
                                        .child(format!("#{}", rule_index + 1)),
                                )
                                .child(
                                    badge_pill(&p, res.rule_type, BadgeTone::Muted, true)
                                        .font_family(mono.clone())
                                        .px(px(7.0))
                                        .py(px(1.0)),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_xs()
                                .text_color(p.muted_foreground)
                                .child(cx.t("rules", "match")),
                        )
                        .child(
                            div()
                                .id("rule-matcher-payload-copy")
                                .min_w(px(0.0))
                                .flex()
                                .items_center()
                                .gap(px(5.0))
                                .text_xs()
                                .font_family(mono)
                                .text_color(p.foreground)
                                .when(!payload_empty, |el| {
                                    el.cursor_pointer()
                                        .hover(move |st| st.text_color(p_hover.primary))
                                        .on_click(move |_, _, cx| {
                                            let copied_lbl = cx.t("connections", "copied");
                                            copy_with_feedback(
                                                &st_copy,
                                                copy_key.clone(),
                                                payload_copy.clone(),
                                                copied_lbl,
                                                cx,
                                            );
                                        })
                                })
                                .child(div().min_w(px(0.0)).truncate().child(payload_text))
                                .when(is_copied, |el| {
                                    el.child(lucide_icon("check", px(11.0), p.success))
                                }),
                        ),
                )
                .when(skipped > 0, |col| {
                    col.child(
                        div()
                            .pt(px(2.0))
                            .text_size(px(11.0))
                            .text_color(p.muted_foreground)
                            .child(cx.t_plural("rules", "matcherSkippedDynamic", skipped)),
                    )
                })
                .into_any_element()
        } else {
            div()
                .text_xs()
                .text_color(p.muted_foreground)
                .child(cx.t("rules", "matcherNoMatch"))
                .into_any_element()
        };

        let make_mode_tab = |id: &'static str, key: &'static str, label: String| {
            let active = target_type == key;
            mode_card(
                &p,
                id,
                None,
                label,
                active,
                true,
                cx.listener(move |this, _, window, cx| {
                    this.matcher_target_type = key.to_string();
                    let handle =
                        gpui::Focusable::focus_handle(this.matcher_target_input.read(cx), cx);
                    window.focus(&handle, cx);
                    cx.notify();
                }),
            )
            .flex_1()
            .justify_center()
            .py(px(6.0))
            .into_any_element()
        };

        let domain_lbl = cx.t("rules", "matcherTypeDomain");
        let ip_lbl = cx.t("rules", "matcherTypeIp");
        let proc_lbl = cx.t("rules", "matcherTypeProcess");
        let tabs = [
            make_mode_tab("matcher-tab-domain", "domain", domain_lbl),
            make_mode_tab("matcher-tab-ip", "ip", ip_lbl),
            make_mode_tab("matcher-tab-process", "process", proc_lbl),
        ];

        modal_backdrop(
            "rule-matcher-backdrop",
            closing_dialog,
            dialog_card(&p, px(480.0), 14.0, px(22.0), px(14.0))
                .max_h_full()
                .child(dialog_header(
                    dialog_title_block(&p, cx.t("rules", "testRule"), None),
                    dialog_close_btn(&p, "rule-matcher-x", move |cx| {
                        st_close.update(cx, |s, cx| s.close_active_modal(cx));
                    }),
                ))
                // Domain / IP / Process segmented tabs (shared Qzyrium modal pattern)
                .child(segmented_tabs_full(&p, tabs))
                .child(
                    div()
                        .id("rule-matcher-scroll")
                        .flex_1()
                        .min_w(px(0.0))
                        .min_h(px(0.0))
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        .overflow_y_scrollbar()
                        // Form fields
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(12.0))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(4.0))
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(p.muted_foreground)
                                                .child(active_field_label),
                                        )
                                        .child(
                                            settings_input(&self.matcher_target_input)
                                                .cleanable(true),
                                        ),
                                )
                                .when(is_ip, |col| {
                                    col.child(
                                        div()
                                            .flex()
                                            .items_end()
                                            .gap(px(10.0))
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w(px(0.0))
                                                    .flex()
                                                    .flex_col()
                                                    .gap(px(4.0))
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(p.muted_foreground)
                                                            .child(
                                                                cx.t("rules", "matcherPortLabel"),
                                                            ),
                                                    )
                                                    .child(settings_input(
                                                        &self.matcher_port_input,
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
                                                            .text_xs()
                                                            .text_color(p.muted_foreground)
                                                            .child(cx.t(
                                                                "rules",
                                                                "matcherProtocolLabel",
                                                            )),
                                                    )
                                                    .child(plain_select(
                                                        "rules-matcher-network-btn",
                                                        network,
                                                        network_items,
                                                        SelectConfig {
                                                            menu_min_w: px(160.0),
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
                                                    )),
                                            ),
                                    )
                                }),
                        )
                        // Recessed result card (shared with ConnectionDetailsDialog & ServiceCheckDialog)
                        .child(
                            div()
                                .flex_shrink_0()
                                .p(px(12.0))
                                .rounded(px(10.0))
                                .bg(p.background)
                                .border_1()
                                .border_color(p.border)
                                .flex()
                                .flex_col()
                                .gap(px(8.0))
                                .child(result_section),
                        ),
                )
                // Footer action to reveal matched row in live table
                .when_some(jump_rule_index, |card, rule_index| {
                    card.child(dialog_footer(
                        None,
                        [dialog_action_btn(
                            &p,
                            "rule-matcher-jump-btn",
                            cx.t("rules", "matcherJumpToRule"),
                            DialogBtnTone::Primary,
                            move |_, window, cx| {
                                view_jump.update(cx, |this, cx| {
                                    this.state.update(cx, |s, cx| {
                                        s.closing_dialog = None;
                                        s.rule_matcher_open = false;
                                        cx.notify();
                                    });
                                    this.jump_to_rule(rule_index, window, cx);
                                });
                            },
                        )
                        .into_any_element()],
                    ))
                }),
        )
    }
}
