//! ProxiesPage ported 1-to-1 from `QzyriumVPN/src/renderer/src/pages/ProxiesPage.tsx`.
//! Includes Global Test All Latency, offline viewing, proper group filtering/ordering,
//! scoped ProvidersDialog, and 2-tab GeoCheck + Custom Endpoints ServiceCheckDialog.

mod group_section;
mod node_card;
mod providers_dialog;
mod service_check_dialog;

pub use providers_dialog::render_providers_dialog;

use crate::components::toolbar::{
    search_toolbar, toolbar_btn, toolbar_btn_el, toolbar_checkbox_pill,
};
use crate::components::{
    app_tooltip, card_frame, cubic_bezier, empty_state, lucide_icon, page_heading, page_spacing,
    pulse_alpha, reduced_motion, stable_label, tour_target_probe,
};
use crate::i18n::ActiveI18n;
use crate::state::{AppState, CoreState, ProxySortMode};
use qzyrium_core::VpnMode;
use crate::theme::{ActiveQzyriumPalette, QzyriumPalette};
use gpui::{
    Context, Div, Entity, InteractiveElement, IntoElement, ListAlignment, ListState, ParentElement,
    Render, SharedString, StatefulInteractiveElement, Styled, Subscription, Window, div, list,
    prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt;
use gpui_component::input::InputState;
use gpui_component::scroll::ScrollableElement as _;
use group_section::{ProxyListRenderCtx, ProxyListRow, render_proxy_list_row};
use service_check_dialog::render_service_check_dialog;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Instant;

#[derive(Clone, PartialEq, Eq)]
struct ProxiesFilterCacheKey {
    proxies_version: u64,
    mode: VpnMode,
    active_display_mode: String,
    search_query: String,
    sort_mode: ProxySortMode,
    only_available: bool,
    only_pinned: bool,
}

struct CachedProxiesFilter {
    key: ProxiesFilterCacheKey,
    visible_group_indices: Vec<usize>,
    group_nodes: Vec<(usize, Vec<String>)>,
}

struct CachedProxyRows {
    filter_key: ProxiesFilterCacheKey,
    expansion_gen: u64,
    columns: usize,
    expanded_snapshot: HashSet<String>,
    testing_groups_snapshot: HashSet<String>,
    testing_progress_snapshot: HashMap<String, (usize, usize)>,
    animating: bool,
    rows: Rc<Vec<ProxyListRow>>,
    has_groups: bool,
    all_expanded: bool,
}

pub struct ProxiesPageView {
    state: Entity<AppState>,
    search_input: Entity<InputState>,
    list: ListState,
    layout: Vec<(bool, bool, usize)>,
    last_columns: usize,
    expansion_gen: u64,
    anim_start: Instant,
    expansion: HashMap<String, (bool, Instant)>,
    testing: HashSet<String>,
    results: HashMap<String, Instant>,
    hovered_node: Option<String>,
    filter_cache: Option<CachedProxiesFilter>,
    rows_cache: Option<CachedProxyRows>,
    _subs: Vec<Subscription>,
}

impl ProxiesPageView {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let placeholder = cx.t("proxies", "searchProxyNodes");
        let query = state.read(cx).proxies_ui.search_query.clone();
        let (search_input, sub1) = super::search_field(
            &state,
            placeholder,
            &query,
            |s, q| s.proxies_ui.search_query = q,
            window,
            cx,
        );
        let sub2 = cx.observe(&state, |_, _, cx| cx.notify());
        Self {
            state,
            search_input,
            list: ListState::new(0, ListAlignment::Top, px(160.0)),
            layout: Vec::new(),
            last_columns: 0,
            expansion_gen: 0,
            anim_start: Instant::now(),
            expansion: HashMap::new(),
            testing: HashSet::new(),
            results: HashMap::new(),
            hovered_node: None,
            filter_cache: None,
            rows_cache: None,
            _subs: vec![sub1, sub2],
        }
    }

    pub fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = gpui::Focusable::focus_handle(self.search_input.read(cx), cx);
        window.focus(&handle, cx);
    }

    pub(super) fn set_node_hover(&mut self, key: String, hovered: bool, cx: &mut Context<Self>) {
        let changed = if hovered {
            if self.hovered_node.as_deref() == Some(key.as_str()) {
                false
            } else {
                self.hovered_node = Some(key);
                true
            }
        } else if self.hovered_node.as_deref() == Some(key.as_str()) {
            self.hovered_node = None;
            true
        } else {
            false
        };
        if changed {
            cx.notify();
        }
    }

    fn build_proxy_list_rows(
        &mut self,
        columns: usize,
        animate: bool,
        now: Instant,
        window: &mut Window,
        cx: &Context<Self>,
    ) -> (Rc<Vec<ProxyListRow>>, bool, bool) {
        let s = self.state.read(cx);
        let mode = s.mode;
        let active_display_mode = s
            .active_profile()
            .and_then(|prof| prof.display_mode.clone())
            .unwrap_or_else(|| "full".to_string());
        let search_query = s.proxies_ui.search_query.trim().to_ascii_lowercase();
        let sort_mode = s.proxies_ui.sort_mode;
        let only_available = s.proxies_ui.only_available;
        let only_pinned = s.proxies_ui.only_pinned;
        let pinned = &s.proxies_ui.pinned_nodes;

        let cache_key = ProxiesFilterCacheKey {
            proxies_version: s.proxies_version,
            mode,
            active_display_mode,
            search_query: search_query.clone(),
            sort_mode,
            only_available,
            only_pinned,
        };
        if let Some(ref cached) = self.rows_cache {
            if cached.expanded_snapshot != s.proxies_ui.expanded_groups {
                self.expansion_gen = self.expansion_gen.wrapping_add(1);
            } else if !cached.animating
                && cached.filter_key == cache_key
                && cached.expansion_gen == self.expansion_gen
                && cached.columns == columns
                && cached.testing_groups_snapshot == s.proxies_ui.testing_groups
                && cached.testing_progress_snapshot == s.proxies_ui.testing_group_progress
            {
                return (cached.rows.clone(), cached.has_groups, cached.all_expanded);
            }
        }
        if self.filter_cache.as_ref().map(|c| &c.key) != Some(&cache_key) {
            let mut visible_group_indices: Vec<usize> = s
                .proxies_ui
                .groups
                .iter()
                .enumerate()
                .filter(|(_, g)| {
                    !g.hidden
                        && !g.name.eq_ignore_ascii_case("DIRECT")
                        && !g.name.eq_ignore_ascii_case("REJECT")
                        && (mode == VpnMode::Global || !g.name.eq_ignore_ascii_case("GLOBAL"))
                })
                .map(|(idx, _)| idx)
                .collect();

            if cache_key.active_display_mode == "single" && visible_group_indices.len() > 1 {
                visible_group_indices.truncate(1);
            }

            let mut group_nodes: Vec<(usize, Vec<String>)> =
                Vec::with_capacity(visible_group_indices.len());
            for &group_idx in &visible_group_indices {
                let group = &s.proxies_ui.groups[group_idx];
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
                        if only_pinned && !pinned.contains(*name) {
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

                if filtered_nodes.is_empty()
                    && (!search_query.is_empty() || only_available || only_pinned)
                {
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

                if !pinned.is_empty() {
                    filtered_nodes.sort_by_key(|name| !pinned.contains(name));
                }

                group_nodes.push((group_idx, filtered_nodes));
            }

            self.filter_cache = Some(CachedProxiesFilter {
                key: cache_key.clone(),
                visible_group_indices,
                group_nodes,
            });
        }

        let cache = self
            .filter_cache
            .as_ref()
            .expect("filter cache populated above");
        let has_groups = !cache.visible_group_indices.is_empty();
        let all_expanded = has_groups
            && cache.visible_group_indices.iter().all(|&idx| {
                s.proxies_ui
                    .groups
                    .get(idx)
                    .is_some_and(|g| s.proxies_ui.expanded_groups.contains(&g.name))
            });

        let mut layout = Vec::with_capacity(cache.group_nodes.len());
        self.expansion.retain(|name, _| {
            cache
                .visible_group_indices
                .iter()
                .any(|&idx| s.proxies_ui.groups.get(idx).is_some_and(|g| &g.name == name))
        });
        let mut animating = false;
        let mut rows: Vec<ProxyListRow> = Vec::with_capacity(cache.group_nodes.len() * 4);
        for (group_idx, filtered_nodes) in &cache.group_nodes {
            let Some(group) = s.proxies_ui.groups.get(*group_idx) else {
                continue;
            };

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
                    self.expansion
                        .insert(group.name.clone(), (is_expanded, settled));
                    1.0
                }
            };
            let (rotation, opacity) = if animate && elapsed < 0.2 {
                animating = true;
                window.request_animation_frame();
                let t = cubic_bezier(elapsed / 0.2, 0.4, 0.0, 0.2, 1.0);
                (
                    if is_expanded { t } else { 1.0 - t },
                    cubic_bezier((elapsed / 0.18).min(1.0), 0.0, 0.0, 0.58, 1.0),
                )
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
                test_progress: s.proxies_ui.testing_group_progress.get(&group.name).copied(),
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
            layout.push((
                is_expanded,
                filtered_nodes.is_empty(),
                rows.len() - header_index - 1,
            ));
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

        let rows = Rc::new(rows);
        self.rows_cache = Some(CachedProxyRows {
            filter_key: cache_key,
            expansion_gen: self.expansion_gen,
            columns,
            expanded_snapshot: s.proxies_ui.expanded_groups.clone(),
            testing_groups_snapshot: s.proxies_ui.testing_groups.clone(),
            testing_progress_snapshot: s.proxies_ui.testing_group_progress.clone(),
            animating,
            rows: rows.clone(),
            has_groups,
            all_expanded,
        });

        (rows, has_groups, all_expanded)
    }

    fn render_proxies_header(
        &self,
        p: &QzyriumPalette,
        has_groups: bool,
        border_pulse: f32,
        cx: &Context<Self>,
    ) -> Div {
        let p = p.clone();
        let s = self.state.read(cx);
        let running = s.core_status == CoreState::Running;
        let testing_all = s.proxies_ui.testing_all;
        let testing_all_progress = s.proxies_ui.testing_all_progress;
        let tour_open = s.tour_open;

        let title = cx.t("proxies", "proxies");
        let base_testing = cx.t("proxies", "testing");
        let base_test_latency = cx.t("proxies", "testLatency");
        let (test_all_lbl, test_all_max_lbl) = match testing_all_progress {
            Some((done, total)) if testing_all && total > 0 => (
                format!("{base_testing} {done}/{total}"),
                format!("{base_testing} {total}/{total}"),
            ),
            _ if testing_all => (base_testing.clone(), base_testing.clone()),
            _ => (base_test_latency.clone(), base_testing.clone()),
        };
        let providers_lbl = cx.t("common", "proxyProviders");
        let offline_hint = cx.t("proxies", "offlineSelectionHint");
        let latency_offline_hint = cx.t("proxies", "latencyRequiresConnection");
        let st_prov = self.state.clone();
        let st_test_all = self.state.clone();

        // Header: h1 + offline indicator left | [Providers -> Test Latency] right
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
                        toolbar_btn(&p, "proxies-providers-btn", Some("layers"), providers_lbl)
                            .on_click(move |_, _, cx| {
                                st_prov.update(cx, |s, cx| {
                                    s.open_providers_dialog(true, cx);
                                });
                            }),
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
                                let p_a = p.clone();
                                b.hover(move |st| st.bg(p.muted)).active(move |st| {
                                    st.bg(crate::theme::mix_hsla(p_a.muted, 0.85, p_a.background))
                                })
                            })
                            .on_click(move |_, _, cx| {
                                if !running || !has_groups {
                                    return;
                                }
                                st_test_all.update(cx, |s, cx| {
                                    s.test_all_proxies_delay(cx);
                                });
                            })
                            .child(lucide_icon("zap", px(15.0), p.muted_foreground))
                            .child(stable_label(
                                test_all_lbl,
                                [base_test_latency, base_testing, test_all_max_lbl],
                            )),
                    ),
            )
    }

    fn render_proxies_toolbar(
        &self,
        p: &QzyriumPalette,
        all_expanded: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let s = self.state.read(cx);
        let sort_mode = s.proxies_ui.sort_mode;
        let only_available = s.proxies_ui.only_available;
        let only_pinned = s.proxies_ui.only_pinned;

        let expand_toggle_lbl = if all_expanded {
            cx.t("proxies", "collapseAll")
        } else {
            cx.t("proxies", "expandAll")
        };
        let only_avail_lbl = cx.t("proxies", "onlyAvailable");
        let only_pinned_lbl = cx.t("proxies", "pinnedOnly");
        let sort_lbl = match sort_mode {
            ProxySortMode::Default => cx.t("proxies", "sortDefault"),
            ProxySortMode::Latency => cx.t("proxies", "sortLatency"),
            ProxySortMode::Name => cx.t("proxies", "sortName"),
        };

        let st_exp_toggle = self.state.clone();
        let st_sort = self.state.clone();
        let st_avail = self.state.clone();
        let st_pinned = self.state.clone();

        search_toolbar(
            p,
            &self.search_input,
            None,
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_end()
                .gap(px(8.0))
                .child(
                    toolbar_btn_el(
                        p,
                        "proxies-sort-btn",
                        Some("arrow-up-down"),
                        stable_label(
                            sort_lbl,
                            [
                                cx.t("proxies", "sortDefault"),
                                cx.t("proxies", "sortLatency"),
                                cx.t("proxies", "sortName"),
                            ],
                        ),
                    )
                    .on_click(
                        move |_, _, cx| {
                            st_sort.update(cx, |s, cx| {
                                s.proxies_ui.sort_mode = s.proxies_ui.sort_mode.next();
                                cx.notify();
                            });
                        },
                    ),
                )
                .child(
                    toolbar_btn_el(
                        p,
                        "proxies-expand-toggle",
                        Some(if all_expanded {
                            "chevrons-down-up"
                        } else {
                            "chevrons-up-down"
                        }),
                        stable_label(
                            expand_toggle_lbl,
                            [cx.t("proxies", "expandAll"), cx.t("proxies", "collapseAll")],
                        ),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.expansion_gen = this.expansion_gen.wrapping_add(1);
                        st_exp_toggle.update(cx, |s, cx| {
                            if all_expanded {
                                s.proxies_ui.expanded_groups.clear();
                            } else {
                                for g in &s.proxies_ui.groups {
                                    s.proxies_ui.expanded_groups.insert(g.name.clone());
                                }
                            }
                            cx.notify();
                        });
                    })),
                )
                .child(toolbar_checkbox_pill(
                    p,
                    "proxies-avail-toggle",
                    only_available,
                    only_avail_lbl,
                    move |_, _, cx| {
                        st_avail.update(cx, |s, cx| {
                            s.proxies_ui.only_available = !s.proxies_ui.only_available;
                            cx.notify();
                        });
                    },
                ))
                .child(toolbar_checkbox_pill(
                    p,
                    "proxies-pinned-toggle",
                    only_pinned,
                    only_pinned_lbl,
                    move |_, _, cx| {
                        st_pinned.update(cx, |s, cx| {
                            s.proxies_ui.only_pinned = !s.proxies_ui.only_pinned;
                            cx.notify();
                        });
                    },
                )),
        )
    }

    fn render_proxies_empty(
        &self,
        p: &QzyriumPalette,
        no_matches: bool,
        cx: &Context<Self>,
    ) -> Div {
        if no_matches {
            return card_frame(p).flex_1().child(empty_state(
                p,
                "tabler/server-2",
                true,
                cx.t("proxies", "noProxyNodesMatchYourSearch"),
                None,
                None,
            ));
        }

        let p = p.clone();
        let st_go_profiles = self.state.clone();
        let has_any_profile = !self.state.read(cx).profiles_ui.items.is_empty();
        let action = div()
            .id("proxies-empty-go-profiles")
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
                    s.set_tab(crate::state::NavTab::Profiles, cx);
                    if !has_any_profile {
                        s.profiles_ui.add_dialog_open = true;
                    }
                    cx.notify();
                });
            })
            .child(lucide_icon(
                if has_any_profile {
                    "tabler/files"
                } else {
                    "plus"
                },
                px(14.0),
                p.primary_foreground,
            ))
            .child(if has_any_profile {
                cx.t("common", "profiles")
            } else {
                cx.t("profiles", "addSubscription")
            })
            .into_any_element();

        card_frame(&p).flex_1().child(empty_state(
            &p,
            "tabler/server-2",
            true,
            cx.t("proxies", "noProxyNodesAvailable"),
            Some(cx.t(
                "proxies",
                "importASubscriptionInTheProfilesTabToPopulateProxyNodes",
            )),
            Some(action),
        ))
    }
}

impl Render for ProxiesPageView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (padding, gap) = page_spacing(window);
        let p = cx.palette().clone();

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
        let animate = window.is_window_active() && !reduced_motion();
        let now = Instant::now();
        let (rows, has_groups, all_expanded) =
            self.build_proxy_list_rows(columns, animate, now, window, cx);

        let s = self.state.read(cx);
        let running = s.core_status == CoreState::Running;
        let protocols_hidden = s
            .active_profile()
            .and_then(|prof| prof.protocols_hidden)
            .unwrap_or(false);
        let testing_all = s.proxies_ui.testing_all;

        for name in self.testing.difference(&s.proxies_ui.testing_nodes) {
            self.results.insert(name.clone(), now);
        }
        if self.testing != s.proxies_ui.testing_nodes {
            self.testing.clone_from(&s.proxies_ui.testing_nodes);
        }
        self.results
            .retain(|_, start| animate && now.duration_since(*start).as_millis() < 150);
        if !self.results.is_empty() {
            window.request_animation_frame();
        }
        let result_opacity = self
            .results
            .iter()
            .map(|(name, start)| {
                (
                    name.clone(),
                    cubic_bezier(
                        now.duration_since(*start).as_secs_f32() / 0.15,
                        0.0,
                        0.0,
                        0.58,
                        1.0,
                    ),
                )
            })
            .collect::<HashMap<_, _>>();
        let providers_open = s.proxies_ui.providers_open;
        let service_check_node = s.proxies_ui.service_check_node.clone();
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
            let pulse = 0.65 * pulse_alpha(t, 1.6);
            (phase, pulse)
        } else {
            (0.0_f32, 0.5_f32)
        };

        let testing_lbl: SharedString = cx.t("proxies", "testing").into();
        let no_matches = has_groups && rows.is_empty();
        let state_for_list = self.state.clone();
        let p_list = p.clone();
        let timeout_lbl: SharedString = cx.t("proxies", "timeout").into();
        let test_group_lbl: SharedString = cx.t("proxies", "testGroup").into();
        let active_node_lbl: SharedString = cx.t("proxies", "activeNode").into();

        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .p(padding)
            .gap(gap)
            .child(self.render_proxies_header(&p, has_groups, border_pulse, cx))
            // Toolbar: Adaptive Search left | [Sort -> Expand/Collapse -> Only Available switch] right
            // Hidden when no proxy groups exist, matching Electron ProxiesPage.tsx (`groupNames.length > 0`).
            .when(has_groups, |page| {
                page.child(self.render_proxies_toolbar(&p, all_expanded, cx))
            })
            // Virtualized Proxy Groups & 50/50 2-column Node Grid
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.0))
                    .flex()
                    .flex_col()
                    .when(!has_groups || no_matches, |el| {
                        el.child(self.render_proxies_empty(&p, no_matches, cx))
                    })
                    .when(has_groups && !no_matches, |el| {
                        let render_ctx = ProxyListRenderCtx {
                            state: state_for_list,
                            view: cx.entity().clone(),
                            hovered_node: self.hovered_node.clone(),
                            palette: p_list,
                            columns,
                            running,
                            testing_all,
                            protocols_hidden,
                            spin_phase,
                            border_pulse,
                            result_opacity,
                            timeout_lbl,
                            testing_lbl,
                            test_group_lbl,
                            active_node_lbl,
                        };
                        el.child(
                            div()
                                .relative()
                                .flex_1()
                                .min_h(px(0.0))
                                .w_full()
                                .overflow_hidden()
                                .child(
                                    list(self.list.clone(), move |idx, _win, cx| {
                                        render_proxy_list_row(idx, &rows[idx], &render_ctx, cx)
                                    })
                                    .size_full()
                                    .pr(px(crate::components::SCROLLBAR_GUTTER)),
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
                el.child(render_service_check_dialog(self.state.clone(), node, window, cx))
            })
    }
}
