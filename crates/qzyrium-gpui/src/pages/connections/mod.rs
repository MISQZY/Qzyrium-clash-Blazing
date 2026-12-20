//! ConnectionsPage adapted from `QzyriumVPN/src/renderer/src/pages/ConnectionsPage.tsx`.
//! Includes default ProcessGroupCard view + Level-2 ProcessGroupHero drilldown, Protocol & Sort filters,
//! 5-section ConnectionDetailsDialog with copy actions, and editable QuickRuleDialog with real proxy groups.

mod details_dialog;
mod list;
mod list_rows;
mod quick_rule_dialog;

use crate::components::page_spacing;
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
        let query = s.connections_ui.search_query.trim().to_ascii_lowercase();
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
                        let hay = format!(
                            "{} {} {} {} {} {} {}",
                            c.host,
                            c.sniff_host,
                            c.destination,
                            c.process,
                            c.process_path,
                            c.rule,
                            c.chains.join(" ")
                        )
                        .to_ascii_lowercase();
                        if !hay.contains(&query) {
                            return false;
                        }
                    }
                    true
                })
                .collect();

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

            // Build process groups when in top-level grouped mode
            let mut proc_groups: Vec<list::ProcGroupSummary> = Vec::new();
            if group_by_process && selected_process.is_none() {
                let mut map: BTreeMap<String, (String, usize, u64, u64)> = BTreeMap::new();
                for &i in &filtered {
                    let c = &all_items[i];
                    let pname = c.display_process().to_string();
                    let entry = map
                        .entry(pname)
                        .or_insert_with(|| (c.process_path.clone(), 0, 0, 0));
                    if entry.0.is_empty() && !c.process_path.is_empty() {
                        entry.0 = c.process_path.clone();
                    }
                    entry.1 += 1;
                    entry.2 += c.download;
                    entry.3 += c.upload;
                }
                proc_groups = map
                    .into_iter()
                    .map(|(name, (path, cnt, dl, ul))| (name, path, cnt, dl, ul))
                    .collect();
                proc_groups.sort_by_key(|g| std::cmp::Reverse(g.3 + g.4));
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

        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .p(page_spacing(window).0)
            .gap(page_spacing(window).1)
            // Header: [Back?] + h1 + Segmented view switcher + Count badge left | Destructive action right
            .child(self.render_header(
                &p,
                tour_open,
                group_by_process,
                selected_process.is_some(),
                has_connections,
                proc_count,
                filtered_count,
                cx,
            ))
            // Toolbar: Adaptive Search left | [Protocol filter -> Sort -> Pause switch] right
            .child(self.render_toolbar(&p, proto, sort_mode, paused, cx))
            // Level-2 ProcessGroupHero when drilled down into a process
            .when_some(selected_process.clone(), |el, proc_name| {
                el.child(self.render_process_hero(&p, proc_name, &filtered_rc, &all_items, cx))
            })
            // Virtualized Content List (`uniform_list` for both ProcessGroupCards and Flat ConnectionCards)
            .child(self.render_content_list(
                &p,
                &query,
                group_by_process,
                selected_process.is_none(),
                filtered_count,
                proc_count,
                proc_groups_rc,
                filtered_rc,
                all_items,
                emoji_paths,
                cx,
            ))
            // 5-Section ConnectionDetailsDialog
            .when_some(selected_conn, |el, conn| {
                el.child(render_connection_details_dialog(self.state.clone(), conn, window, cx))
            })
            // QuickRuleDialog with editable payload & real proxy groups
            .when_some(quick_target, |el, qt| {
                el.child(self.render_quick_rule_dialog(available_groups, qt, cx))
            })
    }
}

fn extract_domain_suffix(host: &str) -> String {
    const TWO_LEVEL_SUFFIXES: &[&str] = &[
        "co.uk", "org.uk", "ac.uk", "gov.uk", "me.uk",
        "com.au", "net.au", "org.au", "edu.au", "gov.au",
        "co.jp", "ne.jp", "or.jp", "ac.jp", "go.jp",
        "co.kr", "or.kr", "ne.kr",
        "com.cn", "net.cn", "org.cn", "gov.cn", "edu.cn",
        "com.br", "net.br", "org.br", "gov.br",
        "com.ua", "org.ua", "net.ua", "gov.ua",
        "com.tr", "org.tr", "net.tr", "gov.tr",
        "com.sg", "com.hk", "com.tw", "org.tw",
        "co.nz", "co.za", "co.in", "co.il",
        "com.mx", "com.ar", "spb.ru", "msk.ru",
    ];
    let clean = host.trim().trim_end_matches('.');
    let parts: Vec<&str> = clean.split('.').filter(|s| !s.is_empty()).collect();
    if parts.len() >= 3 {
        let last_two = format!(
            "{}.{}",
            parts[parts.len() - 2].to_ascii_lowercase(),
            parts[parts.len() - 1].to_ascii_lowercase()
        );
        if TWO_LEVEL_SUFFIXES.contains(&last_two.as_str()) {
            return format!(
                "{}.{}.{}",
                parts[parts.len() - 3],
                parts[parts.len() - 2],
                parts[parts.len() - 1]
            );
        }
    }
    if parts.len() >= 2 {
        format!("{}.{}", parts[parts.len() - 2], parts[parts.len() - 1])
    } else {
        clean.to_string()
    }
}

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
