//! RulesPage adapted from `QzyriumVPN/src/renderer/src/pages/RulesPage.tsx`.
//! Displays live Mihomo applied rules in a 4-column table with Rule Type filter, search,
//! click-to-copy payload, Rule Providers dialog, and full SplitTunnelingDialog persisting to custom_rules.

mod matcher_dialog;
mod split_dialog;

use crate::components::form::{plain_select, SelectConfig};
use crate::components::toolbar::{search_toolbar, toolbar_btn};
use crate::components::{
    app_tooltip, badge_pill_el, content_viewport_size, copy_with_feedback, empty_state,
    lucide_icon, page_heading, page_spacing_for, proxy_target_colors, render_emoji_text, BadgeTone,
};
use crate::i18n::ActiveI18n;
use crate::pages::proxies::render_providers_dialog;
use crate::state::rules::is_managed_split_rule;
use crate::state::{AppState, CoreState, ToastKind};
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    div, list, prelude::FluentBuilder as _, px, AppContext, Context, Entity, InteractiveElement,
    IntoElement, ListAlignment, ListState, ParentElement, Render, StatefulInteractiveElement,
    Styled, Subscription, Window,
};
use gpui_component::input::{InputEvent, InputState};
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::StyledExt;
use qzyrium_core::rule_editor::{RuleMatchResult, RuleProviderIndex};
use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::Arc;

pub(super) type MatcherProviderKey = (u64, u64, u64, Option<String>, bool);

#[derive(Clone, PartialEq, Eq)]
pub(super) struct RuleMatcherCacheKey {
    pub rules_version: u64,
    pub provider_loaded_key: Option<MatcherProviderKey>,
    pub target_type: String,
    pub target_raw: String,
    pub port_raw: String,
    pub network: String,
}

pub struct RulesPageView {
    state: Entity<AppState>,
    search_input: Entity<InputState>,
    split_app_input: Entity<InputState>,
    matcher_target_input: Entity<InputState>,
    matcher_port_input: Entity<InputState>,
    matcher_target_type: String,
    matcher_placeholder_type: String,
    matcher_network: String,
    highlighted_rule_idx: Option<usize>,
    provider_index: Option<Arc<RuleProviderIndex>>,
    provider_requested_key: Option<MatcherProviderKey>,
    provider_loaded_key: Option<MatcherProviderKey>,
    provider_failed_at: Option<(MatcherProviderKey, std::time::Instant)>,
    matcher_cache: Option<(RuleMatcherCacheKey, Option<RuleMatchResult>)>,
    split_entries: Vec<crate::state::rules::SplitTunnelEntry>,
    split_profile_id: Option<String>,
    split_route_idx: usize,
    rows: ListState,
    filter_key: Option<(u64, String, String)>,
    indices: Rc<Vec<usize>>,
    unique_types: Vec<String>,
    _subs: Vec<Subscription>,
}

impl RulesPageView {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let placeholder = cx.t("rules", "searchDomainsNetworksOrOutboundGroups");
        let query = state.read(cx).rule_search.clone();
        let (search_input, sub1) = super::search_field(
            &state,
            placeholder,
            &query,
            |s, q| s.rule_search = q,
            window,
            cx,
        );
        let app_ph = cx.t("rules", "appNamePlaceholder");
        let split_app_input = cx.new(|cx| InputState::new(window, cx).placeholder(app_ph));
        let matcher_target_ph = cx.t("rules", "matcherDomainPlaceholder");
        let matcher_target_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(matcher_target_ph));
        let matcher_port_ph = cx.t("rules", "matcherPortPlaceholder");
        let matcher_port_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(matcher_port_ph));
        let sub2 = cx.observe(&state, |_, _, cx| cx.notify());
        let sub3 = cx.subscribe_in(
            &split_app_input,
            window,
            |this, _, ev: &InputEvent, window, cx| {
                if matches!(ev, InputEvent::PressEnter { .. })
                    && this.state.read(cx).split_tunnel_open
                {
                    this.add_split_entry_from_input(window, cx);
                }
            },
        );
        let sub4 = cx.subscribe(&matcher_target_input, |_, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                cx.notify();
            }
        });
        let sub5 = cx.subscribe(&matcher_port_input, |_, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                cx.notify();
            }
        });
        Self {
            state,
            search_input,
            split_app_input,
            matcher_target_input,
            matcher_port_input,
            matcher_target_type: "domain".to_string(),
            matcher_placeholder_type: "domain".to_string(),
            matcher_network: "any".to_string(),
            highlighted_rule_idx: None,
            provider_index: None,
            provider_requested_key: None,
            provider_loaded_key: None,
            provider_failed_at: None,
            matcher_cache: None,
            split_entries: Vec::new(),
            split_profile_id: None,
            split_route_idx: 0,
            rows: ListState::new(0, ListAlignment::Top, px(120.0)),
            filter_key: None,
            indices: Rc::default(),
            unique_types: Vec::new(),
            _subs: vec![sub1, sub2, sub3, sub4, sub5],
        }
    }

    pub fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = gpui::Focusable::focus_handle(self.search_input.read(cx), cx);
        window.focus(&handle, cx);
    }
}

impl Render for RulesPageView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let s = self.state.read(cx);
        let running = s.core_status == CoreState::Running;
        let has_profile = s.active_profile().is_some();
        let type_filter = s.rule_type_filter.clone();
        let search_q = self.search_input.read(cx).value().trim().to_lowercase();
        let providers_open = s.proxies_ui.providers_open && !s.proxies_ui.providers_is_proxy;
        let split_open = s.split_tunnel_open;

        // A notification unrelated to rules should not scan or copy the snapshot.
        let searching = !search_q.is_empty();
        let key = (s.rules_version, type_filter.clone(), search_q);
        if self.filter_key.as_ref() != Some(&key) {
            let changed = self.filter_key.as_ref().is_none_or(|old| old.0 != key.0);
            if changed {
                self.highlighted_rule_idx = None;
                self.unique_types = s
                    .rules
                    .iter()
                    .map(|r| r.rule_type.as_str())
                    .filter(|t| !t.is_empty())
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .map(str::to_owned)
                    .collect();
            }
            let indices = filtered_indices(&s.rules, &type_filter, &key.2);
            self.rows.reset_with_uniform_height(indices.len(), px(45.0));
            self.indices = Rc::new(indices);
            self.filter_key = Some(key);
        }
        let unique_types = self.unique_types.clone();
        let indices = self.indices.clone();
        let rules = s.rules.clone();
        let filtered_count = indices.len();
        let st_refresh = self.state.clone();
        let st_prov = self.state.clone();
        let st_list = self.state.clone();
        let st_type = self.state.clone();
        let p_list = p.clone();
        let emoji_arc = s.emoji_paths.clone();
        let matcher_open = s.rule_matcher_open;
        let highlighted_rule_idx = self.highlighted_rule_idx;
        let mut type_items = vec![("all".to_string(), cx.t("rules", "allTypes"))];
        type_items.extend(unique_types.into_iter().map(|rt| (rt.clone(), rt)));

        let content_w = content_viewport_size(self.state.read(cx), window).width;
        let (padding, gap) = page_spacing_for(content_w);
        let compact_hdr = content_w < px(680.0);
        let table_w = (f32::from(content_w)
            - 2.0 * f32::from(padding)
            - crate::components::SCROLLBAR_GUTTER
            - 2.0)
            .max(320.0);
        let col_idx_w = 58.0;
        let col_type_w = (table_w * 0.22).clamp(124.0, 176.0);
        let col_out_w = (table_w * 0.22).clamp(124.0, 220.0);

        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .p(padding)
            .gap(gap)
            // Header: h1 left | [Rule Providers -> Split Tunneling -> Refresh] right
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(page_heading(cx.t("rules", "rules"), &p))
                    .child(
                        div()
                            .min_w(px(0.0))
                            .max_w_full()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_end()
                            .gap(px(if compact_hdr { 6.0 } else { 8.0 }))
                            .child(if running {
                                toolbar_btn(
                                    &p,
                                    "rules-matcher-btn",
                                    Some("route"),
                                    cx.t("rules", "testRule"),
                                )
                                .when(compact_hdr, |b| b.px(px(9.0)))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.state.update(cx, |s, cx| {
                                        s.closing_dialog = None;
                                        s.rule_matcher_open = true;
                                        cx.notify();
                                    });
                                    let handle = gpui::Focusable::focus_handle(
                                        this.matcher_target_input.read(cx),
                                        cx,
                                    );
                                    window.focus(&handle, cx);
                                }))
                                .into_any_element()
                            } else {
                                div()
                                    .id("rules-matcher-btn")
                                    .h(px(32.0))
                                    .px(px(if compact_hdr { 9.0 } else { 11.0 }))
                                    .rounded(px(10.0))
                                    .bg(crate::components::tonal_control_bg(&p))
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .flex_shrink_0()
                                    .whitespace_nowrap()
                                    .text_xs()
                                    .text_color(p.muted_foreground)
                                    .opacity(0.55)
                                    .tooltip(app_tooltip(
                                        cx.t("rules", "startMihomoToLoadTheActiveRules"),
                                    ))
                                    .child(lucide_icon("route", px(14.0), p.muted_foreground))
                                    .child(cx.t("rules", "testRule"))
                                    .into_any_element()
                            })
                            .child(
                                toolbar_btn(
                                    &p,
                                    "rules-providers-btn",
                                    Some("layers"),
                                    cx.t("common", "ruleProviders"),
                                )
                                .when(compact_hdr, |b| b.px(px(9.0)))
                                .on_click(move |_, _, cx| {
                                    st_prov.update(cx, |s, cx| s.open_providers_dialog(false, cx));
                                }),
                            )
                            .child(
                                toolbar_btn(
                                    &p,
                                    "rules-split-btn",
                                    Some("sliders-horizontal"),
                                    cx.t("rules", "splitTunneling"),
                                )
                                .when(compact_hdr, |b| b.px(px(9.0)))
                                .on_click(cx.listener(
                                    |this, _, window, cx| {
                                        let Some(prof) =
                                            this.state.read(cx).active_profile().cloned()
                                        else {
                                            let msg = cx.t("rules", "selectProfileForApps");
                                            this.state.update(cx, |s, cx| {
                                                s.push_toast(msg, ToastKind::Warning, cx);
                                            });
                                            return;
                                        };
                                        let entries = prof
                                            .custom_rules
                                            .iter()
                                            .filter(|r| is_managed_split_rule(r))
                                            .map(|r| crate::state::rules::SplitTunnelEntry {
                                                id: Some(r.id.clone()),
                                                rule_type: r.rule_type.clone(),
                                                payload: r.payload.clone(),
                                                proxy: r.proxy.clone(),
                                            })
                                            .collect();
                                        this.split_profile_id = Some(prof.id.clone());
                                        this.split_entries = entries;
                                        this.split_route_idx = 0;
                                        this.split_app_input
                                            .update(cx, |inp, cx| inp.set_value("", window, cx));
                                        this.state.update(cx, |s, cx| {
                                            s.closing_dialog = None;
                                            s.split_tunnel_open = true;
                                            if s.core_status == CoreState::Running {
                                                s.fetch_connections(cx);
                                            }
                                            cx.notify();
                                        });
                                    },
                                )),
                            )
                            .child(
                                toolbar_btn(
                                    &p,
                                    "rules-refresh-btn",
                                    Some("refresh-cw"),
                                    cx.t("rules", "refresh"),
                                )
                                .when(compact_hdr, |b| b.px(px(9.0)))
                                .on_click(move |_, _, cx| {
                                    st_refresh.update(cx, |s, cx| s.fetch_rules(cx));
                                }),
                            ),
                    ),
            )
            // Toolbar: Adaptive Search left | [Rule Type filter] right
            .child(search_toolbar(
                &p,
                &self.search_input,
                None,
                plain_select(
                    "rules-type-dropdown-btn",
                    type_filter.clone(),
                    type_items,
                    SelectConfig {
                        min_width: Some(px(130.0)),
                        menu_min_w: px(200.0),
                        menu_max_h: px(260.0),
                        ..Default::default()
                    },
                    move |rt, cx| {
                        st_type.update(cx, |s, cx| {
                            s.rule_type_filter = rt;
                            cx.notify();
                        });
                    },
                ),
            ))
            // Virtualized 4-Column Rules Table (responsive clamped columns aligned with scrollbar gutter)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w(px(0.0))
                    .min_h(px(0.0))
                    .flex()
                    .flex_col()
                    .child(
                        crate::components::card_frame_plain(&p)
                            .flex_1()
                            .min_w(px(0.0))
                            .min_h(px(0.0))
                            .overflow_hidden()
                            // Sticky Table Header
                            .child(
                                div()
                                    .rounded_t(px(13.0))
                                    .py(px(12.0))
                                    .pr(px(crate::components::SCROLLBAR_GUTTER))
                                    .bg(crate::components::tonal_well_bg(&p))
                                    .border_b_1()
                                    .border_color(crate::components::divider_color(&p))
                                    .flex()
                                    .items_center()
                                    .text_size(px(11.0))
                                    .font_medium()
                                    .text_color(p.muted_foreground)
                                    .child(
                                        div()
                                            .w(px(col_idx_w))
                                            .flex_shrink_0()
                                            .px(px(10.0))
                                            .whitespace_nowrap()
                                            .child(if cx.locale().starts_with("ru") {
                                                "№"
                                            } else {
                                                "#"
                                            }),
                                    )
                                    .child(
                                        div()
                                            .w(px(col_type_w))
                                            .flex_shrink_0()
                                            .px(px(10.0))
                                            .truncate()
                                            .child(cx.t("rules", "type")),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w(px(0.0))
                                            .px(px(12.0))
                                            .truncate()
                                            .child(cx.t("rules", "match")),
                                    )
                                    .child(
                                        div()
                                            .w(px(col_out_w))
                                            .flex_shrink_0()
                                            .px(px(10.0))
                                            .truncate()
                                            .child(cx.t("rules", "outbound")),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .min_h(px(0.0))
                                    .flex()
                                    .flex_col()
                                    .when(filtered_count == 0, |col| {
                                        let st_start = self.state.clone();
                                        let action = (!running && has_profile).then(|| {
                                            div()
                                                .id("rules-empty-start-core")
                                                .h(px(32.0))
                                                .px(px(14.0))
                                                .rounded(px(10.0))
                                                .bg(p.primary)
                                                .text_color(p.primary_foreground)
                                                .flex()
                                                .items_center()
                                                .gap(px(6.0))
                                                .text_xs()
                                                .font_medium()
                                                .cursor_pointer()
                                                .hover(move |st| st.bg(p.primary.opacity(0.9)))
                                                .on_click(move |_, _, cx| {
                                                    st_start.update(cx, |s, cx| {
                                                        s.request_toggle_kernel(cx)
                                                    });
                                                })
                                                .child(lucide_icon(
                                                    "power",
                                                    px(13.0),
                                                    p.primary_foreground,
                                                ))
                                                .child(cx.t("dashboard", "startCore"))
                                                .into_any_element()
                                        });
                                        col.child(empty_state(
                                            &p,
                                            "tabler/route",
                                            false,
                                            if !running {
                                                cx.t("rules", "startMihomoToLoadTheActiveRules")
                                            } else if searching || type_filter != "all" {
                                                cx.t("rules", "noRulesMatchYourFilters")
                                            } else {
                                                cx.t("rules", "noRoutingRulesReturnedByTheCore")
                                            },
                                            None,
                                            action,
                                        ))
                                    })
                                    .when(filtered_count > 0, |col| {
                                        col.child(
                                            div()
                                                .relative()
                                                .flex_1()
                                                .min_h(px(0.0))
                                                .w_full()
                                                .overflow_hidden()
                                                .child(
                                                    list(self.rows.clone(), move |pos, _, cx| {
                                                        let emoji_paths = emoji_arc.clone();
                                                        let mono = crate::theme::mono_font(cx);
                                                        let idx = indices[pos];
                                                        let r = &rules[idx];
                                                        let payload_copy = r.payload.clone();
                                                        let st_copy = st_list.clone();
                                                        let p_c = p_list.clone();
                                                        let p_h = p_list.clone();
                                                        let p_h2 = p_list.clone();
                                                        let is_highlighted =
                                                            highlighted_rule_idx == Some(idx);
                                                        div()
                                                    .id(("rule-row", idx))
                                                    .relative()
                                                    .w_full()
                                                    .min_h(px(41.0))
                                                    .py(px(12.0))
                                                    .line_height(px(16.0))
                                                    .border_b_1()
                                                    .border_color(crate::components::divider_color(
                                                        &p_c,
                                                    ))
                                                    .when(is_highlighted, |r| {
                                                        r.bg(crate::theme::mix_hsla(
                                                            p_c.primary,
                                                            0.14,
                                                            p_c.card,
                                                        ))
                                                    })
                                                    .when(pos + 1 == filtered_count, |r| {
                                                        r.rounded_b(px(13.0)).border_b_0()
                                                    })
                                                    .flex()
                                                    .items_center()
                                                    .hover(move |st| {
                                                        st.bg(crate::components::ghost_hover_bg(
                                                            &p_h,
                                                        ))
                                                    })
                                                    .when(is_highlighted, |r| {
                                                        r.child(
                                                            div()
                                                                .absolute()
                                                                .left(px(4.0))
                                                                .top(px(7.0))
                                                                .bottom(px(7.0))
                                                                .w(px(3.0))
                                                                .rounded_full()
                                                                .bg(p_c.primary),
                                                        )
                                                    })
                                                    .child(
                                                        div()
                                                            .w(px(col_idx_w))
                                                            .flex_shrink_0()
                                                            .px(px(10.0))
                                                            .whitespace_nowrap()
                                                            .text_xs()
                                                            .font_family(mono.clone())
                                                            .text_color(
                                                                p_c.muted_foreground.opacity(0.75),
                                                            )
                                                            .child(format!("{}", idx + 1)),
                                                    )
                                                    .child(
                                                        div()
                                                            .id(("rule-type", idx))
                                                            .w(px(col_type_w))
                                                            .flex_shrink_0()
                                                            .px(px(10.0))
                                                            .flex()
                                                            .items_center()
                                                            .overflow_hidden()
                                                            .when(r.rule_type.len() > 14, |el| {
                                                                el.tooltip(app_tooltip(
                                                                    r.rule_type.clone(),
                                                                ))
                                                            })
                                                            .child(
                                                                badge_pill_el(
                                                                    &p_c,
                                                                    div()
                                                                        .min_w(px(0.0))
                                                                        .truncate()
                                                                        .child(r.rule_type.clone()),
                                                                    BadgeTone::Muted,
                                                                    true,
                                                                )
                                                                .flex_shrink_1()
                                                                .max_w_full()
                                                                .overflow_hidden()
                                                                .font_family(mono.clone())
                                                                .px(px(8.0))
                                                                .py(px(0.0)),
                                                            ),
                                                    )
                                                    .child({
                                                        let rule_copy_key =
                                                            format!("rule:{}:{}", idx, r.payload);
                                                        let rule_copied = st_copy
                                                            .read(cx)
                                                            .is_copied(&rule_copy_key);
                                                        let rule_copy_key_c = rule_copy_key.clone();
                                                        div()
                                                            .id(("rule-copy", idx))
                                                            .group("rule-payload")
                                                            .px(px(12.0))
                                                            .flex_1()
                                                            .min_w(px(0.0))
                                                            .flex()
                                                            .items_center()
                                                            .gap(px(6.0))
                                                            .text_xs()
                                                            .text_color(p_c.foreground)
                                                            .overflow_hidden()
                                                            .when(!r.payload.is_empty(), |el| {
                                                                el.cursor_pointer().hover(
                                                                    move |st| {
                                                                        st.text_color(p_h2.primary)
                                                                    },
                                                                )
                                                            })
                                                            .on_click(move |_, _, cx| {
                                                                if !payload_copy.is_empty() {
                                                                    let copied_lbl = cx
                                                                        .t("connections", "copied");
                                                                    copy_with_feedback(
                                                                        &st_copy,
                                                                        rule_copy_key_c.clone(),
                                                                        payload_copy.clone(),
                                                                        copied_lbl,
                                                                        cx,
                                                                    );
                                                                }
                                                            })
                                                            .child(
                                                                div()
                                                                    .min_w(px(0.0))
                                                                    .truncate()
                                                                    .font_family(mono.clone())
                                                                    .child(
                                                                        if r.payload.is_empty() {
                                                                            "—".to_string()
                                                                        } else {
                                                                            r.payload.clone()
                                                                        },
                                                                    ),
                                                            )
                                                            .when(!r.payload.is_empty(), |el| {
                                                                el.child(
                                                                    div()
                                                                        .flex_shrink_0()
                                                                        .when(rule_copied, |ic| {
                                                                            ic.opacity(1.0)
                                                                        })
                                                                        .when(!rule_copied, |ic| {
                                                                            ic.opacity(0.0)
                                                                                .group_hover(
                                                                                    "rule-payload",
                                                                                    |st| {
                                                                                        st.opacity(
                                                                                            0.85,
                                                                                        )
                                                                                    },
                                                                                )
                                                                        })
                                                                        .child(lucide_icon(
                                                                            if rule_copied {
                                                                                "check"
                                                                            } else {
                                                                                "copy"
                                                                            },
                                                                            px(11.0),
                                                                            if rule_copied {
                                                                                p_c.success
                                                                            } else {
                                                                                p_c.muted_foreground
                                                                            },
                                                                        )),
                                                                )
                                                            })
                                                    })
                                                    .child(
                                                        div()
                                                            .w(px(col_out_w))
                                                            .flex_shrink_0()
                                                            .px(px(10.0))
                                                            .flex()
                                                            .items_center()
                                                            .overflow_hidden()
                                                            .child(
                                                                badge_pill_el(
                                                                    &p_c,
                                                                    render_emoji_text(
                                                                        &r.proxy,
                                                                        &emoji_paths,
                                                                        12.0,
                                                                    ),
                                                                    proxy_target_colors(
                                                                        &p_c, &r.proxy,
                                                                    )
                                                                    .into(),
                                                                    false,
                                                                )
                                                                .flex_shrink_1()
                                                                .px(px(7.0))
                                                                .py(px(2.0))
                                                                .rounded(px(6.0))
                                                                .text_size(px(11.0))
                                                                .font_medium()
                                                                .max_w_full()
                                                                .overflow_hidden(),
                                                            ),
                                                    )
                                                    .into_any_element()
                                                    })
                                                    .size_full()
                                                    .pr(px(crate::components::SCROLLBAR_GUTTER)),
                                                )
                                                .vertical_scrollbar(&self.rows),
                                        )
                                    }),
                            ),
                    )
                    .when(p.seasonal_effect.is_some(), |el| {
                        el.child(crate::components::seasonal::card_seasonal_overlay(
                            &p, 14.0, false,
                        ))
                    }),
            )
            // Scoped Rule Providers Dialog
            .when(providers_open, |el| {
                el.child(render_providers_dialog(self.state.clone(), window, cx))
            })
            // Split Tunneling Dialog
            .when(split_open, |el| {
                el.child(self.render_split_tunneling_dialog(window, cx))
            })
            // Rule Matcher Dialog
            .when(matcher_open && running, |el| {
                el.child(self.render_matcher_dialog(window, cx))
            })
    }
}

fn filtered_indices(rules: &[qzyrium_core::RuleItem], kind: &str, query: &str) -> Vec<usize> {
    let has_ws = query.contains(char::is_whitespace);
    let mut scratch = String::new();
    rules
        .iter()
        .enumerate()
        .filter_map(|(i, r)| {
            if kind != "all" && r.rule_type != kind {
                return None;
            }
            if !query.is_empty() {
                let matched = if has_ws {
                    scratch.clear();
                    scratch.push_str(&r.rule_type);
                    scratch.push(' ');
                    scratch.push_str(&r.payload);
                    scratch.push(' ');
                    scratch.push_str(&r.proxy);
                    crate::format::contains_ci(&scratch, query)
                } else {
                    crate::format::contains_ci(&r.rule_type, query)
                        || crate::format::contains_ci(&r.payload, query)
                        || crate::format::contains_ci(&r.proxy, query)
                };
                if !matched {
                    return None;
                }
            }
            Some(i)
        })
        .collect()
}

#[test]
fn rule_filters_preserve_snapshot_indices() {
    let rules = [
        ("DOMAIN", "a.example", "DIRECT"),
        ("DOMAIN", "B.example", "Group"),
        ("PROCESS-NAME", "browser", "Group"),
        ("DOMAIN", "ru.example", "Прокси"),
    ]
    .map(|(kind, payload, proxy)| qzyrium_core::RuleItem {
        rule_type: kind.into(),
        payload: payload.into(),
        proxy: proxy.into(),
    });
    assert_eq!(filtered_indices(&rules, "all", ""), [0, 1, 2, 3]);
    assert_eq!(filtered_indices(&rules, "all", "group"), [1, 2]);
    assert_eq!(filtered_indices(&rules, "DOMAIN", "b.example group"), [1]);
    assert_eq!(filtered_indices(&rules, "all", "прокси"), [3]);
    assert_eq!(filtered_indices(&rules, "DOMAIN", "ru.example прокси"), [3]);
    assert!(filtered_indices(&rules, "PROCESS-NAME", "example").is_empty());
}
