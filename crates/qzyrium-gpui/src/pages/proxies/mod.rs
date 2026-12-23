//! ProxiesPage ported 1-to-1 from `QzyriumVPN/src/renderer/src/pages/ProxiesPage.tsx`.
//! Includes Global Test All Latency, offline viewing, proper group filtering/ordering,
//! scoped ProvidersDialog, and 2-tab GeoCheck + Custom Endpoints ServiceCheckDialog.

mod carousel;
mod group_section;
mod node_card;
mod providers_dialog;
mod service_check_dialog;

pub use providers_dialog::render_providers_dialog;

use crate::components::toolbar::{
    search_toolbar, toolbar_btn, toolbar_btn_el, toolbar_checkbox_pill,
};
use crate::components::{
    app_tooltip, card_frame, content_viewport_size, cubic_bezier, empty_state, lucide_icon,
    page_heading, page_spacing_for, pulse_alpha, reduced_motion, stable_label, tour_target_probe,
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
    effective_delays_version: u64,
    mode: VpnMode,
    active_display_mode: String,
    raw_search_query: String,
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
    animating: bool,
    rows: Rc<Vec<ProxyListRow>>,
    cycle_height: f32,
    is_looped: bool,
    has_groups: bool,
    all_expanded: bool,
}

pub struct ProxiesPageView {
    state: Entity<AppState>,
    search_input: Entity<InputState>,
    list: ListState,
    scrollbar: carousel::CarouselScrollbarHandle,
    layout: Vec<(bool, bool, usize)>,
    last_columns: usize,
    is_looped: bool,
    last_cycle_len: usize,
    expansion_gen: u64,
    anim_start: Instant,
    anim_timer_active: bool,
    window_active: bool,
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
        let sub_act = cx.observe_window_activation(window, |this, window, cx| {
            this.window_active = window.is_window_active();
            if this.window_active {
                cx.notify();
            }
        });
        let window_active = window.is_window_active();
        let list = ListState::new(0, ListAlignment::Top, px(320.0));
        let scrollbar = carousel::CarouselScrollbarHandle::new(list.clone());
        Self {
            state,
            search_input,
            list,
            scrollbar,
            layout: Vec::new(),
            last_columns: 0,
            is_looped: false,
            last_cycle_len: 0,
            expansion_gen: 0,
            anim_start: Instant::now(),
            anim_timer_active: false,
            window_active,
            expansion: HashMap::new(),
            testing: HashSet::new(),
            results: HashMap::new(),
            hovered_node: None,
            filter_cache: None,
            rows_cache: None,
            _subs: vec![sub1, sub2, sub_act],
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
        vp_h: f32,
        animate: bool,
        now: Instant,
        window: &mut Window,
        cx: &Context<Self>,
    ) -> (Rc<Vec<ProxyListRow>>, bool, bool, bool) {
        let s = self.state.read(cx);
        let mode = s.mode;
        let active_display_mode = s
            .active_profile()
            .and_then(|prof| prof.display_mode.as_deref())
            .unwrap_or("full");
        let raw_search_query = s.proxies_ui.search_query.as_str();
        let sort_mode = s.proxies_ui.sort_mode;
        let only_available = s.proxies_ui.only_available;
        let only_pinned = s.proxies_ui.only_pinned;
        let pinned = &s.proxies_ui.pinned_nodes;

        let effective_delays_version = if sort_mode == ProxySortMode::Latency || only_available {
            s.delays_version
        } else {
            0
        };
        if let Some(ref cached) = self.rows_cache {
            let expected_loop =
                !cached.rows.is_empty() && vp_h > 1.0 && cached.cycle_height > vp_h + 24.0;
            let expanded_changed = cached.expanded_snapshot.len()
                != s.proxies_ui.expanded_groups.len()
                || cached.expanded_snapshot != s.proxies_ui.expanded_groups;
            if expanded_changed {
                self.expansion_gen = self.expansion_gen.wrapping_add(1);
            } else {
                let key_matches = cached.filter_key.proxies_version == s.proxies_version
                    && cached.filter_key.effective_delays_version == effective_delays_version
                    && cached.filter_key.mode == mode
                    && cached.filter_key.sort_mode == sort_mode
                    && cached.filter_key.only_available == only_available
                    && cached.filter_key.only_pinned == only_pinned
                    && cached.filter_key.active_display_mode == active_display_mode
                    && cached.filter_key.raw_search_query == raw_search_query;
                if !cached.animating
                    && key_matches
                    && cached.expansion_gen == self.expansion_gen
                    && cached.columns == columns
                    && cached.is_looped == expected_loop
                {
                    return (
                        cached.rows.clone(),
                        cached.is_looped,
                        cached.has_groups,
                        cached.all_expanded,
                    );
                }
            }
        }
        let search_query = raw_search_query.trim().to_ascii_lowercase();
        let cache_key = ProxiesFilterCacheKey {
            proxies_version: s.proxies_version,
            effective_delays_version,
            mode,
            active_display_mode: active_display_mode.to_string(),
            raw_search_query: raw_search_query.to_string(),
            sort_mode,
            only_available,
            only_pinned,
        };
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
                        if only_pinned && !pinned.contains(name.trim()) {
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
                        filtered_nodes.sort_by_cached_key(|name| name.to_ascii_lowercase());
                    }
                    ProxySortMode::Latency => {
                        filtered_nodes.sort_by_cached_key(|name| {
                            let d = match s.proxies_ui.delays.get(name).copied() {
                                Some(d) if d > 0 => d,
                                None => 999_998,
                                Some(_) => 999_999,
                            };
                            (d, name.to_ascii_lowercase())
                        });
                    }
                    ProxySortMode::Default => {}
                }

                if !pinned.is_empty() {
                    filtered_nodes.sort_by_key(|name| !pinned.contains(name.trim()));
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
            });

            let header_index = rows.len() - 1;
            if is_expanded {
                let total_chunks = filtered_nodes.len().div_ceil(columns);
                for (chunk_idx, chunk) in filtered_nodes.chunks(columns).enumerate() {
                    rows.push(ProxyListRow::NodeRow {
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

        let cycle_height = carousel::estimate_cycle_height(&rows);
        let loop_enabled = !rows.is_empty() && vp_h > 1.0 && cycle_height > vp_h + 24.0;
        if loop_enabled {
            rows.insert(0, ProxyListRow::CycleDivider);
        }
        let cycle_len = rows.len();
        let virtual_count = if loop_enabled {
            cycle_len * carousel::LOOP_COPIES
        } else {
            cycle_len
        };

        if self.layout != layout || self.last_columns != columns || self.is_looped != loop_enabled {
            let prev_top = self.list.logical_scroll_top();
            let prev_was_looped = self.is_looped;
            let prev_cycle_len = self.last_cycle_len;
            let avg_row_h = if cycle_len > 0 {
                (cycle_height / cycle_len as f32).clamp(29.0, 90.0)
            } else {
                64.0
            };
            self.list
                .reset_with_uniform_height(virtual_count, px(avg_row_h));

            if loop_enabled && !prev_was_looped {
                let target_local = if prev_top.item_ix == 0 && prev_top.offset_in_item == px(0.0) {
                    0
                } else {
                    (prev_top.item_ix + 1).min(cycle_len.saturating_sub(1))
                };
                self.list.scroll_to(gpui::ListOffset {
                    item_ix: carousel::CENTER_COPY * cycle_len + target_local,
                    offset_in_item: prev_top.offset_in_item,
                });
            } else if !loop_enabled && prev_was_looped {
                self.list.scroll_to(gpui::ListOffset {
                    item_ix: 0,
                    offset_in_item: px(0.0),
                });
            } else if loop_enabled && prev_cycle_len > 0 {
                let local_ix = (prev_top.item_ix % prev_cycle_len).min(cycle_len.saturating_sub(1));
                self.list.scroll_to(gpui::ListOffset {
                    item_ix: carousel::CENTER_COPY * cycle_len + local_ix,
                    offset_in_item: prev_top.offset_in_item,
                });
            } else {
                self.list.scroll_to(gpui::ListOffset {
                    item_ix: prev_top.item_ix.min(virtual_count.saturating_sub(1)),
                    offset_in_item: prev_top.offset_in_item,
                });
            }

            self.layout = layout;
            self.last_columns = columns;
            self.is_looped = loop_enabled;
            self.last_cycle_len = cycle_len;
        }

        self.scrollbar.update(&rows, loop_enabled);
        let rows = Rc::new(rows);
        self.rows_cache = Some(CachedProxyRows {
            filter_key: cache_key,
            expansion_gen: self.expansion_gen,
            columns,
            expanded_snapshot: s.proxies_ui.expanded_groups.clone(),
            animating,
            rows: rows.clone(),
            cycle_height,
            is_looped: loop_enabled,
            has_groups,
            all_expanded,
        });

        (rows, loop_enabled, has_groups, all_expanded)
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
        let tour_open = s.tour_open;

        let title = cx.t("proxies", "proxies");
        let base_testing = cx.t("proxies", "testing");
        let base_test_latency = cx.t("proxies", "testLatency");
        let test_all_lbl = if testing_all {
            base_testing.clone()
        } else {
            base_test_latency.clone()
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
                            .rounded(px(10.0))
                            .bg(if testing_all {
                                p.primary.opacity(0.14 + 0.08 * border_pulse)
                            } else {
                                crate::components::tonal_control_bg(&p)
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
                                let hover_bg = crate::components::tonal_control_hover_bg(&p);
                                let active_bg = crate::components::tonal_control_active_bg(&p);
                                b.hover(move |st| st.bg(hover_bg)).active(move |st| {
                                    st.bg(active_bg)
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
                                [base_test_latency, base_testing],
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
        let content_w = content_viewport_size(self.state.read(cx), window).width;
        let (padding, gap) = page_spacing_for(content_w);
        let p = cx.palette().clone();

        // Adaptive column count from actual available list width (1..5 columns).
        let list_w = f32::from(content_w) - 2.0 * f32::from(padding) - crate::components::SCROLLBAR_GUTTER;
        let columns: usize = if list_w >= 1520.0 {
            5
        } else if list_w >= 1140.0 {
            4
        } else if list_w >= 780.0 {
            3
        } else if list_w >= 480.0 {
            2
        } else {
            1
        };
        let animate = window.is_window_active() && !reduced_motion();
        let now = Instant::now();
        let vp_h = f32::from(self.list.viewport_bounds().size.height);
        let (rows, loop_enabled, has_groups, all_expanded) =
            self.build_proxy_list_rows(columns, vp_h, animate, now, window, cx);
        let no_matches = has_groups && rows.is_empty();
        if has_groups && !no_matches && vp_h <= 0.0 {
            window.request_animation_frame();
        }
        if loop_enabled && !self.list.is_scrollbar_dragging() {
            if let Some(recentered) =
                carousel::recentered_offset(self.list.logical_scroll_top(), rows.len())
            {
                self.list.scroll_to(recentered);
            }
        }
        let virtual_count = if loop_enabled {
            rows.len() * carousel::LOOP_COPIES
        } else {
            rows.len()
        };
        let carousel_transforms = carousel::compute_carousel_transforms(
            &rows,
            virtual_count,
            loop_enabled,
            &self.list,
            &self.scrollbar,
            !reduced_motion(),
        );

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
        let result_opacity = if self.results.is_empty() {
            HashMap::new()
        } else {
            self.results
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
                .collect::<HashMap<_, _>>()
        };
        let providers_open = s.proxies_ui.providers_open;
        let service_check_node = s.proxies_ui.service_check_node.clone();
        let any_testing = testing_all
            || !s.proxies_ui.testing_groups.is_empty()
            || !s.proxies_ui.testing_nodes.is_empty();
        let (spin_phase, border_pulse) = if any_testing && animate {
            // Pace delay-test spinner/pulse redraws to ~30 FPS instead of 144Hz full-grid frames.
            if !self.anim_timer_active {
                self.anim_timer_active = true;
                cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(33))
                            .await;
                        let keep_going = this
                            .update(cx, |this, cx| {
                                let s = this.state.read(cx);
                                let still_testing = s.proxies_ui.testing_all
                                    || !s.proxies_ui.testing_groups.is_empty()
                                    || !s.proxies_ui.testing_nodes.is_empty();
                                if this.window_active && still_testing && !reduced_motion() {
                                    cx.notify();
                                    true
                                } else {
                                    this.anim_timer_active = false;
                                    if this.window_active {
                                        cx.notify();
                                    }
                                    false
                                }
                            })
                            .unwrap_or(false);
                        if !keep_going {
                            break;
                        }
                    }
                })
                .detach();
            }
            let t = self.anim_start.elapsed().as_secs_f32();
            let phase = (t / 0.8) * std::f32::consts::TAU;
            let pulse = 0.65 * pulse_alpha(t, 1.6);
            (phase, pulse)
        } else {
            (0.0_f32, 0.5_f32)
        };

        let testing_lbl: SharedString = cx.t("proxies", "testing").into();
        let state_for_list = self.state.clone();
        let p_list = p.clone();
        let timeout_lbl: SharedString = cx.t("proxies", "timeout").into();
        let test_group_lbl: SharedString = cx.t("proxies", "testGroup").into();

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
            // Virtualized Proxy Groups & multi-column Node Grid as a single vertical 3D carousel.
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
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
                        };
                        el.child(
                            div()
                                .relative()
                                .flex_1()
                                .min_w(px(0.0))
                                .min_h(px(0.0))
                                .w_full()
                                .overflow_hidden()
                                .child(
                                    list(self.list.clone(), move |v_idx, _win, cx| {
                                        let cycle_len = rows.len().max(1);
                                        let local_idx = v_idx % cycle_len;
                                        let copy_idx = if loop_enabled { v_idx / cycle_len } else { 0 };
                                        let suppress_bottom_pad =
                                            loop_enabled && local_idx + 1 == cycle_len;
                                        render_proxy_list_row(
                                            v_idx,
                                            copy_idx,
                                            &rows[local_idx],
                                            &render_ctx,
                                            carousel_transforms.get(v_idx),
                                            suppress_bottom_pad,
                                            cx,
                                        )
                                    })
                                    .size_full()
                                    .pr(px(crate::components::SCROLLBAR_GUTTER)),
                                )
                                .when(!loop_enabled, |el| el.vertical_scrollbar(&self.scrollbar))
                                .when(loop_enabled, |el| {
                                    el.child(carousel::render_loop_scrollbar(
                                        self.scrollbar.clone(),
                                        p.foreground.opacity(0.35),
                                        p.foreground.opacity(0.55),
                                    ))
                                }),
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

#[cfg(test)]
mod carousel_seam_tests {
    use super::*;
    use crate::init_gpui_headless;
    use crate::state::{CoreServices, NoopDesktopHooks};
    use gpui::{AppContext as _, Modifiers, ScrollDelta, ScrollEvent, TestAppContext, TouchPhase, point, size};
    use gpui_component::scroll::ScrollbarHandle as _;
    use qzyrium_core::{MihomoApiClient, ProfileManager, ProxyGroup, SettingService};
    use std::sync::Arc;

    fn sample_groups() -> Vec<ProxyGroup> {
        vec![
            ProxyGroup {
                name: "Auto".to_string(),
                group_type: "URLTest".to_string(),
                now: "EU-1".to_string(),
                all: (1..=6).map(|i| format!("EU-{i}")).collect(),
                hidden: false,
                icon: None,
            },
            ProxyGroup {
                name: "Germany".to_string(),
                group_type: "Fallback".to_string(),
                now: "DE-1".to_string(),
                all: (1..=6).map(|i| format!("DE-{i}")).collect(),
                hidden: false,
                icon: None,
            },
            ProxyGroup {
                name: "Finland".to_string(),
                group_type: "Selector".to_string(),
                now: "FI-1".to_string(),
                all: (1..=6).map(|i| format!("FI-{i}")).collect(),
                hidden: false,
                icon: None,
            },
            ProxyGroup {
                name: "Netherlands".to_string(),
                group_type: "Selector".to_string(),
                now: "NL-1".to_string(),
                all: vec!["NL-1".to_string(), "NL-2".to_string()],
                hidden: false,
                icon: None,
            },
            ProxyGroup {
                name: "Sweden".to_string(),
                group_type: "Selector".to_string(),
                now: "SE-1".to_string(),
                all: vec!["SE-1".to_string(), "SE-2".to_string()],
                hidden: false,
                icon: None,
            },
            ProxyGroup {
                name: "Poland".to_string(),
                group_type: "Selector".to_string(),
                now: "PL-1".to_string(),
                all: vec!["PL-1".to_string(), "PL-2".to_string()],
                hidden: false,
                icon: None,
            },
            ProxyGroup {
                name: "UK".to_string(),
                group_type: "Selector".to_string(),
                now: "UK-1".to_string(),
                all: vec!["UK-1".to_string(), "UK-2".to_string()],
                hidden: false,
                icon: None,
            },
            ProxyGroup {
                name: "US".to_string(),
                group_type: "Selector".to_string(),
                now: "US-1".to_string(),
                all: vec!["US-1".to_string(), "US-2".to_string()],
                hidden: false,
                icon: None,
            },
            ProxyGroup {
                name: "EmptyGroup".to_string(),
                group_type: "Selector".to_string(),
                now: String::new(),
                all: Vec::new(),
                hidden: false,
                icon: None,
            },
            ProxyGroup {
                name: "Fallback".to_string(),
                group_type: "Fallback".to_string(),
                now: "Auto".to_string(),
                all: vec!["Auto".to_string(), "DIRECT".to_string()],
                hidden: false,
                icon: None,
            },
        ]
    }

    fn circular_delta(new_pos: f32, old_pos: f32, total_h: f32) -> f32 {
        let mut d = new_pos - old_pos;
        if d > total_h * 0.5 {
            d -= total_h;
        } else if d < -total_h * 0.5 {
            d += total_h;
        }
        d
    }

    #[gpui::test]
    fn diagnose_loop_seam_scrolling(cx: &mut TestAppContext) {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("tokio runtime");
        let data_dir =
            std::env::temp_dir().join(format!("qzyrium-carousel-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&data_dir).expect("create test dir");
        let services = Arc::new(CoreServices {
            app_version: "0.4.1-test".to_string(),
            tokio: rt.handle().clone(),
            data_dir: data_dir.clone(),
            settings: Arc::new(SettingService::new(&data_dir)),
            profiles: Arc::new(ProfileManager::new(&data_dir)),
            api_client: Arc::new(MihomoApiClient::new(0, None)),
            hooks: Arc::new(NoopDesktopHooks),
        });

        cx.update(|app| {
            init_gpui_headless(app, "ru", "dark", &[]);
        });

        let window = cx.add_window(move |window, cx| {
            let state = cx.new(|cx| {
                let mut s = AppState::new(services.clone(), cx);
                s.proxies_ui.groups = sample_groups();
                s.proxies_ui.expanded_groups.insert("Auto".to_string());
                s.proxies_ui.expanded_groups.insert("Germany".to_string());
                s.proxies_ui.expanded_groups.insert("Finland".to_string());
                s.proxies_ui.expanded_groups.insert("EmptyGroup".to_string());
                s
            });
            ProxiesPageView::new(state, window, cx)
        });

        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.simulate_resize(size(px(900.0), px(600.0)));
        vcx.run_until_parked();
        let _ = vcx.refresh();
        vcx.run_until_parked();

        // Capture metrics via window root entity.
        let root_entity = window
            .root(&mut vcx)
            .expect("root view");

        let (cycle_len, total_h, is_looped, vp_h) = root_entity.read_with(&vcx, |v, _| {
            let m = v.scrollbar.borrow_metrics();
            (
                m.cycle_len(),
                m.total_height(),
                v.is_looped,
                f32::from(v.list.viewport_bounds().size.height),
            )
        });
        eprintln!(
            "[diag] initial: cycle_len={cycle_len}, total_h={total_h}, is_looped={is_looped}, vp_h={vp_h}"
        );
        assert!(is_looped, "expected looped carousel");

        let mut height_mismatches = Vec::new();
        let mut delta_mismatches = Vec::new();
        let mut transform_mismatches = Vec::new();
        let mut recenter_up_count = 0usize;
        let mut recenter_down_count = 0usize;

        let check_heights_and_transforms = |label: &str,
                                            vcx: &gpui::VisualTestContext,
                                            h_out: &mut Vec<String>,
                                            t_out: &mut Vec<String>| {
            root_entity.read_with(vcx, |v, _| {
                let top = v.list.logical_scroll_top();
                let vp = v.list.viewport_bounds();
                let vp_h_cur = f32::from(vp.size.height);
                let vp_w_cur = f32::from(vp.size.width);
                let rows = v
                    .rows_cache
                    .as_ref()
                    .map(|c| c.rows.clone())
                    .expect("rows cache");
                let virtual_count = cycle_len * carousel::LOOP_COPIES;
                let transforms = carousel::compute_carousel_transforms(
                    &rows,
                    virtual_count,
                    v.is_looped,
                    &v.list,
                    &v.scrollbar,
                    true,
                );
                let m = v.scrollbar.borrow_metrics();
                let mut cursor_y = -f32::from(top.offset_in_item);
                for offset in 0..16 {
                    let ix = top.item_ix + offset;
                    if ix >= virtual_count {
                        break;
                    }
                    let expected_h = m.row_height(ix % cycle_len);
                    let top_y = cursor_y;
                    cursor_y += expected_h;

                    if let Some(b) = v.list.bounds_for_item(ix) {
                        let actual_h = f32::from(b.size.height);
                        if (actual_h - expected_h).abs() > 0.5 {
                            h_out.push(format!(
                                "{label}: ix={ix} (local={}) actual_h={actual_h:.2} expected_h={expected_h:.2}",
                                ix % cycle_len
                            ));
                        }
                    }

                    let expected_t = carousel::compute_row_transform_with_strength(
                        top_y + expected_h * 0.5,
                        vp_h_cur,
                        vp_w_cur,
                        1.0,
                        1.0,
                    );
                    let actual_t = transforms.get(ix);
                    if (actual_t.inset_x - expected_t.inset_x).abs() > 0.5
                        || (actual_t.opacity - expected_t.opacity).abs() > 0.02
                    {
                        t_out.push(format!(
                            "{label}: ix={ix} inset=({:.2} vs {:.2}) opacity=({:.3} vs {:.3})",
                            actual_t.inset_x,
                            expected_t.inset_x,
                            actual_t.opacity,
                            expected_t.opacity
                        ));
                    }
                    if top_y > vp_h_cur + 180.0 {
                        break;
                    }
                }
            });
        };

        let scroll_step = |label: &str,
                           delta_y: f32,
                           vcx: &mut gpui::VisualTestContext,
                           height_mismatches: &mut Vec<String>,
                           delta_mismatches: &mut Vec<String>,
                           transform_mismatches: &mut Vec<String>,
                           recenter_up: &mut usize,
                           recenter_down: &mut usize| {
            let (old_ix, old_pos) = root_entity.read_with(vcx, |v, _| {
                let top = v.list.logical_scroll_top();
                let pos = -f32::from(v.scrollbar.offset().y);
                (top.item_ix, pos)
            });

            vcx.simulate_event(ScrollEvent {
                position: point(px(450.0), px(350.0)),
                delta: ScrollDelta::Pixels(point(px(0.0), px(delta_y))),
                modifiers: Modifiers::none(),
                touch_phase: TouchPhase::Moved,
                ..Default::default()
            });
            vcx.run_until_parked();
            let _ = vcx.refresh();
            vcx.run_until_parked();

            let (new_ix, new_off, new_pos) = root_entity.read_with(vcx, |v, _| {
                let top = v.list.logical_scroll_top();
                let pos = -f32::from(v.scrollbar.offset().y);
                (top.item_ix, f32::from(top.offset_in_item), pos)
            });

            let old_copy = old_ix / cycle_len;
            let new_copy = new_ix / cycle_len;
            if new_copy < old_copy && delta_y < 0.0 {
                *recenter_down += 1;
                eprintln!(
                    "[diag] RECENTER DOWN at {label}: copy {old_copy}->{new_copy}, ix {old_ix}->{new_ix}, pos {old_pos:.2}->{new_pos:.2}, off={new_off:.2}"
                );
            } else if new_copy > old_copy && delta_y > 0.0 {
                *recenter_up += 1;
                eprintln!(
                    "[diag] RECENTER UP at {label}: copy {old_copy}->{new_copy}, ix {old_ix}->{new_ix}, pos {old_pos:.2}->{new_pos:.2}, off={new_off:.2}"
                );
            }

            let actual_dy = circular_delta(new_pos, old_pos, total_h);
            let expected_dy = -delta_y;
            if (actual_dy - expected_dy).abs() > 1.0 {
                delta_mismatches.push(format!(
                    "{label}: expected_dy={expected_dy:.2}, actual_dy={actual_dy:.2} (old_ix={old_ix}->{new_ix}, old_pos={old_pos:.2}->{new_pos:.2}, off={new_off:.2})"
                ));
            }
            check_heights_and_transforms(label, vcx, height_mismatches, transform_mismatches);
        };

        assert!(total_h > 1400.0, "expected taller cycle > 1400px, got {total_h}");

        // 1. Scroll UP FIRST directly from initial open (copy 3, idx 0 — right at CycleDivider).
        let fast_up_steps = ((total_h * 2.0) / 180.0).ceil() as usize;
        for i in 0..fast_up_steps {
            scroll_step(
                &format!("up-fast-first-{i}"),
                180.0,
                &mut vcx,
                &mut height_mismatches,
                &mut delta_mismatches,
                &mut transform_mismatches,
                &mut recenter_up_count,
                &mut recenter_down_count,
            );
        }

        // 2. Slow scroll UP across 2.5 cycles.
        let slow_steps = ((total_h * 2.5) / 25.0).ceil() as usize;
        for i in 0..slow_steps {
            scroll_step(
                &format!("up-slow-{i}"),
                25.0,
                &mut vcx,
                &mut height_mismatches,
                &mut delta_mismatches,
                &mut transform_mismatches,
                &mut recenter_up_count,
                &mut recenter_down_count,
            );
        }

        // 3. Slow scroll DOWN across 2.5 cycles.
        for i in 0..slow_steps {
            scroll_step(
                &format!("down-slow-{i}"),
                -25.0,
                &mut vcx,
                &mut height_mismatches,
                &mut delta_mismatches,
                &mut transform_mismatches,
                &mut recenter_up_count,
                &mut recenter_down_count,
            );
        }

        // 4. Fast flicks DOWN across 2 cycles.
        let fast_down_steps = ((total_h * 2.0) / 180.0).ceil() as usize;
        for i in 0..fast_down_steps {
            scroll_step(
                &format!("down-fast-{i}"),
                -180.0,
                &mut vcx,
                &mut height_mismatches,
                &mut delta_mismatches,
                &mut transform_mismatches,
                &mut recenter_up_count,
                &mut recenter_down_count,
            );
        }

        eprintln!(
            "[diag] recenter_down={recenter_down_count}, recenter_up={recenter_up_count}, height_mismatches={}, delta_mismatches={}, transform_mismatches={}",
            height_mismatches.len(),
            delta_mismatches.len(),
            transform_mismatches.len()
        );
        for m in height_mismatches.iter().take(15) {
            eprintln!("[height] {m}");
        }
        for m in delta_mismatches.iter().take(15) {
            eprintln!("[delta] {m}");
        }
        for m in transform_mismatches.iter().take(15) {
            eprintln!("[transform] {m}");
        }

        let _ = std::fs::remove_dir_all(&data_dir);

        assert!(recenter_down_count > 0, "did not trigger recenter down");
        assert!(recenter_up_count > 0, "did not trigger recenter up");
        assert!(
            height_mismatches.is_empty(),
            "height mismatches detected: {}",
            height_mismatches.len()
        );
        assert!(
            delta_mismatches.is_empty(),
            "delta mismatches detected: {}",
            delta_mismatches.len()
        );
        assert!(
            transform_mismatches.is_empty(),
            "transform mismatches detected: {}",
            transform_mismatches.len()
        );
    }
}
