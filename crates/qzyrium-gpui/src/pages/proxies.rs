//! ProxiesPage ported 1-to-1 from `QzyriumVPN/src/renderer/src/pages/ProxiesPage.tsx`.
//! Includes Global Test All Latency, offline viewing, proper group filtering/ordering,
//! scoped ProvidersDialog, and 2-tab GeoCheck + Custom Endpoints ServiceCheckDialog.

use crate::components::{
    app_tooltip, lucide_icon, modal_backdrop, render_emoji_text, render_latency_spinner,
    render_switch_visual, tour_target_probe,
};
use crate::i18n::ActiveI18n;
use crate::state::{AppState, CoreState, ProxySortMode, ServiceCheckTab, TunnelMode};
use crate::components::{page_heading, page_spacing};
use crate::theme::{ActiveQzyriumPalette, QzyriumPalette};
use gpui::{
    App, Context, Entity, InteractiveElement, IntoElement, ObjectFit, ParentElement,
    Render, SharedString, StatefulInteractiveElement, Styled, StyledImage, Subscription, Window,
    div, img, prelude::FluentBuilder as _, px, list, ListAlignment, ListState,
};
use gpui_component::StyledExt;
use gpui_component::input::{Input, InputState};
use gpui_component::scroll::ScrollableElement as _;
use std::collections::{HashMap, HashSet};
use std::time::Instant;
use crate::components::{cubic_bezier, reduced_motion, rotating_icon};

#[derive(Clone)]
enum ProxyListRow {
    GroupHeader {
        name: String,
        group_type: String,
        now: String,
        icon: Option<String>,
        expanded: bool,
        empty: bool,
        rotation: f32,
        is_testing: bool,
    },
    NodeRow {
        group_name: String,
        first: bool,
        last: bool,
        opacity: f32,
        active_node: String,
        nodes: Vec<String>,
    },
}

pub struct ProxiesPageView {
    state: Entity<AppState>,
    search_input: Entity<InputState>,
    list: ListState,
    layout: Vec<(bool, bool, usize)>,
    last_columns: usize,
    anim_start: Instant,
    hovered_node: Option<SharedString>,
    leaving_node: Option<(SharedString, Instant)>,
    expansion: HashMap<String, (bool, Instant)>,
    testing: HashSet<String>,
    results: HashMap<String, Instant>,
    _subs: Vec<Subscription>,
}

impl ProxiesPageView {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let placeholder = cx.t("proxies", "searchProxyNodes");
        let query = state.read(cx).proxies_ui.search_query.clone();
        let (search_input, sub1) = super::search_field(
            &state, placeholder, &query, |s, q| s.proxies_ui.search_query = q, window, cx,
        );
        let sub2 = cx.observe(&state, |_, _, cx| cx.notify());
        Self {
            state,
            search_input,
            list: ListState::new(0, ListAlignment::Top, px(160.0)).measure_all(),
            layout: Vec::new(),
            last_columns: 0,
            anim_start: Instant::now(),
            hovered_node: None,
            leaving_node: None,
            expansion: HashMap::new(),
            testing: HashSet::new(),
            results: HashMap::new(),
            _subs: vec![sub1, sub2],
        }
    }

    pub fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = gpui::Focusable::focus_handle(self.search_input.read(cx), cx);
        window.focus(&handle, cx);
    }
}

impl Render for ProxiesPageView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (padding, gap) = page_spacing(window);
        let p = cx.palette().clone();
        let s = self.state.read(cx);
        let running = s.core_status == CoreState::Running;
        let mode = s.mode;
        let active_display_mode = s
            .active_profile()
            .and_then(|prof| prof.display_mode.clone())
            .unwrap_or_else(|| "full".to_string());
        let protocols_hidden = s
            .active_profile()
            .and_then(|prof| prof.protocols_hidden)
            .unwrap_or(false);

        let search_query = s.proxies_ui.search_query.trim().to_ascii_lowercase();
        let sort_mode = s.proxies_ui.sort_mode;
        let only_available = s.proxies_ui.only_available;
        let testing_all = s.proxies_ui.testing_all;

        let mut visible_groups: Vec<&qzyrium_core::ProxyGroup> = s
            .proxies_ui
            .groups
            .iter()
            .filter(|g| {
                if g.hidden {
                    return false;
                }
                if g.name.eq_ignore_ascii_case("DIRECT") || g.name.eq_ignore_ascii_case("REJECT") {
                    return false;
                }
                if g.name.eq_ignore_ascii_case("GLOBAL") && mode != TunnelMode::Global {
                    return false;
                }
                true
            })
            .collect();

        if active_display_mode == "single" && visible_groups.len() > 1 {
            visible_groups.truncate(1);
        }

        let has_groups = !visible_groups.is_empty();
        let all_expanded = has_groups
            && visible_groups
                .iter()
                .all(|g| s.proxies_ui.expanded_groups.contains(&g.name));

        // Adaptive column count for small, standard, and large screens (1..4 columns).
        let vp_w = window.viewport_size().width;
        let columns: usize = if vp_w >= px(1620.0) {
            4
        } else if vp_w >= px(1180.0) {
            3
        } else if vp_w >= px(640.0) {
            2
        } else {
            1
        };
        let mut layout = Vec::with_capacity(visible_groups.len());
        let animate = window.is_window_active() && !reduced_motion();
        let now = Instant::now();
        self.expansion.retain(|name, _| visible_groups.iter().any(|g| &g.name == name));
        let mut rows: Vec<ProxyListRow> = Vec::with_capacity(visible_groups.len() * 4);
        for group in &visible_groups {
            let group_matches_query = !search_query.is_empty()
                && group.name.to_ascii_lowercase().contains(&search_query);

            let mut filtered_nodes: Vec<String> = group
                .all
                .iter()
                .filter(|name| {
                    if !search_query.is_empty()
                        && !group_matches_query
                        && !name.to_ascii_lowercase().contains(&search_query)
                    {
                        return false;
                    }
                    if only_available {
                        matches!(s.proxies_ui.delays.get(*name).copied(), Some(d) if d > 0)
                    } else {
                        true
                    }
                })
                .cloned()
                .collect();

            if filtered_nodes.is_empty() && (!search_query.is_empty() || only_available) {
                continue;
            }

            match sort_mode {
                ProxySortMode::Name => {
                    filtered_nodes.sort_by_key(|name| name.to_lowercase());
                }
                ProxySortMode::Latency => {
                    filtered_nodes.sort_by_key(|name| {
                        let d = match s.proxies_ui.delays.get(name).copied() {
                            Some(d) if d > 0 => d,
                            None => 999_998,
                            Some(_) => 999_999,
                        };
                        (d, name.to_lowercase())
                    });
                }
                ProxySortMode::Default => {}
            }

            let is_expanded =
                !search_query.is_empty() || s.proxies_ui.expanded_groups.contains(&group.name);
            let is_testing = s.proxies_ui.testing_groups.contains(&group.name);

            // Track transitions by group so virtualized rows do not replay when scrolling.
            let elapsed = match self.expansion.get_mut(&group.name) {
                Some((expanded, start)) => {
                    if *expanded != is_expanded {
                        *expanded = is_expanded;
                        *start = now;
                    }
                    now.duration_since(*start).as_secs_f32()
                }
                None => {
                    let settled = now
                        .checked_sub(std::time::Duration::from_secs(1))
                        .unwrap_or(now);
                    self.expansion.insert(group.name.clone(), (is_expanded, settled));
                    1.0
                }
            };
            let (rotation, opacity) = if animate && elapsed < 0.2 {
                window.request_animation_frame();
                let t = cubic_bezier(elapsed / 0.2, 0.4, 0.0, 0.2, 1.0);
                (if is_expanded { t } else { 1.0 - t }, cubic_bezier((elapsed / 0.18).min(1.0), 0.0, 0.0, 0.58, 1.0))
            } else {
                (if is_expanded { 1.0 } else { 0.0 }, 1.0)
            };
            rows.push(ProxyListRow::GroupHeader {
                name: group.name.clone(),
                group_type: group.group_type.clone(),
                now: group.now.clone(),
                icon: group.icon.clone(),
                expanded: is_expanded,
                empty: filtered_nodes.is_empty(),
                rotation,
                is_testing,
            });

            let header_index = rows.len() - 1;
            if is_expanded {
                let total_chunks = filtered_nodes.len().div_ceil(columns);
                for (chunk_idx, chunk) in filtered_nodes.chunks(columns).enumerate() {
                    rows.push(ProxyListRow::NodeRow {
                        first: chunk_idx == 0,
                        last: chunk_idx + 1 == total_chunks,
                        opacity,
                        group_name: group.name.clone(),
                        active_node: group.now.clone(),
                        nodes: chunk.to_vec(),
                    });
                }
            }
            layout.push((is_expanded, filtered_nodes.is_empty(), rows.len() - header_index - 1));
        }
        if self.layout != layout || self.last_columns != columns {
            let count = self.list.item_count();
            if count < rows.len() {
                self.list.splice(count..count, rows.len() - count);
            } else if count > rows.len() {
                self.list.splice(rows.len()..count, 0);
            }
            self.list.remeasure_items(0..rows.len());
            self.layout = layout;
            self.last_columns = columns;
        }

        for name in self.testing.difference(&s.proxies_ui.testing_nodes) {
            self.results.insert(name.clone(), now);
        }
        if self.testing != s.proxies_ui.testing_nodes {
            self.testing.clone_from(&s.proxies_ui.testing_nodes);
        }
        self.results.retain(|_, start| animate && now.duration_since(*start).as_millis() < 150);
        if !self.results.is_empty() {
            window.request_animation_frame();
        }
        let result_opacity = self.results.iter().map(|(name, start)| {
            (name.clone(), cubic_bezier(now.duration_since(*start).as_secs_f32() / 0.15, 0.0, 0.0, 0.58, 1.0))
        }).collect::<HashMap<_, _>>();
        let providers_open = s.proxies_ui.providers_open;
        let service_check_node = s.proxies_ui.service_check_node.clone();
        let tour_open = s.tour_open;
        let any_testing = testing_all
            || !s.proxies_ui.testing_groups.is_empty()
            || !s.proxies_ui.testing_nodes.is_empty();
        let (spin_phase, border_pulse) = if any_testing && animate {
            let entity = cx.entity().clone();
            window.on_next_frame(move |_, cx| {
                entity.update(cx, |_, cx| cx.notify());
            });
            let t = self.anim_start.elapsed().as_secs_f32();
            let phase = (t / 0.8) * std::f32::consts::TAU;
            let pulse = 0.65 * (0.25 + 0.70 * cubic_bezier(1.0 - ((t % 1.6) / 0.8 - 1.0).abs(), 0.42, 0.0, 0.58, 1.0));
            (phase, pulse)
        } else {
            (0.0_f32, 0.5_f32)
        };

        let title = cx.t("proxies", "proxies");
        let testing_lbl: SharedString = cx.t("proxies", "testing").into();
        let test_all_lbl = if testing_all {
            cx.t("proxies", "testing")
        } else {
            cx.t("proxies", "testLatency")
        };
        let providers_lbl = cx.t("common", "proxyProviders");
        let expand_toggle_lbl = if all_expanded {
            cx.t("proxies", "collapseAll")
        } else {
            cx.t("proxies", "expandAll")
        };
        let only_avail_lbl = cx.t("proxies", "onlyAvailable");
        let sort_lbl = match sort_mode {
            ProxySortMode::Default => cx.t("proxies", "sortDefault"),
            ProxySortMode::Latency => cx.t("proxies", "sortLatency"),
            ProxySortMode::Name => cx.t("proxies", "sortName"),
        };

        let st_test_all = self.state.clone();
        let st_prov = self.state.clone();
        let st_exp_toggle = self.state.clone();
        let st_sort = self.state.clone();
        let st_avail = self.state.clone();
        let st_clear = self.state.clone();
        let clear_input = self.search_input.clone();

        let page = cx.entity();
        let hovered = self.hovered_node.clone();
        let leaving = self.leaving_node.as_ref().and_then(|(id, start)| {
            let t = now.duration_since(*start).as_secs_f32() / 0.2;
            (animate && t < 1.).then(|| (id.clone(), t))
        });
        if leaving.is_some() {
            window.request_animation_frame();
        } else {
            self.leaving_node = None;
        }
        let no_matches = has_groups && rows.is_empty();
        let state_for_list = self.state.clone();
        let p_list = p.clone();
        let timeout_lbl: SharedString = cx.t("proxies", "timeout").into();
        let test_group_lbl: SharedString = cx.t("proxies", "testGroup").into();
        let active_node_lbl: SharedString = cx.t("proxies", "activeNode").into();
        let offline_hint = cx.t("proxies", "offlineSelectionHint");
        let latency_offline_hint = cx.t("proxies", "latencyRequiresConnection");

        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .p(padding)
            .gap(gap)
            // Header: h1 + offline indicator left | [Providers -> Test Latency] right
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(tour_target_probe("proxies", tour_open))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(page_heading(title, &p))
                            .when(!running && has_groups, |row| {
                                row.child(
                                    div()
                                        .id("proxies-offline-warn")
                                        .p(px(2.0))
                                        .rounded_full()
                                        .cursor_pointer()
                                        .tooltip(app_tooltip(offline_hint.clone()))
                                        .child(lucide_icon("circle-alert", px(16.0), p.warning)),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_end()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("proxies-providers-btn")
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
                                        st_prov.update(cx, |s, cx| {
                                            s.open_providers_dialog(true, cx);
                                        });
                                    })
                                    .child(lucide_icon("layers", px(14.0), p.muted_foreground))
                                    .child(providers_lbl),
                            )
                            .child(
                                div()
                                    .id("proxies-test-all-btn")
                                    .h(px(32.0))
                                    .px(px(11.0))
                                    .rounded(px(8.0))
                                    .bg(p.card.opacity(0.90))
                                    .border_1()
                                    .border_color(if testing_all {
                                        p.primary.opacity(border_pulse)
                                    } else {
                                        p.border
                                    })
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .flex_shrink_0()
                                    .whitespace_nowrap()
                                    .text_xs()
                                    .font_medium()
                                    .text_color(p.foreground)
                                    .when(running && has_groups, |b| b.cursor_pointer())
                                    .when(!running, |b| {
                                        b.tooltip(app_tooltip(latency_offline_hint.clone()))
                                    })
                                    .when(!running || !has_groups, |b| b.opacity(0.55))
                                    .when(testing_all, |b| b.opacity(0.8))
                                    .when(running && has_groups && !testing_all, |b| {
                                        b.hover(move |st| st.bg(p.muted))
                                    })
                                    .on_click(move |_, _, cx| {
                                        if !running || !has_groups {
                                            return;
                                        }
                                        st_test_all.update(cx, |s, cx| {
                                            s.test_all_proxies_delay(cx);
                                        });
                                    })
                                    .child(lucide_icon(
                                        "tabler/brand-speedtest",
                                        px(15.0),
                                        p.muted_foreground,
                                    ))
                                    .child(test_all_lbl),
                            ),
                    ),
            )
            // Toolbar: Adaptive Search left | [Sort -> Expand/Collapse -> Only Available switch] right
            // Hidden when no proxy groups exist, matching Electron ProxiesPage.tsx (`groupNames.length > 0`).
            .when(has_groups, |page| {
                page.child(
                    div()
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
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .rounded(px(8.0))
                                        .bg(p.card.opacity(0.92))
                                        .child(Input::new(&self.search_input)),
                                )
                                .when(!search_query.is_empty(), |row| {
                                    row.child(
                                        div()
                                            .id("proxies-clear-search")
                                            .size(px(32.0))
                                            .rounded(px(8.0))
                                            .bg(p.card.opacity(0.90))
                                            .border_1()
                                            .border_color(p.border)
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .flex_shrink_0()
                                            .cursor_pointer()
                                            .hover(move |st| st.bg(p.muted))
                                            .on_click(move |_, window, cx| {
                                                clear_input.update(cx, |inp, cx| {
                                                    inp.set_value("", window, cx);
                                                });
                                                st_clear.update(cx, |s, cx| {
                                                    s.proxies_ui.search_query.clear();
                                                    cx.notify();
                                                });
                                            })
                                            .child(lucide_icon("x", px(14.0), p.muted_foreground)),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .justify_end()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .id("proxies-sort-btn")
                                        .h(px(32.0))
                                        .px(px(10.0))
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
                                            st_sort.update(cx, |s, cx| {
                                                s.proxies_ui.sort_mode =
                                                    s.proxies_ui.sort_mode.next();
                                                cx.notify();
                                            });
                                        })
                                        .child(lucide_icon(
                                            "arrow-up-down",
                                            px(13.0),
                                            p.muted_foreground,
                                        ))
                                        .child(sort_lbl),
                                )
                                .child(
                                    div()
                                        .id("proxies-expand-toggle")
                                        .h(px(32.0))
                                        .px(px(10.0))
                                        .rounded(px(8.0))
                                        .bg(p.card.opacity(0.90))
                                        .border_1()
                                        .border_color(p.border)
                                        .flex()
                                        .items_center()
                                        .gap(px(5.0))
                                        .flex_shrink_0()
                                        .whitespace_nowrap()
                                        .text_xs()
                                        .text_color(p.muted_foreground)
                                        .cursor_pointer()
                                        .hover(move |st| st.bg(p.muted).text_color(p.foreground))
                                        .on_click(move |_, _, cx| {
                                            st_exp_toggle.update(cx, |s, cx| {
                                                if all_expanded {
                                                    s.proxies_ui.expanded_groups.clear();
                                                } else {
                                                    for g in &s.proxies_ui.groups {
                                                        s.proxies_ui
                                                            .expanded_groups
                                                            .insert(g.name.clone());
                                                    }
                                                }
                                                cx.notify();
                                            });
                                        })
                                        .child(lucide_icon(
                                            if all_expanded {
                                                "chevrons-down-up"
                                            } else {
                                                "chevrons-up-down"
                                            },
                                            px(13.0),
                                            p.muted_foreground,
                                        ))
                                        .child(expand_toggle_lbl),
                                )
                                .child({
                                    let p_av = p.clone();
                                    div()
                                        .id("proxies-avail-toggle")
                                        .h(px(32.0))
                                        .px(px(10.0))
                                        .rounded(px(8.0))
                                        .bg(p.card.opacity(0.92))
                                        .border_1()
                                        .border_color(if only_available {
                                            p.primary.opacity(0.55)
                                        } else {
                                            p.border
                                        })
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .flex_shrink_0()
                                        .whitespace_nowrap()
                                        .cursor_pointer()
                                        .hover(move |st| st.bg(p_av.muted))
                                        .on_click(move |_, _, cx| {
                                            st_avail.update(cx, |s, cx| {
                                                s.proxies_ui.only_available =
                                                    !s.proxies_ui.only_available;
                                                cx.notify();
                                            });
                                        })
                                        .child(render_switch_visual(only_available, &p))
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(if only_available {
                                                    p.foreground
                                                } else {
                                                    p.muted_foreground
                                                })
                                                .child(only_avail_lbl),
                                        )
                                }),
                        ),
                )
            })
            // Virtualized Proxy Groups & 50/50 2-column Node Grid
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.0))
                    .flex()
                    .flex_col()
                    .when(!has_groups, |el| {
                        let st_go_profiles = self.state.clone();
                        let has_any_profile = !self.state.read(cx).profiles_ui.items.is_empty();
                        el.items_center()
                            .justify_center()
                            .p(px(32.0))
                            .rounded(px(12.0))
                            .bg(p.card)
                            .border_1()
                            .border_color(p.border)
                            .gap(px(12.0))
                            .child(
                                div()
                                    .size(px(48.0))
                                    .rounded_full()
                                    .bg(p.muted.opacity(0.6))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(lucide_icon("tabler/server-2", px(24.0), p.muted_foreground)),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .font_medium()
                                    .text_color(p.foreground)
                                    .child(cx.t("proxies", "noProxyNodesAvailable")),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(p.muted_foreground)
                                    .child(cx.t(
                                        "proxies",
                                        "importASubscriptionInTheProfilesTabToPopulateProxyNodes",
                                    )),
                            )
                            .child(
                                div()
                                    .id("proxies-empty-go-profiles")
                                    .mt(px(4.0))
                                    .h(px(34.0))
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
                                        st_go_profiles.update(cx, |s, cx| {
                                            if !has_any_profile {
                                                s.profiles_ui.add_dialog_open = true;
                                            }
                                            s.set_tab(crate::state::NavTab::Profiles, cx);
                                            cx.notify();
                                        });
                                    })
                                    .child(lucide_icon(
                                        if has_any_profile { "tabler/files" } else { "plus" },
                                        px(14.0),
                                        p.primary_foreground,
                                    ))
                                    .child(if has_any_profile {
                                        cx.t("common", "profiles")
                                    } else {
                                        cx.t("profiles", "addSubscription")
                                    }),
                            )
                    })
                    .when(no_matches, |el| {
                        el.items_center()
                            .justify_center()
                            .p(px(32.0))
                            .gap(px(12.0))
                            .bg(p.card)
                            .rounded(px(12.0))
                            .border_1()
                            .border_color(p.border)
                            .child(
                                div()
                                    .size(px(48.0))
                                    .rounded_full()
                                    .bg(p.muted.opacity(0.6))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(lucide_icon("tabler/server-2", px(24.0), p.muted_foreground)),
                            )
                            .child(div().text_xs().text_color(p.muted_foreground)
                                .child(cx.t("proxies", "noProxyNodesMatchYourSearch")))
                    })
                    .when(has_groups && !no_matches, |el| {
                        el.child(
                            div()
                                .relative()
                                .flex_1()
                                .min_h(px(0.0))
                                .w_full()
                                .overflow_hidden()
                                .child(
                                    list(self.list.clone(), move |idx, _win, cx| {
                                let st_read = state_for_list.read(cx);
                                    match &rows[idx] {
                                        ProxyListRow::GroupHeader {
                                            name,
                                            group_type,
                                            now,
                                            icon,
                                            expanded, empty, rotation,
                                            is_testing,
                                        } => {
                                            let gname_toggle = name.clone();
                                            let gname_test = name.clone();
                                            let st_toggle = state_for_list.clone();
                                            let st_test = state_for_list.clone();
                                            let p_c = p_list.clone();
                                            let group_icon_path = icon.as_deref().and_then(|u| {
                                                st_read.profiles_ui.logo_paths.get(u).cloned()
                                            });

                                            div()
                                                    .id(("proxy-grp-row", idx))
                                                    .w_full()
                                                    .when(!*expanded || *empty, |row| row.pb(px(10.0)))
                                                    .child(
                                                        div()
                                                            .id(SharedString::from(format!(
                                                                "proxy-group-hdr-{}",
                                                                name
                                                            )))
                                                            .w_full()
                                                            .h(px(74.0))
                                                            .px(px(16.0))
                                                            .rounded(px(12.0))
                                                            .when(*expanded, |h| h.rounded_bl(px(0.)).rounded_br(px(0.)))
                                                            .border_1()
                                                            .border_color(p_c.border.opacity(0.7))
                                                            .bg(p_c.card)
                                                            .flex()
                                                            .items_center()
                                                            .justify_between()
                                                            .gap(px(12.0))
                                                            .cursor_pointer()
                                                            .hover(move |st| {
                                                                st.bg(crate::theme::mix_hsla(
                                                                    p_c.muted,
                                                                    0.55,
                                                                    p_c.card,
                                                                ))
                                                                .border_color(p_c.border)
                                                            })
                                                            .on_click(move |_, _, cx| {
                                                                st_toggle.update(cx, |s, cx| {
                                                                    if s.proxies_ui
                                                                        .expanded_groups
                                                                        .contains(&gname_toggle)
                                                                    {
                                                                        s.proxies_ui
                                                                            .expanded_groups
                                                                            .remove(&gname_toggle);
                                                                    } else {
                                                                        s.proxies_ui
                                                                            .expanded_groups
                                                                            .insert(
                                                                                gname_toggle.clone(),
                                                                            );
                                                                    }
                                                                    cx.notify();
                                                                });
                                                            })
                                                            .child(
                                                                div()
                                                                    .flex_1()
                                                                    .min_w(px(0.0))
                                                                    .flex()
                                                                    .items_center()
                                                                    .gap(px(12.0))
                                                                    .child(if let Some(ip) = group_icon_path {
                                                                        div()
                                                                            .size(px(40.0))
                                                                            .rounded(px(10.0))
                                                                            .overflow_hidden()
                                                                            .flex_shrink_0()
                                                                            .flex()
                                                                            .items_center()
                                                                            .justify_center()
                                                                            .child(
                                                                                img(ip)
                                                                                    .size(px(40.0))
                                                                                    .rounded(px(10.0))
                                                                                    .object_fit(ObjectFit::Contain),
                                                                            )
                                                                            .into_any_element()
                                                                    } else {
                                                                        div()
                                                                            .size(px(40.0))
                                                                            .rounded(px(10.0))
                                                                            .bg(p_c.muted)
                                                                            .flex_shrink_0()
                                                                            .flex()
                                                                            .items_center()
                                                                            .justify_center()
                                                                            .child(lucide_icon(
                                                                                "server",
                                                                                px(18.0),
                                                                                p_c.muted_foreground,
                                                                            ))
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
                                                                                    .flex()
                                                                                    .items_center()
                                                                                    .gap(px(8.0))
                                                                                    .child(
                                                                                        div()
                                                                                            .text_sm()
                                                                                            .font_semibold()
                                                                                            .text_color(
                                                                                                p_c.foreground,
                                                                                            )
                                                                                            .overflow_hidden()
                                                                                            .child(render_emoji_text(
                                                                                                name,
                                                                                                &st_read.emoji_paths,
                                                                                                14.0,
                                                                                            )),
                                                                                    )
                                                                                    .child(
                                                                                        div()
                                                                                            .text_size(px(
                                                                                                11.0,
                                                                                            ))
                                                                                            .font_family(
                                                                                                "Consolas",
                                                                                            )
                                                                                            .text_color(
                                                                                                p_c.muted_foreground,
                                                                                            )
                                                                                            .child(
                                                                                                group_type.clone(),
                                                                                            ),
                                                                                    ),
                                                                            )
                                                                            .when(
                                                                                !now.is_empty(),
                                                                                |col| {
                                                                                    col.child(
                                                                                        div()
                                                                                            .flex()
                                                                                            .items_center()
                                                                                            .gap(px(4.0))
                                                                                            .min_w(px(0.0))
                                                                                            .child(
                                                                                                div()
                                                                                                    .text_size(px(11.0))
                                                                                                    .text_color(p_c.muted_foreground)
                                                                                                    .flex_shrink_0()
                                                                                                    .child(format!("{}:", active_node_lbl)),
                                                                                            )
                                                                                            .child(
                                                                                                div()
                                                                                                    .text_size(px(11.0))
                                                                                                    .font_medium()
                                                                                                    .text_color(p_c.foreground)
                                                                                                    .overflow_hidden()
                                                                                                    .child(render_emoji_text(
                                                                                                        now,
                                                                                                        &st_read.emoji_paths,
                                                                                                        12.0,
                                                                                                    )),
                                                                                            ),
                                                                                    )
                                                                                },
                                                                            ),
                                                                    ),
                                                            )
                                                            .child({
                                                                let p_h = p_c.clone();
                                                                let grp_busy = *is_testing || testing_all;
                                                                let disabled = grp_busy || *empty;
                                                                div()
                                                                    .flex()
                                                                    .items_center()
                                                                    .gap(px(8.0))
                                                                    .when(running, |row| {
                                                                        row.child(
                                                                            div()
                                                                                .id(SharedString::from(
                                                                                    format!(
                                                                                        "test-group-{}",
                                                                                        gname_test
                                                                                    ),
                                                                                ))
                                                                                .px(px(10.0))
                                                                                .h(px(32.0))
                                                                                .rounded(px(6.0))
                                                                                .border_1()
                                                                                .border_color(if grp_busy {
                                                                                    p_c.primary.opacity(border_pulse)
                                                                                } else {
                                                                                    gpui::transparent_black()
                                                                                })
                                                                                .flex()
                                                                                .items_center()
                                                                                .gap(px(6.0))
                                                                                .text_size(px(12.0))
                                                                                .text_color(p_c.muted_foreground)
                                                                                .when(grp_busy, |b| b.opacity(0.8))
                                                                                .when(!disabled, |b| {
                                                                                    b.cursor_pointer()
                                                                                        .hover(move |st| {
                                                                                            st.bg(p_h.muted)
                                                                                                .text_color(p_h.foreground)
                                                                                        })
                                                                                })
                                                                                .on_click(
                                                                                    move |_, _, cx| {
                                                                                        cx.stop_propagation();
                                                                                        if !disabled {
                                                                                            st_test.update(
                                                                                                cx,
                                                                                                |s, cx| {
                                                                                                    s.test_group_delay(
                                                                                                        gname_test.clone(),
                                                                                                        cx,
                                                                                                    );
                                                                                                },
                                                                                            );
                                                                                        }
                                                                                    },
                                                                                )
                                                                                .child(lucide_icon(
                                                                                    "tabler/brand-speedtest",
                                                                                    px(15.0),
                                                                                    p_c.muted_foreground,
                                                                                ))
                                                                                .child(if grp_busy {
                                                                                    testing_lbl.clone()
                                                                                } else {
                                                                                    test_group_lbl.clone()
                                                                                }),
                                                                        )
                                                                    })
                                                                    .child(gpui::svg()
                                                                        .path("icons/chevron-down.svg")
                                                                        .size(px(16.0))
                                                                        .text_color(p_c.muted_foreground)
                                                                        .with_transformation(gpui::Transformation::rotate(
                                                                            gpui::radians(*rotation * std::f32::consts::PI)
                                                                        )))
                                                            }),
                                                    )
                                                    .when(*expanded && *empty, |row| row.child(
                                                        div().w_full().py(px(24.)).text_center().text_xs()
                                                            .bg(p_c.card).text_color(p_c.muted_foreground)
                                                            .border_l_1().border_r_1().border_b_1().border_color(p_c.border.opacity(0.7))
                                                            .rounded_bl(px(12.)).rounded_br(px(12.))
                                                            .child(cx.t("proxies", if running { "noProxyNodesMatchYourSearch" } else { "noCachedNodes" }))
                                                    ))
                                                    .into_any_element()
                                        }
                                        ProxyListRow::NodeRow {
                                            first,
                                            last,
                                            opacity,
                                            group_name,
                                            active_node,
                                            nodes,
                                        } => {
                                            let col_w = gpui::relative(1.0 / columns as f32);
                                            let mut cells = Vec::with_capacity(columns);
                                            for col_idx in 0..columns {
                                                let cell = if let Some(nname) = nodes.get(col_idx) {
                                                    render_proxy_node_card(
                                                        &p_list,
                                                        state_for_list.clone(),
                                                        st_read,
                                                        group_name,
                                                        active_node,
                                                        nname,
                                                        running,
                                                        protocols_hidden,
                                                        &timeout_lbl,
                                                        cx,
                                                        &result_opacity,
                                                        page.clone(),
                                                        hovered.as_ref(),
                                                        leaving.as_ref(),
                                                        spin_phase,
                                                        border_pulse,
                                                    )
                                                    .into_any_element()
                                                } else {
                                                    div().w_full().into_any_element()
                                                };
                                                cells.push(
                                                    div()
                                                        .w(col_w)
                                                        .min_w(px(0.0))
                                                        .when(col_idx > 0, |c| c.pl(px(4.0)))
                                                        .when(col_idx + 1 < columns, |c| c.pr(px(4.0)))
                                                        .child(cell),
                                                );
                                            }

                                            div()
                                                .id(("proxy-pair-row", idx))
                                                .w_full()
                                                .when(*last, |row| row.pb(px(10.0)))
                                                .child(
                                                    div()
                                                        .w_full()
                                                        .bg(p_list.card)
                                                        .border_l_1()
                                                        .border_r_1()
                                                        .border_color(p_list.border.opacity(0.7))
                                                        .when(*last, |row| {
                                                            row.border_b_1()
                                                                .rounded_bl(px(12.))
                                                                .rounded_br(px(12.))
                                                        })
                                                        .child(
                                                            div()
                                                                .relative()
                                                                .w_full()
                                                                .opacity(*opacity)
                                                                .top(px(4.0 * (1.0 - *opacity)))
                                                                .bg(p_list.background.opacity(0.3))
                                                                .when(*last, |row| {
                                                                    row.rounded_bl(px(12.))
                                                                        .rounded_br(px(12.))
                                                                })
                                                                .px(px(14.))
                                                                .pt(px(if *first { 10. } else { 0. }))
                                                                .pb(px(if *last { 12. } else { 6. }))
                                                                .flex()
                                                                .children(cells),
                                                        ),
                                                )
                                                .into_any_element()
                                        }
                                    }
                            })
                            .size_full()
                            .pr(px(14.0)),
                                )
                                .vertical_scrollbar(&self.list),
                        )
                    }),
            )
            // Providers Dialog (scoped Proxy vs Rule)
            .when(providers_open, |el| {
                el.child(render_providers_dialog(self.state.clone(), window, cx))
            })
            // 2-Tab Service Check Dialog (GeoCheck + Custom Endpoints)
            .when_some(service_check_node, |el, node| {
                el.child(render_service_check_dialog(self.state.clone(), node, cx))
            })
    }
}

#[allow(clippy::too_many_arguments)]
fn render_proxy_node_card(
    p: &QzyriumPalette,
    state_entity: Entity<AppState>,
    st_read: &AppState,
    group_name: &str,
    active_node: &str,
    node_name: &str,
    running: bool,
    protocols_hidden: bool,
    timeout_lbl: &str,
    cx: &App,
    result_opacity: &HashMap<String, f32>,
    page: Entity<ProxiesPageView>,
    hovered: Option<&SharedString>,
    leaving: Option<&(SharedString, f32)>,
    spin_phase: f32,
    border_pulse: f32,
) -> impl IntoElement {
    let is_selected = active_node == node_name;
    let node_meta = st_read.proxies_ui.nodes.get(node_name);
    let group_meta = st_read
        .proxies_ui
        .groups
        .iter()
        .find(|g| g.name == node_name);
    let node_type = node_meta
        .map(|n| n.node_type.clone())
        .or_else(|| group_meta.map(|g| g.group_type.clone()))
        .unwrap_or_default();
    let node_icon_path = node_meta
        .and_then(|n| n.icon.as_deref())
        .or_else(|| group_meta.and_then(|g| g.icon.as_deref()))
        .map(str::trim)
        .and_then(|u| st_read.profiles_ui.logo_paths.get(u).cloned());
    let is_builtin = matches!(
        node_name.to_ascii_uppercase().as_str(),
        "DIRECT" | "REJECT" | "REJECT-DROP" | "REJECTDROP" | "PASS" | "COMPATIBLE"
    ) || matches!(
        node_type.to_ascii_lowercase().as_str(),
        "direct" | "reject" | "reject-drop" | "rejectdrop" | "pass" | "compatible"
    );
    let is_nested_group = group_meta.is_some()
        || matches!(
            node_type.to_ascii_lowercase().as_str(),
            "selector" | "select" | "urltest" | "url-test" | "fallback" | "loadbalance" | "load-balance" | "relay"
        );
    let delay = st_read.proxies_ui.delays.get(node_name).copied();
    let is_testing = st_read.proxies_ui.testing_nodes.contains(node_name);

    let gname_sel = group_name.to_string();
    let nname_sel = node_name.to_string();
    let nname_ping = node_name.to_string();
    let nname_svc = node_name.to_string();
    let st_sel = state_entity.clone();
    let st_ping = state_entity.clone();
    let st_svc = state_entity;
    let p_c = p.clone();
    let p_h = p.clone();

    let id = SharedString::from(format!("proxy-node-{}:{}", group_name, node_name));
    let show_services = running && node_meta.is_some() && !is_builtin && !is_nested_group;
    let _ = (page, hovered, leaving);
    div()
        .id(id)
        .group("proxy-node")
        .w_full()
        .min_w(px(0.0))
        .h(px(56.0))
        .px(px(10.0))
        .rounded(px(8.0))
        .bg(if is_selected {
            crate::theme::mix_hsla(p_c.primary, 0.16, p_c.card)
        } else {
            p_c.card
        })
        .border_1()
        .border_color(if is_selected { p_c.primary } else { p_c.border.opacity(0.75) })
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .cursor_pointer()
        .when(is_selected, |card| {
            let p_sel = p_h.clone();
            card.hover(move |st| {
                st.bg(crate::theme::mix_hsla(p_sel.primary, 0.22, p_sel.card))
            })
        })
        .when(!is_selected, |card| card.hover(move |st| {
            st.bg(crate::theme::mix_hsla(p_h.muted, 0.72, p_h.card))
                .border_color(p_h.border)
        }))
        .on_click(move |_, _, cx| {
            st_sel.update(cx, |s, cx| {
                s.select_proxy(gname_sel.clone(), nname_sel.clone(), cx);
            });
        })
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .items_center()
                .gap(px(10.0))
                .when_some(node_icon_path, |r, ip| {
                    r.child(
                        img(ip)
                            .size(px(18.0))
                            .rounded(px(4.0))
                            .flex_shrink_0()
                            .object_fit(ObjectFit::Contain),
                    )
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
                                .w_full()
                                .min_w(px(0.0))
                                .text_xs()
                                .font_medium()
                                .text_color(p_c.foreground)
                                .overflow_hidden()
                                .child(render_emoji_text(node_name, &st_read.emoji_paths, 14.0)),
                        )
                        .when(!protocols_hidden && !node_type.is_empty(), |col| {
                            col.child(
                                div()
                                    .text_size(px(11.0))
                                    .font_family("Consolas")
                                    .text_color(p_c.muted_foreground)
                                    .child(node_type.to_uppercase()),
                            )
                        }),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(2.0))
                .child(render_delay_badge(
                    &p_c,
                    format!("{}:{}", group_name, node_name),
                    delay,
                    is_testing,
                    running,
                    timeout_lbl,
                    spin_phase,
                    border_pulse,
                    cx,
                    result_opacity.get(node_name).copied().unwrap_or(1.0),
                    move |cx| {
                        st_ping.update(cx, |s, cx| {
                            s.test_node_delay(nname_ping.clone(), cx);
                        });
                    },
                ))
                .when(show_services, |row| {
                    let p_sv = p_c.clone();
                    row.child(
                        div()
                            .id(SharedString::from(format!(
                                "svc-check-{}:{}",
                                group_name, nname_svc
                            )))
                            .w(px(28.0))
                            .h(px(28.0))
                            .opacity(0.0)
                            .overflow_hidden()
                            .group_hover("proxy-node", |st| st.opacity(1.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(5.0))
                            .cursor_pointer()
                            .tooltip(app_tooltip(cx.t_args("proxies", "checkNodeServices", &[("name", node_name)])))
                            .hover(move |st| st.bg(p_sv.muted))
                            .on_click(move |_, _, cx| {
                                cx.stop_propagation();
                                st_svc.update(cx, |s, cx| {
                                    s.run_service_check(
                                        nname_svc.clone(),
                                        ServiceCheckTab::GeoCheck,
                                        cx,
                                    );
                                });
                            })
                            .child(lucide_icon("globe", px(14.0), p_c.muted_foreground)),
                    )
                }),
        )
}

#[allow(clippy::too_many_arguments)]
fn render_delay_badge(
    p: &QzyriumPalette,
    id: String,
    delay: Option<i64>,
    testing: bool,
    running: bool,
    timeout_label: &str,
    spin_phase: f32,
    _border_pulse: f32,
    cx: &App,
    opacity: f32,
    on_click: impl Fn(&mut App) + 'static,
) -> gpui::AnyElement {
    if testing {
        return div()
            .id(SharedString::from(format!("delay-badge-{}", id)))
            .flex()
            .items_center()
            .justify_center()
            .child(render_latency_spinner(p.primary, 12.0, spin_phase))
            .into_any_element();
    }

    let Some(d) = delay else {
        if !running {
            return div().into_any_element();
        }
        let hover_fg = p.foreground;
        return div()
            .id(SharedString::from(format!("delay-badge-{}", id)))
            .px(px(4.0))
            .py(px(2.0))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(11.0))
            .font_family("Consolas")
            .font_semibold()
            .text_color(p.muted_foreground.opacity(0.5))
            .cursor_pointer()
            .hover(move |st| st.text_color(hover_fg))
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                on_click(cx);
            })
            .child("—")
            .into_any_element();
    };

    let (text, color) = if d <= 0 {
        (timeout_label.to_string(), p.muted_foreground)
    } else if d < 200 {
        (cx.t_args("proxies", "latency", &[("delay", &d.to_string())]), p.success)
    } else if d < 500 {
        (cx.t_args("proxies", "latency", &[("delay", &d.to_string())]), p.warning)
    } else {
        (cx.t_args("proxies", "latency", &[("delay", &d.to_string())]), p.destructive)
    };

    div()
        .id(SharedString::from(format!("delay-badge-{}", id)))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(11.0))
        .font_family("Consolas")
        .font_semibold()
        .whitespace_nowrap()
        .opacity(opacity)
        .text_color(color)
        .when(running, |el| {
            el.cursor_pointer().on_click(move |_, _, cx| {
                cx.stop_propagation();
                on_click(cx);
            })
        })
        .child(text)
        .into_any_element()
}

pub fn render_providers_dialog(
    state_entity: Entity<AppState>,
    _window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let p = cx.palette().clone();
    let s = state_entity.read(cx);
    let is_proxy = s.proxies_ui.providers_is_proxy;
    let list = s.proxies_ui.providers_list.clone();
    let updating = s.proxies_ui.updating_providers.clone();

    let title = if is_proxy {
        cx.t("common", "proxyProviders")
    } else {
        cx.t("common", "ruleProviders")
    };
    let desc = if is_proxy {
        cx.t("common", "proxyProvidersDescription")
    } else {
        cx.t("common", "ruleProvidersDescription")
    };
    let refresh_lbl = cx.t("common", "providerRefresh");
    let update_lbl = cx.t("common", "providerUpdate");
    let no_prov_lbl = cx.t("common", "noProviders");
    let never_lbl = cx.t("common", "providerNeverUpdated");

    let st_close = state_entity.clone();
    let st_refresh = state_entity.clone();

    modal_backdrop("providers-dialog-backdrop", state_entity.read(cx).closing_dialog,
            div()
                .w(px(580.0))
                .max_w_full()
                .max_h(px(560.0))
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
                                        .child(format!("{} ({})", title, list.len())),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(p.muted_foreground)
                                        .child(desc),
                                ),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .id("providers-refresh-btn")
                                        .px(px(10.0))
                                        .py(px(5.0))
                                        .rounded(px(6.0))
                                        .bg(p.muted)
                                        .text_xs()
                                        .whitespace_nowrap()
                                        .text_color(p.foreground)
                                        .cursor_pointer()
                                        .on_click(move |_, _, cx| {
                                            st_refresh.update(cx, |s, cx| s.fetch_providers(cx));
                                        })
                                        .child(refresh_lbl),
                                )
                                .child(
                                    div()
                                        .id("providers-close-btn")
                                        .p(px(6.0))
                                        .rounded(px(6.0))
                                        .flex_shrink_0()
                                        .cursor_pointer()
                                        .hover(move |st| st.bg(p.muted))
                                        .on_click(move |_, _, cx| {
                                            st_close.update(cx, |s, cx| {
                                                s.close_active_modal(cx);
                                            });
                                        })
                                        .child(lucide_icon("x", px(16.0), p.muted_foreground)),
                                ),
                        ),
                )
                .child(
                    div()
                        .id("providers-scroll")
                        .flex_1()
                        .min_h(px(140.0))
                        .max_h(px(380.0))
                        .pr(px(10.0))
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .overflow_y_scrollbar()
                        .when(list.is_empty(), |col| {
                            col.items_center()
                                .justify_center()
                                .py(px(36.0))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(p.muted_foreground)
                                        .child(no_prov_lbl),
                                )
                        })
                        .children(list.into_iter().map(|item| {
                            let is_upd = updating.contains(&item.name);
                            let is_http = item.vehicle_type.eq_ignore_ascii_case("HTTP");
                            let v_label = match item.vehicle_type.as_str() {
                                "HTTP" => cx.t("common", "providerVehicleHttp"),
                                "File" => cx.t("common", "providerVehicleFile"),
                                "Inline" => cx.t("common", "providerVehicleInline"),
                                _ => item.vehicle_type.clone(),
                            };
                            let updated_text = if item.updated_at.is_empty() {
                                never_lbl.clone()
                            } else {
                                item.updated_at.split('.').next().unwrap_or(&item.updated_at).replace('T', " ")
                            };
                            let pname = item.name.clone();
                            let st_u = state_entity.clone();

                            div()
                                .p(px(12.0))
                                .rounded(px(10.0))
                                .bg(p.background)
                                .border_1()
                                .border_color(p.border)
                                .flex()
                                .items_center()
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
                                                .flex()
                                                .items_center()
                                                .gap(px(6.0))
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_semibold()
                                                        .text_color(p.foreground)
                                                        .overflow_hidden()
                                                        .whitespace_nowrap()
                                                        .child(crate::components::flag_text(&item.name)),
                                                )
                                                .child(
                                                    div()
                                                        .flex_shrink_0()
                                                        .px(px(6.0))
                                                        .py(px(1.0))
                                                        .rounded(px(4.0))
                                                        .bg(p.muted)
                                                        .text_size(px(10.0))
                                                        .text_color(p.muted_foreground)
                                                        .child(v_label),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.0))
                                                .text_color(p.muted_foreground)
                                                .child(format!("{} · {}", item.count, updated_text)),
                                        ),
                                )
                                .when(is_http, |row| {
                                    row.child(
                                        div()
                                            .id(SharedString::from(format!("upd-prov-{}", pname.clone())))
                                            .flex_shrink_0()
                                            .px(px(10.0))
                                            .py(px(5.0))
                                            .rounded(px(6.0))
                                            .bg(p.primary)
                                            .text_xs()
                                            .font_medium()
                                            .whitespace_nowrap()
                                            .text_color(p.primary_foreground)
                                            .cursor_pointer()
                                            .when(is_upd, |b| b.opacity(0.6))
                                            .on_click(move |_, _, cx| {
                                                st_u.update(cx, |s, cx| {
                                                    s.update_provider(pname.clone(), item.is_proxy, cx);
                                                });
                                            })
                                            .child(if is_upd { "...".to_string() } else { update_lbl.clone() }),
                                    )
                                })
                        })),
                ),
        )
}

fn render_service_check_dialog(
    state_entity: Entity<AppState>,
    node: String,
    cx: &mut App,
) -> impl IntoElement {
    let p = cx.palette().clone();
    let s = state_entity.read(cx);
    let tab = s.proxies_ui.service_check_tab;
    let running = s.proxies_ui.service_check_running;
    let ip_info = s.proxies_ui.service_check_ip_info.clone();
    let results = s.proxies_ui.service_check_results.clone();
    let emoji_paths = s.emoji_paths.clone();

    let geocheck_lbl = cx.t("proxies", "geocheckTab");
    let custom_lbl = cx.t("proxies", "customEndpointsTab");
    let checking_lbl = cx.t("proxies", "testing");
    let close_lbl = cx.t("common", "close");

    let st_close = state_entity.clone();
    let st_tab_geo = state_entity.clone();
    let st_tab_custom = state_entity.clone();
    let node_geo = node.clone();
    let node_custom = node.clone();

    modal_backdrop("service-check-backdrop", state_entity.read(cx).closing_dialog,
            div()
                .w(px(540.0))
                .max_w_full()
                .max_h(px(600.0))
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
                                        .child(render_emoji_text(&cx.t_args("proxies", "checkNodeServices", &[("name", &node)]), &emoji_paths, 13.0)),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(p.primary)
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .child(render_emoji_text(&node, &emoji_paths, 13.0)),
                                ),
                        )
                        .child(
                            div()
                                .id("svc-check-close")
                                .flex_shrink_0()
                                .p(px(6.0))
                                .rounded(px(6.0))
                                .cursor_pointer()
                                .hover(move |st| st.bg(p.muted))
                                .on_click(move |_, _, cx| {
                                    st_close.update(cx, |s, cx| {
                                        s.close_active_modal(cx);
                                    });
                                })
                                .child(lucide_icon("x", px(16.0), p.muted_foreground)),
                        ),
                )
                // 2 Tabs: GeoCheck vs Custom Endpoints
                .child(
                    div()
                        .flex()
                        .gap(px(6.0))
                        .p(px(4.0))
                        .rounded(px(9.0))
                        .bg(p.background)
                        .border_1()
                        .border_color(p.border)
                        .child(
                            div()
                                .id("svc-tab-geocheck")
                                .flex_1()
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .text_center()
                                .text_xs()
                                .font_medium()
                                .cursor_pointer()
                                .when(tab == ServiceCheckTab::GeoCheck, |b| {
                                    b.bg(p.card).text_color(p.primary)
                                })
                                .when(tab != ServiceCheckTab::GeoCheck, |b| {
                                    b.text_color(p.muted_foreground)
                                })
                                .on_click(move |_, _, cx| {
                                    st_tab_geo.update(cx, |s, cx| {
                                        s.run_service_check(node_geo.clone(), ServiceCheckTab::GeoCheck, cx);
                                    });
                                })
                                .child(geocheck_lbl),
                        )
                        .child(
                            div()
                                .id("svc-tab-custom")
                                .flex_1()
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .text_center()
                                .text_xs()
                                .font_medium()
                                .cursor_pointer()
                                .when(tab == ServiceCheckTab::Custom, |b| {
                                    b.bg(p.card).text_color(p.primary)
                                })
                                .when(tab != ServiceCheckTab::Custom, |b| {
                                    b.text_color(p.muted_foreground)
                                })
                                .on_click(move |_, _, cx| {
                                    st_tab_custom.update(cx, |s, cx| {
                                        s.run_service_check(node_custom.clone(), ServiceCheckTab::Custom, cx);
                                    });
                                })
                                .child(custom_lbl),
                        ),
                )
                // Exit IP Info Banner
                .when_some(ip_info, |el, info| {
                    let ip_copy = info.ip.clone();
                    let st_copy = state_entity.clone();
                    let loc = [
                        region_label(info.country_code.as_deref()),
                        info.city.clone().unwrap_or_default(),
                        info.isp.clone().unwrap_or_default(),
                    ]
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · ");

                    el.child(
                        div()
                            .px(px(12.0))
                            .py(px(9.0))
                            .rounded(px(9.0))
                            .bg(p.background)
                            .border_1()
                            .border_color(p.border)
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_family("Consolas")
                                            .font_semibold()
                                            .text_color(p.foreground)
                                            .child(info.ip),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.0))
                                            .text_color(p.muted_foreground)
                                            .child(render_emoji_text(&loc, &emoji_paths, 13.0)),
                                    ),
                            )
                            .child(
                                div()
                                    .id("svc-copy-ip")
                                    .flex_shrink_0()
                                    .px(px(8.0))
                                    .py(px(4.0))
                                    .rounded(px(6.0))
                                    .bg(p.muted)
                                    .text_size(px(11.0))
                                    .whitespace_nowrap()
                                    .text_color(p.foreground)
                                    .cursor_pointer()
                                    .on_click(move |_, _, cx| {
                                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(ip_copy.clone()));
                                        st_copy.update(cx, |s, cx| {
                                            s.push_toast(cx.t("proxies", "ipCopied"), crate::state::ToastKind::Info, cx);
                                        });
                                    })
                                    .child(cx.t("proxies", "copyIp")),
                            ),
                    )
                })
                // Results list
                .child(
                    div()
                        .id("svc-results-scroll")
                        .flex_1()
                        .min_h(px(160.0))
                        .max_h(px(340.0))
                        .pr(px(10.0))
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .overflow_y_scrollbar()
                        .when(running, |col| {
                            col.items_center()
                                .justify_center()
                                .py(px(36.0))
                                .when(!reduced_motion(), |row| row.child(rotating_icon("checking", "loader-circle", px(14.0), p.muted_foreground)))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(p.muted_foreground)
                                        .child(checking_lbl),
                                )
                        })
                        .children(results.into_iter().map(|res| {
                            let badge_color = match res.status.as_str() {
                                "available" => p.success,
                                "restricted" | "challenged" => p.warning,
                                _ => p.destructive,
                            };
                            let status_key = format!("serviceStatus_{}", res.status);
                            let status_lbl = cx.t("proxies", &status_key);
                            let detail_str = [
                                region_label(res.region.as_deref()),
                                res.details.clone().unwrap_or_default(),
                                res.delay.map(|d| cx.t_args("proxies", "latency", &[("delay", &d.to_string())])).unwrap_or_default(),
                            ]
                            .into_iter()
                            .filter(|s| !s.is_empty())
                            .collect::<Vec<_>>()
                            .join(" · ");

                            div()
                                .px(px(12.0))
                                .py(px(9.0))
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
                                        .text_xs()
                                        .font_medium()
                                        .text_color(p.foreground)
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .child(render_emoji_text(&res.name, &emoji_paths, 13.0)),
                                )
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .when(!detail_str.is_empty(), |r| {
                                            r.child(
                                                div()
                                                    .text_size(px(10.5))
                                                    .font_family("Consolas")
                                                    .text_color(p.muted_foreground)
                                                    .child(render_emoji_text(&detail_str, &emoji_paths, 13.0)),
                                            )
                                        })
                                        .child(
                                            div()
                                                .px(px(8.0))
                                                .py(px(2.0))
                                                .rounded(px(5.0))
                                                .bg(badge_color.opacity(0.15))
                                                .text_size(px(11.0))
                                                .font_medium()
                                                .text_color(badge_color)
                                                .child(status_lbl),
                                        ),
                                )
                        })),
                )
                .child({
                    let st_recheck = state_entity.clone();
                    let node_recheck = node.clone();
                    let recheck_lbl = cx.t("rules", "refresh");
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("svc-recheck-btn")
                                .px(px(12.0))
                                .py(px(7.0))
                                .rounded(px(8.0))
                                .border_1()
                                .border_color(p.border)
                                .bg(p.background)
                                .text_xs()
                                .text_color(p.foreground)
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .when(running, |b| b.opacity(0.5))
                                .when(!running, |b| {
                                    b.cursor_pointer()
                                        .hover(move |st| st.bg(p.muted))
                                        .on_click(move |_, _, cx| {
                                            st_recheck.update(cx, |s, cx| {
                                                s.run_service_check_opts(
                                                    node_recheck.clone(),
                                                    tab,
                                                    true,
                                                    cx,
                                                );
                                            });
                                        })
                                })
                                .child(lucide_icon("refresh-cw", px(13.0), p.muted_foreground))
                                .child(recheck_lbl),
                        )
                        .child(
                            div()
                                .id("svc-done-btn")
                                .px(px(14.0))
                                .py(px(7.0))
                                .rounded(px(8.0))
                                .bg(p.muted)
                                .text_xs()
                                .text_color(p.foreground)
                                .cursor_pointer()
                                .on_click(move |_, _, cx| {
                                    state_entity.update(cx, |s, cx| {
                                        s.close_active_modal(cx);
                                    });
                                })
                                .child(close_lbl),
                        )
                }),
        )
}

fn region_label(region: Option<&str>) -> String {
    let code = region.unwrap_or_default().trim();
    match qzyrium_core::converter::country_flag(code) {
        Some(flag) if crate::assets::bundled_flag(&flag).is_some() => format!("{flag} {code}"),
        _ => code.to_owned(),
    }
}
