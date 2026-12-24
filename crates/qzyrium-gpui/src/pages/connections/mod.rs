//! ConnectionsPage adapted from `QzyriumVPN/src/renderer/src/pages/ConnectionsPage.tsx`.
//! Includes default ProcessGroupCard view + Level-2 ProcessGroupHero drilldown, Protocol & Sort filters,
//! 5-section ConnectionDetailsDialog with copy actions, and editable QuickRuleDialog with real proxy groups.

mod details_dialog;
mod list;
mod list_rows;
mod quick_rule_dialog;
mod traffic_value;

use crate::components::{content_viewport_size, page_spacing_for};
use crate::i18n::ActiveI18n;
use crate::state::{AppState, ConnectionSortMode};
use crate::theme::ActiveQzyriumPalette;
use details_dialog::render_connection_details_dialog;
use gpui::{
    AppContext, Context, Entity, IntoElement, ParentElement, Render, Styled, Subscription,
    UniformListScrollHandle, Window, div, prelude::FluentBuilder as _,
};
use gpui_component::input::{InputEvent, InputState, TextareaState};
use quick_rule_dialog::quick_rule_candidates;
use std::collections::BTreeMap;
use std::rc::Rc;

/// Format a Mihomo proxy chain from origin -> exit using consistent directional arrows.
pub(super) fn format_chain(chains: &[String]) -> String {
    let total_len: usize = chains.iter().map(|s| s.len()).sum::<usize>()
        + chains.len().saturating_sub(1) * " → ".len();
    let mut out = String::with_capacity(total_len);
    for (i, item) in chains.iter().rev().enumerate() {
        if i > 0 {
            out.push_str(" → ");
        }
        out.push_str(item);
    }
    out
}

#[derive(PartialEq, Eq)]
struct ConnectionsCacheKey {
    connections_version: u64,
    items_ptr: usize,
    items_len: usize,
    query: String,
    proto: String,
    sort_mode: ConnectionSortMode,
    group_by_process: bool,
    selected_process: Option<String>,
}

use crate::format::contains_ci;

#[derive(PartialEq, Eq)]
struct PulseSyncKey {
    connections_version: u64,
    items_ptr: usize,
    items_len: usize,
    group_by_process: bool,
    selected_process: Option<String>,
    selected_id: Option<String>,
    query: String,
    proto: String,
    low_memory: bool,
    animate_pulse: bool,
}

pub struct ConnectionsPageView {
    state: Entity<AppState>,
    search_input: Entity<InputState>,
    quick_payload_input: Entity<TextareaState>,
    proc_scroll: UniformListScrollHandle,
    flat_scroll: UniformListScrollHandle,
    quick_rule_type: String,
    quick_rule_target_proxy: String,
    quick_rule_position: String,
    quick_rule_last_seed: String,
    quick_rule_error: Option<String>,
    hovered_row: Option<String>,
    cache_key: Option<ConnectionsCacheKey>,
    cached_filtered: Rc<Vec<usize>>,
    cached_proc_groups: Rc<Vec<list::ProcGroupSummary>>,
    traffic_pulses: traffic_value::TrafficPulseTracker,
    pulse_sync_key: Option<PulseSyncKey>,
    cached_active_pulses: Rc<traffic_value::ActivePulseMap>,
    _subs: Vec<Subscription>,
}

impl ConnectionsPageView {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let placeholder = cx.t("connections", "searchHostProcessOrRoutingRule");
        let query = state.read(cx).connections_ui.search_query.clone();
        let (search_input, sub1) = super::search_field(
            &state,
            placeholder,
            &query,
            |s, q| s.connections_ui.search_query = q,
            window,
            cx,
        );
        let quick_payload_input =
            cx.new(|cx| TextareaState::new(window, cx).placeholder("example.com"));
        let sub2 = cx.observe(&state, |_, _, cx| cx.notify());
        let sub3 = cx.subscribe(&quick_payload_input, |this, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                this.quick_rule_error = None;
                cx.notify();
            }
        });
        Self {
            state,
            search_input,
            quick_payload_input,
            proc_scroll: UniformListScrollHandle::new(),
            flat_scroll: UniformListScrollHandle::new(),
            quick_rule_type: "DOMAIN-SUFFIX".to_string(),
            quick_rule_target_proxy: "DIRECT".to_string(),
            quick_rule_position: "top".to_string(),
            quick_rule_last_seed: String::new(),
            quick_rule_error: None,
            hovered_row: None,
            cache_key: None,
            cached_filtered: Rc::default(),
            cached_proc_groups: Rc::default(),
            traffic_pulses: traffic_value::TrafficPulseTracker::default(),
            pulse_sync_key: None,
            cached_active_pulses: Rc::default(),
            _subs: vec![sub1, sub2, sub3],
        }
    }

    pub(super) fn set_row_hover(&mut self, key: String, hovered: bool, cx: &mut Context<Self>) {
        if hovered {
            if self.hovered_row.as_deref() != Some(key.as_str()) {
                self.hovered_row = Some(key);
                cx.notify();
            }
        } else if self.hovered_row.as_deref() == Some(key.as_str()) {
            self.hovered_row = None;
            cx.notify();
        }
    }

    pub(super) fn clear_row_hover(&mut self) {
        self.hovered_row = None;
    }

    pub fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = gpui::Focusable::focus_handle(self.search_input.read(cx), cx);
        window.focus(&handle, cx);
    }
}

impl Render for ConnectionsPageView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let s = self.state.read(cx);
        let paused = s.connections_ui.paused;
        let low_memory = s.settings["general"]["lowMemoryMode"]
            .as_bool()
            .unwrap_or(false);
        let animate_pulse =
            !low_memory && window.is_window_active() && !crate::components::reduced_motion();
        let query = s.connections_ui.search_query.trim().to_lowercase();
        let proto = s.connections_ui.protocol_filter.clone();
        let sort_mode = s.connections_ui.sort_mode;
        let group_by_process = s.connections_ui.group_by_process;
        let selected_process = s.connections_ui.selected_process.clone();
        let selected_id = s.connections_ui.selected_id.clone();
        let selected_snapshot = s.connections_ui.selected_snapshot.clone();
        let quick_target = s.connections_ui.quick_rule_target.clone();
        let tour_open = s.tour_open;
        let connections_version = s.connections_version;
        let all_items = s.connections_ui.items.clone();
        let emoji_paths = s.emoji_paths.clone();
        let available_groups: Vec<String> = s
            .selectable_proxy_groups()
            .map(|g| g.name.clone())
            .collect();

        // Sync quick rule modal seed when target changes; reset on close (mirrors Electron QuickRuleDialog.tsx)
        if let Some(ref qt) = quick_target {
            let seed = format!("{}|{}|{}|{}", qt.host, qt.process, qt.process_path, qt.dest_ip);
            if seed != self.quick_rule_last_seed {
                self.quick_rule_last_seed = seed;
                self.quick_rule_position = "top".to_string();
                self.quick_rule_target_proxy = "DIRECT".to_string();
                self.quick_rule_error = None;
                let candidates = quick_rule_candidates(qt);
                if let Some((rt, val)) = candidates.first() {
                    self.quick_rule_type = rt.clone();
                    let val = val.clone();
                    self.quick_payload_input
                        .update(cx, |inp, cx| inp.set_value(val, window, cx));
                } else {
                    self.quick_rule_type = "DOMAIN-SUFFIX".to_string();
                    self.quick_payload_input
                        .update(cx, |inp, cx| inp.set_value("", window, cx));
                }
            }
        } else if !self.quick_rule_last_seed.is_empty() {
            self.quick_rule_last_seed.clear();
            self.quick_rule_error = None;
        }

        // Auto-exit Level-2 process drilldown if all connections for `selected_process` closed (matches classic)
        let selected_process = if let Some(ref proc_name) = selected_process {
            if all_items.iter().any(|c| c.display_process() == proc_name) {
                selected_process
            } else {
                let st_reset = self.state.clone();
                cx.defer(move |cx| {
                    st_reset.update(cx, |s, cx| {
                        s.connections_ui.selected_process = None;
                        cx.notify();
                    });
                });
                None
            }
        } else {
            None
        };

        let cache_key = ConnectionsCacheKey {
            connections_version,
            items_ptr: std::sync::Arc::as_ptr(&all_items) as usize,
            items_len: all_items.len(),
            query: query.clone(),
            proto: proto.clone(),
            sort_mode,
            group_by_process,
            selected_process: selected_process.clone(),
        };
        if self.cache_key.as_ref() != Some(&cache_key) {
            // Filter items by query, protocol, and drilldown process
            let mut filtered: Vec<usize> = (0..all_items.len())
                .filter(|&idx| {
                    let c = &all_items[idx];
                    if let Some(ref proc_name) = selected_process {
                        if c.display_process() != proc_name {
                            return false;
                        }
                    }
                    if proto != "all" && !c.network.eq_ignore_ascii_case(&proto) {
                        return false;
                    }
                    if !query.is_empty() {
                        let matched = query.split_whitespace().all(|tok| {
                            contains_ci(&c.host, tok)
                                || contains_ci(&c.sniff_host, tok)
                                || contains_ci(&c.destination, tok)
                                || contains_ci(&c.process, tok)
                                || contains_ci(&c.process_path, tok)
                                || contains_ci(&c.rule, tok)
                                || c.chains.iter().any(|ch| contains_ci(ch, tok))
                        });
                        if !matched {
                            return false;
                        }
                    }
                    true
                })
                .collect();

            // Skip sorting discarded flat rows when rendering top-level process groups.
            if !(group_by_process && selected_process.is_none()) {
                match sort_mode {
                    ConnectionSortMode::Traffic => {
                        filtered.sort_by_key(|&i| {
                            std::cmp::Reverse(all_items[i].download + all_items[i].upload)
                        });
                    }
                    ConnectionSortMode::Time => {
                        filtered.sort_by(|&a, &b| all_items[b].start.cmp(&all_items[a].start));
                    }
                    ConnectionSortMode::Process => {
                        filtered.sort_by_cached_key(|&i| all_items[i].display_process().to_lowercase());
                    }
                }
            }

            // Build process groups when in top-level grouped mode
            let mut proc_groups: Vec<list::ProcGroupSummary> = Vec::new();
            if group_by_process && selected_process.is_none() {
                let mut map: BTreeMap<String, (String, usize, u64, u64, &str)> = BTreeMap::new();
                for &i in &filtered {
                    let c = &all_items[i];
                    let pname = c.display_process().to_string();
                    let entry = map
                        .entry(pname)
                        .or_insert_with(|| (c.process_path.clone(), 0, 0, 0, c.start.as_str()));
                    if entry.0.is_empty() && !c.process_path.is_empty() {
                        entry.0 = c.process_path.clone();
                    }
                    entry.1 += 1;
                    entry.2 += c.download;
                    entry.3 += c.upload;
                    if c.start.as_str() > entry.4 {
                        entry.4 = c.start.as_str();
                    }
                }
                let mut keyed: Vec<(list::ProcGroupSummary, &str)> = map
                    .into_iter()
                    .map(|(name, (path, cnt, dl, ul, newest))| ((name, path, cnt, dl, ul), newest))
                    .collect();
                match sort_mode {
                    ConnectionSortMode::Traffic => {
                        keyed.sort_by_key(|(g, _)| std::cmp::Reverse(g.3 + g.4));
                    }
                    ConnectionSortMode::Time => {
                        keyed.sort_by(|(a, a_t), (b, b_t)| {
                            b_t.cmp(a_t).then_with(|| (b.3 + b.4).cmp(&(a.3 + a.4)))
                        });
                    }
                    ConnectionSortMode::Process => {
                        keyed.sort_by_cached_key(|(g, _)| g.0.to_lowercase());
                    }
                }
                proc_groups = keyed.into_iter().map(|(g, _)| g).collect();
            }

            self.cached_filtered = Rc::new(filtered);
            self.cached_proc_groups = Rc::new(proc_groups);
            self.cache_key = Some(cache_key);
        }

        let selected_conn = selected_id.as_ref().and_then(|id| {
            all_items
                .iter()
                .find(|c| c.id == *id)
                .cloned()
                .or_else(|| {
                    selected_snapshot
                        .as_ref()
                        .filter(|snap| snap.id == *id)
                        .cloned()
                })
        });

        let has_connections = !all_items.is_empty();
        let filtered_rc = self.cached_filtered.clone();
        let proc_groups_rc = self.cached_proc_groups.clone();
        let filtered_count = filtered_rc.len();
        let proc_count = proc_groups_rc.len();

        let pulse_sync_key = PulseSyncKey {
            connections_version,
            items_ptr: std::sync::Arc::as_ptr(&all_items) as usize,
            items_len: all_items.len(),
            group_by_process,
            selected_process: selected_process.clone(),
            selected_id: selected_id.clone(),
            query: query.clone(),
            proto: proto.clone(),
            low_memory,
            animate_pulse,
        };
        if self.pulse_sync_key.as_ref() != Some(&pulse_sync_key) {
            if low_memory || !animate_pulse {
                self.traffic_pulses.clear_and_shrink();
                self.cached_active_pulses = Rc::default();
            } else {
                let now = std::time::Instant::now();
                self.traffic_pulses.begin_sync();
                if group_by_process && selected_process.is_none() {
                    for (proc_name, _, _, dl, ul) in proc_groups_rc.iter() {
                        self.traffic_pulses.observe_pair_at(
                            traffic_value::PulseTarget::Proc(proc_name.clone()),
                            *dl,
                            *ul,
                            now,
                        );
                    }
                } else {
                    for &idx in filtered_rc.iter() {
                        let conn = &all_items[idx];
                        self.traffic_pulses.observe_pair_at(
                            traffic_value::PulseTarget::Conn(conn.id.clone()),
                            conn.download,
                            conn.upload,
                            now,
                        );
                    }
                }
                if selected_process.is_some() {
                    let total_dl: u64 = filtered_rc.iter().map(|&i| all_items[i].download).sum();
                    let total_ul: u64 = filtered_rc.iter().map(|&i| all_items[i].upload).sum();
                    self.traffic_pulses.observe_pair_at(
                        traffic_value::PulseTarget::Hero,
                        total_dl,
                        total_ul,
                        now,
                    );
                }
                if let Some(ref conn) = selected_conn {
                    self.traffic_pulses.observe_pair_at(
                        traffic_value::PulseTarget::Detail(conn.id.clone()),
                        conn.download,
                        conn.upload,
                        now,
                    );
                }
                self.traffic_pulses.finish_sync();
                self.cached_active_pulses = Rc::new(self.traffic_pulses.active_pulses(now));
            }
            self.pulse_sync_key = Some(pulse_sync_key);
        }
        let active_pulses = self.cached_active_pulses.clone();
        let hero_key_prefix = selected_process
            .as_ref()
            .map(|proc_name| format!("hero:{proc_name}:{query}:{proto}"));

        let (padding, gap) = page_spacing_for(content_viewport_size(self.state.read(cx), window).width);
        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .p(padding)
            .gap(gap)
            // Header: [Back?] + h1 + Segmented view switcher + Count badge left | Destructive action right
            .child(self.render_header(
                &p,
                tour_open,
                group_by_process,
                selected_process.is_some(),
                has_connections,
                paused,
                proc_count,
                filtered_count,
                cx,
            ))
            // Toolbar: Adaptive Search left | [Protocol filter -> Sort -> Pause switch] right
            .child(self.render_toolbar(&p, proto, sort_mode, paused, cx))
            // Level-2 ProcessGroupHero when drilled down into a process
            .when_some(selected_process.clone(), |el, proc_name| {
                let hero_prefix = hero_key_prefix.as_deref().unwrap_or("");
                let (dl_pulse, ul_pulse) = active_pulses
                    .get(&traffic_value::PulseTarget::Hero)
                    .copied()
                    .unwrap_or((None, None));
                el.child(self.render_process_hero(
                    &p,
                    proc_name,
                    &filtered_rc,
                    &all_items,
                    hero_prefix,
                    dl_pulse,
                    ul_pulse,
                    animate_pulse,
                    cx,
                ))
            })
            // Virtualized Content List (`uniform_list` for both ProcessGroupCards and Flat ConnectionCards)
            .child(self.render_content_list(
                &p,
                &query,
                group_by_process,
                selected_process.is_none(),
                paused,
                filtered_count,
                proc_count,
                proc_groups_rc,
                filtered_rc,
                all_items,
                emoji_paths,
                active_pulses.clone(),
                animate_pulse,
                cx,
            ))
            // 5-Section ConnectionDetailsDialog
            .when_some(selected_conn, |el, conn| {
                let (dl_pulse, ul_pulse) = active_pulses
                    .get(&traffic_value::PulseTarget::Detail(conn.id.clone()))
                    .copied()
                    .unwrap_or((None, None));
                el.child(render_connection_details_dialog(
                    self.state.clone(),
                    conn,
                    dl_pulse,
                    ul_pulse,
                    animate_pulse,
                    window,
                    cx,
                ))
            })
            // QuickRuleDialog with editable payload & real proxy groups
            .when_some(quick_target, |el, qt| {
                el.child(self.render_quick_rule_dialog(available_groups, qt, window, cx))
            })
    }
}

use qzyrium_core::net::extract_domain_suffix;

#[cfg(test)]
mod suffix_tests {
    use super::extract_domain_suffix;

    #[test]
    fn handles_standard_and_two_level_public_suffixes() {
        assert_eq!(extract_domain_suffix("sub.api.example.com"), "example.com");
        assert_eq!(extract_domain_suffix("www.bbc.co.uk"), "bbc.co.uk");
        assert_eq!(extract_domain_suffix("cdn.news.com.au"), "news.com.au");
        assert_eq!(extract_domain_suffix("sub.site.spb.ru."), "site.spb.ru");
        assert_eq!(extract_domain_suffix("localhost"), "localhost");
    }
}
