//! RulesPage adapted from `QzyriumVPN/src/renderer/src/pages/RulesPage.tsx`.
//! Displays live Mihomo applied rules in a 4-column table with Rule Type filter, search,
//! click-to-copy payload, Rule Providers dialog, and full SplitTunnelingDialog persisting to custom_rules.

use crate::components::{lucide_icon, modal_backdrop, render_emoji_text};
use crate::components::{page_heading, page_spacing};
use crate::i18n::ActiveI18n;
use crate::pages::proxies::render_providers_dialog;
use crate::state::{AppState, CoreState, ToastKind};
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, Subscription, Window, deferred, div,
    prelude::FluentBuilder as _, px, list, ListAlignment, ListState,
};
use gpui_component::StyledExt;
use gpui_component::input::{Input, InputState};
use gpui_component::scroll::ScrollableElement as _;
use std::collections::BTreeSet;
use std::rc::Rc;

pub struct RulesPageView {
    state: Entity<AppState>,
    search_input: Entity<InputState>,
    type_picker_open: bool,
    split_app_input: Entity<InputState>,
    split_entries: Vec<(String, String, String)>, // (PROCESS-NAME|PROCESS-PATH, payload, route)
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
            &state, placeholder, &query, |s, q| s.rule_search = q, window, cx,
        );
        let app_ph = cx.t("rules", "appNamePlaceholder");
        let split_app_input = cx.new(|cx| InputState::new(window, cx).placeholder(app_ph));
        let sub2 = cx.observe(&state, |_, _, cx| cx.notify());
        Self {
            state,
            search_input,
            type_picker_open: false,
            split_app_input,
            split_entries: Vec::new(),
            split_route_idx: 0,
            rows: ListState::new(0, ListAlignment::Top, px(120.0)),
            filter_key: None,
            indices: Rc::default(),
            unique_types: Vec::new(),
            _subs: vec![sub1, sub2],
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
        let search_q = self.search_input.read(cx).value().trim().to_ascii_lowercase();
        let providers_open = s.proxies_ui.providers_open && !s.proxies_ui.providers_is_proxy;
        let split_open = s.split_tunnel_open;

        // A notification unrelated to rules should not scan or copy the snapshot.
        let searching = !search_q.is_empty();
        let key = (s.rules_version, type_filter.clone(), search_q);
        if self.filter_key.as_ref() != Some(&key) {
            let changed = self.filter_key.as_ref().is_none_or(|old| old.0 != key.0);
            if changed {
                self.unique_types = s.rules.iter()
                    .map(|r| r.rule_type.as_str())
                    .filter(|t| !t.is_empty())
                    .collect::<BTreeSet<_>>()
                    .into_iter().map(str::to_owned).collect();
            }
            let indices = filtered_indices(&s.rules, &type_filter, &key.2);
            self.rows.reset_with_uniform_height(indices.len(), px(41.0));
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
        let p_list = p.clone();
        let emoji_rc = std::rc::Rc::new(s.emoji_paths.clone());
        let picker_open = self.type_picker_open;

        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .p(page_spacing(window).0)
            .gap(page_spacing(window).1)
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
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_end()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("rules-providers-btn")
                                    .h(px(32.0))
                                    .px(px(11.0))
                                    .rounded(px(8.0))
                                    .bg(p.card.opacity(0.90))
                                    .border_1()
                                    .border_color(p.border)
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .flex_shrink_0()
                                    .whitespace_nowrap()
                                    .text_xs()
                                    .text_color(p.muted_foreground)
                                    .cursor_pointer()
                                    .hover(move |st| st.bg(p.muted).text_color(p.foreground))
                                    .on_click(move |_, _, cx| {
                                        st_prov.update(cx, |s, cx| s.open_providers_dialog(false, cx));
                                    })
                                    .child(lucide_icon("layers", px(14.0), p.muted_foreground))
                                    .child(cx.t("common", "ruleProviders")),
                            )
                            .child(
                                div()
                                    .id("rules-split-btn")
                                    .h(px(32.0))
                                    .px(px(11.0))
                                    .rounded(px(8.0))
                                    .bg(p.card.opacity(0.90))
                                    .border_1()
                                    .border_color(p.border)
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .flex_shrink_0()
                                    .whitespace_nowrap()
                                    .text_xs()
                                    .text_color(p.muted_foreground)
                                    .cursor_pointer()
                                    .hover(move |st| st.bg(p.muted).text_color(p.foreground))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let Some(prof) = this.state.read(cx).active_profile().cloned() else {
                                            let msg = cx.t("rules", "selectProfileForApps");
                                            this.state.update(cx, |s, cx| {
                                                s.push_toast(msg, ToastKind::Warning, cx);
                                            });
                                            return;
                                        };
                                        let entries = prof
                                            .custom_rules
                                            .iter()
                                            .filter(|r| {
                                                r.source_rule.is_none()
                                                    && !r.is_deleted
                                                    && r.enabled
                                                    && r.position.as_deref() != Some("bottom")
                                                    && matches!(
                                                        r.rule_type.as_str(),
                                                        "PROCESS-NAME" | "PROCESS-PATH"
                                                    )
                                            })
                                            .map(|r| {
                                                (
                                                    r.rule_type.clone(),
                                                    r.payload.clone(),
                                                    r.proxy.clone(),
                                                )
                                            })
                                            .collect();
                                        this.split_entries = entries;
                                        this.state.update(cx, |s, cx| {
                                            s.closing_dialog = None;
                                            s.split_tunnel_open = true;
                                            if s.core_status == crate::state::CoreState::Running {
                                                s.fetch_connections(cx);
                                            }
                                            cx.notify();
                                        });
                                    }))
                                    .child(lucide_icon("sliders-horizontal", px(14.0), p.muted_foreground))
                                    .child(cx.t("rules", "splitTunneling")),
                            )
                            .child(
                                div()
                                    .id("rules-refresh-btn")
                                    .h(px(32.0))
                                    .px(px(11.0))
                                    .rounded(px(8.0))
                                    .bg(p.card.opacity(0.90))
                                    .border_1()
                                    .border_color(p.border)
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .flex_shrink_0()
                                    .whitespace_nowrap()
                                    .text_xs()
                                    .text_color(p.muted_foreground)
                                    .cursor_pointer()
                                    .hover(move |st| st.bg(p.muted).text_color(p.foreground))
                                    .on_click(move |_, _, cx| {
                                        st_refresh.update(cx, |s, cx| s.fetch_rules(cx));
                                    })
                                    .child(lucide_icon("refresh-cw", px(14.0), p.muted_foreground))
                                    .child(cx.t("rules", "refresh")),
                            ),
                    ),
            )
            // Toolbar: Adaptive Search left | [Rule Type filter] right
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(180.0))
                            .max_w(px(320.0))
                            .rounded(px(8.0))
                            .bg(p.card.opacity(0.92))
                            .child(Input::new(&self.search_input)),
                    )
                    .child(
                        div()
                            .relative()
                            .child(
                                div()
                                    .id("rules-type-dropdown-btn")
                                    .h(px(32.0))
                                    .min_w(px(130.0))
                                    .px(px(10.0))
                                    .rounded(px(8.0))
                                    .bg(p.card.opacity(0.88))
                                    .border_1()
                                    .border_color(p.border)
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(8.0))
                                    .text_xs()
                                    .text_color(if type_filter == "all" {
                                        p.muted_foreground
                                    } else {
                                        p.foreground
                                    })
                                    .cursor_pointer()
                                    .hover(move |st| st.bg(p.muted))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.type_picker_open = !this.type_picker_open;
                                        cx.notify();
                                    }))
                                    .child(if type_filter == "all" {
                                        cx.t("rules", "allTypes")
                                    } else {
                                        type_filter.clone()
                                    })
                                    .child(lucide_icon("chevron-down", px(13.0), p.muted_foreground)),
                            )
                            .when(picker_open, |wrap| {
                                let st_all = self.state.clone();
                                wrap.child(
                                    deferred(
                                        div()
                                            .id("rules-type-popover")
                                            .absolute()
                                            .top(px(36.0))
                                            .right_0()
                                            .occlude()
                                            .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
                                            .on_scroll(|_, _, cx| cx.stop_propagation())
                                            .w(px(200.0))
                                            .max_h(px(260.0))
                                            .overflow_y_scroll()
                                            .p(px(4.0))
                                            .rounded(px(9.0))
                                            .bg(p.popover)
                                            .border_1()
                                            .border_color(p.border)
                                            .shadow_lg()
                                            .flex()
                                            .flex_col()
                                            .gap(px(2.0))
                                            .child(
                                                div()
                                                    .id("rt-all")
                                                    .px(px(9.0))
                                                    .py(px(5.0))
                                                    .rounded(px(6.0))
                                                    .text_xs()
                                                    .text_color(if type_filter == "all" {
                                                        p.primary
                                                    } else {
                                                        p.popover_foreground
                                                    })
                                                    .cursor_pointer()
                                                    .hover(move |st| st.bg(p.muted))
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.type_picker_open = false;
                                                        st_all.update(cx, |s, cx| {
                                                            s.rule_type_filter = "all".into();
                                                            cx.notify();
                                                        });
                                                    }))
                                                    .child(cx.t("rules", "allTypes")),
                                            )
                                            .children(unique_types.into_iter().map(|rt| {
                                                let active = type_filter == rt;
                                                let st_rt = self.state.clone();
                                                let rt_c = rt.clone();
                                                div()
                                                    .id(SharedString::from(format!("rt-opt-{}", rt)))
                                                    .px(px(9.0))
                                                    .py(px(5.0))
                                                    .rounded(px(6.0))
                                                    .text_size(px(11.0))
                                                    .font_family("Consolas")
                                                    .text_color(if active {
                                                        p.primary
                                                    } else {
                                                        p.popover_foreground
                                                    })
                                                    .cursor_pointer()
                                                    .hover(move |st| st.bg(p.muted))
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.type_picker_open = false;
                                                        st_rt.update(cx, |s, cx| {
                                                            s.rule_type_filter = rt_c.clone();
                                                            cx.notify();
                                                        });
                                                    }))
                                                    .child(rt)
                                            })),
                                    )
                                    .with_priority(20),
                                )
                            }),
                    ),
            )
            // Virtualized 4-Column Rules Table (88px | 22% | 1fr | 24%)
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.0))
                    .rounded(px(12.0))
                    .border_1()
                    .border_color(p.border)
                    .bg(p.card)
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    // Sticky Table Header
                    .child(
                        div()
                            .py(px(12.0))
                            .bg(p.muted)
                            .border_b_1()
                            .border_color(p.border)
                            .flex()
                            .items_center()
                            .text_size(px(11.0))
                            .font_medium()
                            .text_color(p.muted_foreground)
                            .child(div().w(px(88.0)).flex_shrink_0().px(px(16.0)).child("№"))
                            .child(div().w(gpui::relative(0.22)).flex_shrink_0().px(px(16.0)).child(cx.t("rules", "type")))
                            .child(div().flex_1().min_w(px(0.0)).px(px(16.0)).child(cx.t("rules", "match")))
                            .child(div().w(gpui::relative(0.24)).flex_shrink_0().px(px(16.0)).child(cx.t("rules", "outbound"))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_h(px(0.0))
                            .flex()
                            .flex_col()
                            .when(filtered_count == 0, |col| {
                                let st_start = self.state.clone();
                                col.items_center()
                                    .justify_center()
                                    .py(px(40.0))
                                    .gap(px(12.0))
                                    .child(lucide_icon("tabler/route", px(28.0), p.muted_foreground))
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(p.muted_foreground)
                                            .child(if !running {
                                                cx.t("rules", "startMihomoToLoadTheActiveRules")
                                            } else if searching || type_filter != "all" {
                                                cx.t("rules", "noRulesMatchYourFilters")
                                            } else {
                                                cx.t("rules", "noRoutingRulesReturnedByTheCore")
                                            }),
                                    )
                                    .when(!running && has_profile, |col| {
                                        col.child(
                                            div()
                                                .id("rules-empty-start-core")
                                                .h(px(32.0))
                                                .px(px(14.0))
                                                .rounded(px(8.0))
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
                                                    st_start.update(cx, |s, cx| s.toggle_kernel(cx));
                                                })
                                                .child(lucide_icon("power", px(13.0), p.primary_foreground))
                                                .child(cx.t("dashboard", "startCore")),
                                        )
                                    })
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
                                            list(self.rows.clone(), move |pos, _, _| {
                                        let emoji_paths = emoji_rc.clone();
                                        let idx = indices[pos];
                                        let r = &rules[idx];
                                        let payload_copy = r.payload.clone();
                                        let st_copy = st_list.clone();
                                        let p_c = p_list.clone();
                                        let p_h = p_list.clone();
                                        let p_h2 = p_list.clone();
                                        div()
                                            .id(("rule-row", idx))
                                            .w_full()
                                            .min_h(px(41.0)).py(px(12.0)).line_height(px(16.0))
                                            .border_b_1()
                                            .border_color(p_c.border)
                                            .flex()
                                            .items_center()
                                            .hover(move |st| {
                                                st.bg(crate::theme::mix_hsla(
                                                    p_h.muted,
                                                    0.45,
                                                    p_h.card,
                                                ))
                                            })
                                            .child(
                                                div()
                                                    .w(px(88.0)).flex_shrink_0().px(px(16.0))
                                                    .text_xs()
                                                    .text_color(p_c.muted_foreground)
                                                    .child(format!("{}", idx + 1)),
                                            )
                                            .child(
                                                div()
                                                    .w(gpui::relative(0.22)).flex_shrink_0().px(px(16.0))
                                                    .flex()
                                                    .items_center()
                                                    .overflow_hidden()
                                                    .child(
                                                        div()
                                                            .px(px(8.0))
                                                            .py(px(0.0))
                                                            .rounded(px(4.0))
                                                            .bg(p_c.muted)
                                                            .text_size(px(10.0))
                                                            .font_family("Consolas")
                                                            .text_color(p_c.foreground)
                                                            .child(r.rule_type.clone()),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .id(("rule-copy", idx))
                                                    .px(px(16.0))
                                                    .flex_1()
                                                    .min_w(px(0.0))
                                                    .text_xs()
                                                    .text_color(p_c.foreground)
                                                    .overflow_hidden()
                                                    .cursor_pointer()
                                                    .hover(move |st| st.text_color(p_h2.primary))
                                                    .on_click(move |_, _, cx| {
                                                        if !payload_copy.is_empty() {
                                                            cx.write_to_clipboard(
                                                                gpui::ClipboardItem::new_string(
                                                                    payload_copy.clone(),
                                                                ),
                                                            );
                                                            let copied_lbl = cx.t("connections", "copied");
                                                            st_copy.update(cx, |s, cx| {
                                                                s.push_toast(
                                                                    copied_lbl,
                                                                    ToastKind::Info,
                                                                    cx,
                                                                );
                                                            });
                                                        }
                                                    })
                                                    .child(if r.payload.is_empty() {
                                                        "—".to_string()
                                                    } else {
                                                        r.payload.clone()
                                                    }),
                                            )
                                            .child(
                                                div()
                                                    .w(gpui::relative(0.24)).flex_shrink_0().px(px(16.0))
                                                    .text_xs()
                                                    .font_medium()
                                                    .text_color(p_c.primary)
                                                    .overflow_hidden()
                                                    .child(render_emoji_text(&r.proxy, &emoji_paths, 12.0)),
                                            )
                                            .into_any_element()
                                    })
                                    .size_full()
                                    .pr(px(12.0)),
                                        )
                                        .vertical_scrollbar(&self.rows),
                                )
                            }),
                    ),
            )
            // Scoped Rule Providers Dialog
            .when(providers_open, |el| {
                el.child(render_providers_dialog(self.state.clone(), window, cx))
            })
            // Split Tunneling Dialog
            .when(split_open, |el| {
                el.child(self.render_split_tunneling_dialog(cx))
            })
    }
}

impl RulesPageView {

    fn render_split_tunneling_dialog(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let s = self.state.read(cx);
        let mut route_options = vec!["DIRECT".to_string(), "REJECT".to_string()];
        for g in &s.proxies_ui.groups {
            if !g.hidden
                && !g.name.eq_ignore_ascii_case("GLOBAL")
                && !route_options.iter().any(|existing| existing == &g.name)
            {
                route_options.push(g.name.clone());
            }
        }
        let selected_route = route_options
            .get(self.split_route_idx % route_options.len().max(1))
            .cloned()
            .unwrap_or_else(|| "DIRECT".to_string());

        // Active running processes from live connections for 1-click quick-add chips
        let active_procs: Vec<String> = s
            .connections_ui
            .items
            .iter()
            .map(|c| c.process.clone())
            .filter(|n| !n.is_empty())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .take(12)
            .collect();

        let entries = self.split_entries.clone();

        modal_backdrop("split-tunnel-backdrop", self.state.read(cx).closing_dialog,
                div()
                    .w(px(560.0))
                    .max_w_full()
                    .max_h(px(620.0))
                    .overflow_hidden()
                    .p(px(20.0))
                    .rounded(px(14.0))
                    .bg(p.card)
                    .border_1()
                    .border_color(p.border)
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap(px(14.0))
                    .child(
                        div()
                            .flex()
                            .items_start()
                            .justify_between()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.0))
                                    .child(
                                        div()
                                            .text_base()
                                            .font_semibold()
                                            .text_color(p.foreground)
                                            .child(cx.t("rules", "splitTunnelingTitle")),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(p.muted_foreground)
                                            .child(cx.t("rules", "splitTunnelingDescription")),
                                    ),
                            )
                            .child(
                                div()
                                    .id("split-x")
                                    .flex_shrink_0()
                                    .p(px(6.0))
                                    .rounded(px(6.0))
                                    .cursor_pointer()
                                    .hover(move |st| st.bg(p.muted))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.state.update(cx, |s, cx| {
                                            s.close_active_modal(cx);
                                        });
                                    }))
                                    .child(lucide_icon("x", px(16.0), p.muted_foreground)),
                            ),
                    )
                    // Add custom app row + route selector
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(div().flex_1().min_w(px(0.0)).child(Input::new(&self.split_app_input)))
                                    .child(
                                        div()
                                            .id("split-add-btn")
                                            .flex_shrink_0()
                                            .px(px(14.0))
                                            .py(px(7.0))
                                            .rounded(px(8.0))
                                            .bg(p.primary)
                                            .text_xs()
                                            .font_medium()
                                            .whitespace_nowrap()
                                            .text_color(p.primary_foreground)
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                let val = this.split_app_input.read(cx).value().trim().to_string();
                                                if val.is_empty() {
                                                    return;
                                                }
                                                let rt = if val.contains('\\') || val.contains('/') {
                                                    "PROCESS-PATH".to_string()
                                                } else {
                                                    "PROCESS-NAME".to_string()
                                                };
                                                if let Err(err) = qzyrium_core::rule_editor::validate_rule_payload(&rt, &val) {
                                                    this.state.update(cx, |s, cx| s.push_toast(err, ToastKind::Error, cx));
                                                    return;
                                                }
                                                if let Err(err) = qzyrium_core::rule_editor::validate_rule_proxy(&selected_route) {
                                                    this.state.update(cx, |s, cx| s.push_toast(err, ToastKind::Error, cx));
                                                    return;
                                                }
                                                if !this.split_entries.iter().any(|(existing_rt, p, _)| {
                                                    existing_rt == &rt && p.eq_ignore_ascii_case(&val)
                                                }) {
                                                    this.split_entries.push((rt, val, selected_route.clone()));
                                                }
                                                this.split_app_input.update(cx, |inp, cx| inp.set_value("", window, cx));
                                                cx.notify();
                                            }))
                                            .child(cx.t("rules", "add")),
                                    ),
                            )
                            .child({
                                let many = route_options.len() > 8;
                                let inner = div()
                                    .w_full()
                                    .flex()
                                    .flex_wrap()
                                    .gap(px(5.0))
                                    .children(route_options.iter().enumerate().map(|(i, r)| {
                                        let active = i == (self.split_route_idx % route_options.len().max(1));
                                        div()
                                            .id(("split-route", i))
                                            .px(px(8.0))
                                            .py(px(4.0))
                                            .rounded(px(6.0))
                                            .bg(if active { p.primary.opacity(0.16) } else { p.background })
                                            .border_1()
                                            .border_color(if active { p.primary } else { p.border })
                                            .text_size(px(11.0))
                                            .text_color(if active { p.primary } else { p.foreground })
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.split_route_idx = i;
                                                cx.notify();
                                            }))
                                            .child(crate::components::flag_text(r))
                                    }));
                                if many {
                                    div()
                                        .id("split-route-list-wrap")
                                        .w_full()
                                        .h(px(104.0))
                                        .occlude()
                                        .child(
                                            inner
                                                .h(px(104.0))
                                                .pr(px(10.0))
                                                .overflow_y_scrollbar()
                                                .id("split-route-list"),
                                        )
                                        .into_any_element()
                                } else {
                                    inner.into_any_element()
                                }
                            }),
                    )
                    // Active Processes quick-add chips
                    .when(!active_procs.is_empty(), |col| {
                        let sel_r = route_options
                            .get(self.split_route_idx % route_options.len().max(1))
                            .cloned()
                            .unwrap_or_else(|| "DIRECT".to_string());
                        col.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(5.0))
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(p.muted_foreground)
                                        .child(cx.t("rules", "activeProcesses")),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .gap(px(5.0))
                                        .children(active_procs.into_iter().map(|proc_name| {
                                            let pn = proc_name.clone();
                                            let r_c = sel_r.clone();
                                            div()
                                                .id(SharedString::from(format!("split-chip-{}", proc_name.clone())))
                                                .px(px(8.0))
                                                .py(px(3.0))
                                                .rounded(px(6.0))
                                                .bg(p.muted)
                                                .text_size(px(11.0))
                                                .font_family("Consolas")
                                                .text_color(p.foreground)
                                                .cursor_pointer()
                                                .hover(move |st| st.bg(p.primary.opacity(0.16)).text_color(p.primary))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    if let Err(err) = qzyrium_core::rule_editor::validate_rule_payload("PROCESS-NAME", &pn) {
                                                        this.state.update(cx, |s, cx| s.push_toast(err, ToastKind::Error, cx));
                                                        return;
                                                    }
                                                    if let Err(err) = qzyrium_core::rule_editor::validate_rule_proxy(&r_c) {
                                                        this.state.update(cx, |s, cx| s.push_toast(err, ToastKind::Error, cx));
                                                        return;
                                                    }
                                                    if !this.split_entries.iter().any(|(existing_rt, p, _)| {
                                                        existing_rt == "PROCESS-NAME" && p.eq_ignore_ascii_case(&pn)
                                                    }) {
                                                        this.split_entries.push(("PROCESS-NAME".into(), pn.clone(), r_c.clone()));
                                                        cx.notify();
                                                    }
                                                }))
                                                .child(format!("+ {}", proc_name))
                                        })),
                                ),
                        )
                    })
                    // Configured Apps list
                    .child({
                        let many = entries.len() > 4;
                        let list = div()
                            .w_full()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .when(entries.is_empty(), |c| {
                                c.items_center()
                                    .justify_center()
                                    .py(px(24.0))
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(p.muted_foreground)
                                            .child(cx.t("rules", "noConfiguredApps")),
                                    )
                            })
                            .children(entries.into_iter().enumerate().map(|(idx, (rt, app, route))| {
                                div()
                                    .px(px(10.0))
                                    .py(px(7.0))
                                    .rounded(px(8.0))
                                    .bg(p.background)
                                    .border_1()
                                    .border_color(p.border)
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(10.0))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w(px(0.0))
                                            .overflow_hidden()
                                            .flex()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .flex_shrink_0()
                                                    .text_size(px(10.0))
                                                    .font_family("Consolas")
                                                    .text_color(p.muted_foreground)
                                                    .child(rt),
                                            )
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w(px(0.0))
                                                    .overflow_hidden()
                                                    .whitespace_nowrap()
                                                    .text_xs()
                                                    .font_family("Consolas")
                                                    .text_color(p.foreground)
                                                    .child(app),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .flex()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .px(px(7.0))
                                                    .py(px(2.0))
                                                    .rounded(px(5.0))
                                                    .bg(p.primary.opacity(0.14))
                                                    .text_size(px(11.0))
                                                    .text_color(p.primary)
                                                    .child(crate::components::flag_text(&route)),
                                            )
                                            .child(
                                                div()
                                                    .id(("split-rm", idx))
                                                    .p(px(4.0))
                                                    .rounded(px(4.0))
                                                    .cursor_pointer()
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        if idx < this.split_entries.len() {
                                                            this.split_entries.remove(idx);
                                                            cx.notify();
                                                        }
                                                    }))
                                                    .child(lucide_icon("trash", px(13.0), p.destructive)),
                                            ),
                                    )
                            }));
                        if many {
                            div()
                                .id("split-configured-wrap")
                                .w_full()
                                .h(px(220.0))
                                .occlude()
                                .child(
                                    list.h(px(220.0))
                                        .pr(px(10.0))
                                        .overflow_y_scrollbar()
                                        .id("split-configured-scroll"),
                                )
                                .into_any_element()
                        } else {
                            list.into_any_element()
                        }
                    })
                    // Footer Save / Cancel
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("split-cancel")
                                    .px(px(14.0))
                                    .py(px(7.0))
                                    .rounded(px(8.0))
                                    .bg(p.muted)
                                    .text_xs()
                                    .text_color(p.foreground)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.state.update(cx, |s, cx| {
                                            s.close_active_modal(cx);
                                        });
                                    }))
                                    .child(cx.t("rules", "cancel")),
                            )
                            .child(
                                div()
                                    .id("split-save")
                                    .px(px(16.0))
                                    .py(px(7.0))
                                    .rounded(px(8.0))
                                    .bg(p.primary)
                                    .text_xs()
                                    .font_medium()
                                    .text_color(p.primary_foreground)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let to_save = this.split_entries.clone();
                                        this.state.update(cx, |s, cx| {
                                            s.split_tunnel_open = false;
                                            s.save_split_tunneling_rules(to_save, cx);
                                        });
                                    }))
                                    .child(cx.t("rules", "save")),
                            ),
                    ),
            )
    }
}

fn filtered_indices(rules: &[qzyrium_core::RuleItem], kind: &str, query: &str) -> Vec<usize> {
    rules.iter().enumerate().filter_map(|(i, r)| {
        if kind != "all" && r.rule_type != kind {
            return None;
        }
        if !query.is_empty() {
            let text = format!("{} {} {}", r.rule_type, r.payload, r.proxy);
            if !text.to_ascii_lowercase().contains(query) {
                return None;
            }
        }
        Some(i)
    }).collect()
}

#[test]
fn rule_filters_preserve_snapshot_indices() {
    let rules = [
        ("DOMAIN", "a.example", "DIRECT"),
        ("DOMAIN", "B.example", "Group"),
        ("PROCESS-NAME", "browser", "Group"),
    ].map(|(kind, payload, proxy)| qzyrium_core::RuleItem {
        rule_type: kind.into(), payload: payload.into(), proxy: proxy.into(),
    });
    assert_eq!(filtered_indices(&rules, "all", ""), [0, 1, 2]);
    assert_eq!(filtered_indices(&rules, "all", "group"), [1, 2]);
    assert_eq!(filtered_indices(&rules, "DOMAIN", "b.example group"), [1]);
    assert!(filtered_indices(&rules, "PROCESS-NAME", "example").is_empty());
}
