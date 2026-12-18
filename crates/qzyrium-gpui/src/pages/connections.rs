//! ConnectionsPage adapted from `QzyriumVPN/src/renderer/src/pages/ConnectionsPage.tsx`.
//! Includes default ProcessGroupCard view + Level-2 ProcessGroupHero drilldown, Protocol & Sort filters,
//! 5-section ConnectionDetailsDialog with copy actions, and editable QuickRuleDialog with real proxy groups.

use crate::components::process_icon::process_icon;
use crate::components::{
    app_tooltip, lucide_icon, modal_backdrop, render_emoji_text, render_switch_visual,
    tour_target_probe,
};
use crate::format::{format_bytes_locale, format_elapsed_since_rfc3339_locale};
use crate::components::{page_heading, page_spacing};
use crate::i18n::ActiveI18n;
use crate::state::{AppState, ConnectionSortMode, QuickRuleTarget, ToastKind};
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    Animation, AnimationExt as _, App, AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, Subscription, UniformListScrollHandle, Window, div,
    prelude::FluentBuilder as _, px, svg, uniform_list,
};
use gpui_component::StyledExt;
use gpui_component::button::Button;
use gpui_component::menu::{DropdownMenu, PopupMenuItem};
use gpui_component::input::{Input, InputState};
use gpui_component::scroll::ScrollableElement as _;
use qzyrium_core::ConnectionItem;
use std::collections::BTreeMap;
use std::rc::Rc;

pub struct ConnectionsPageView {
    state: Entity<AppState>,
    search_input: Entity<InputState>,
    quick_payload_input: Entity<InputState>,
    proc_scroll: UniformListScrollHandle,
    flat_scroll: UniformListScrollHandle,
    quick_rule_type: String,
    quick_rule_target_proxy: String,
    quick_rule_position: String,
    quick_rule_last_seed: String,
    hovered_row: Option<String>,
    _subs: Vec<Subscription>,
}

impl ConnectionsPageView {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let placeholder = cx.t("connections", "searchHostProcessOrRoutingRule");
        let query = state.read(cx).connections_ui.search_query.clone();
        let (search_input, sub1) = super::search_field(
            &state, placeholder, &query, |s, q| s.connections_ui.search_query = q, window, cx,
        );
        let quick_payload_input = cx.new(|cx| InputState::new(window, cx).placeholder("example.com"));
        let sub2 = cx.observe(&state, |_, _, cx| cx.notify());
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
            hovered_row: None,
            _subs: vec![sub1, sub2],
        }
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
        let all_items = s.connections_ui.items.clone();
        let emoji_rc = Rc::new(s.emoji_paths.clone());
        let available_groups: Vec<String> = {
            let mut list: Vec<String> = s
                .proxies_ui
                .groups
                .iter()
                .filter(|g| !g.hidden)
                .map(|g| g.name.clone())
                .collect();
            for b in ["DIRECT", "REJECT", "PROXY"] {
                if !list.iter().any(|x| x == b) {
                    list.push(b.to_string());
                }
            }
            list
        };

        // Sync quick rule modal seed when target changes; reset on close
        if let Some(ref qt) = quick_target {
            let seed = format!("{}|{}|{}", qt.host, qt.process, qt.dest_ip);
            if seed != self.quick_rule_last_seed {
                self.quick_rule_last_seed = seed;
                self.quick_rule_position = "top".to_string();
                self.quick_rule_target_proxy = available_groups
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "DIRECT".to_string());
                if !qt.host.is_empty() {
                    self.quick_rule_type = "DOMAIN-SUFFIX".to_string();
                    let val = extract_domain_suffix(&qt.host);
                    self.quick_payload_input.update(cx, |inp, cx| inp.set_value(val, window, cx));
                } else if !qt.process.is_empty() {
                    self.quick_rule_type = "PROCESS-NAME".to_string();
                    self.quick_payload_input.update(cx, |inp, cx| inp.set_value(qt.process.clone(), window, cx));
                } else if qt.dest_ip.contains(':') {
                    self.quick_rule_type = "IP-CIDR6".to_string();
                    let cidr = format!("{}/128", qt.dest_ip);
                    self.quick_payload_input.update(cx, |inp, cx| inp.set_value(cidr, window, cx));
                } else {
                    self.quick_rule_type = "IP-CIDR".to_string();
                    let cidr = format!("{}/32", qt.dest_ip);
                    self.quick_payload_input.update(cx, |inp, cx| inp.set_value(cidr, window, cx));
                }
            }
        } else if !self.quick_rule_last_seed.is_empty() {
            self.quick_rule_last_seed.clear();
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
                filtered.sort_by_key(|&i| std::cmp::Reverse(all_items[i].download + all_items[i].upload));
            }
            ConnectionSortMode::Time => {
                filtered.sort_by(|&a, &b| all_items[b].start.cmp(&all_items[a].start));
            }
            ConnectionSortMode::Process => {
                filtered.sort_by_cached_key(|&i| all_items[i].display_process().to_lowercase());
            }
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

        let title = cx.t("connections", "connections");
        let pause_lbl = cx.t("connections", "pause");
        let close_all_lbl = cx.t("connections", "closeAll");
        let group_proc_lbl = cx.t("connections", "groupByProcess");
        let all_conns_lbl = cx.t("connections", "allConnections");
        let sort_lbl = match sort_mode {
            ConnectionSortMode::Traffic => cx.t("connections", "sortByTraffic"),
            ConnectionSortMode::Time => cx.t("connections", "sortByTime"),
            ConnectionSortMode::Process => cx.t("connections", "sortByProcess"),
        };

        let st_pause = self.state.clone();
        let st_close_all = self.state.clone();
        let st_mode_proc = self.state.clone();
        let st_mode_all = self.state.clone();
        let st_proto = self.state.clone();
        let st_sort = self.state.clone();
        let st_back = self.state.clone();

        // Build process groups when in top-level grouped mode
        let mut proc_groups: Vec<(String, String, usize, u64, u64)> = Vec::new();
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

        let has_connections = !all_items.is_empty();
        let filtered_count = filtered.len();
        let proc_count = proc_groups.len();
        let proc_groups_rc = Rc::new(proc_groups);
        let filtered_rc = Rc::new(filtered);
        let st_proc_list = self.state.clone();
        let st_flat_list = self.state.clone();
        let view_proc = cx.entity().clone();
        let view_flat = cx.entity().clone();
        let hovered_proc = self.hovered_row.clone();
        let hovered_flat = self.hovered_row.clone();
        let p_proc = p.clone();
        let p_flat = p.clone();

        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .p(page_spacing(window).0)
            .gap(page_spacing(window).1)
            // Header: [Back?] + h1 + Segmented view switcher + Count badge left | Destructive action right
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(tour_target_probe("connections", tour_open))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(10.0))
                            .when(selected_process.is_some(), |row| {
                                let p_bk = p.clone();
                                row.child(
                                    div()
                                        .id("conn-back-to-procs")
                                        .h(px(32.0))
                                        .px(px(10.0))
                                        .rounded(px(8.0))
                                        .bg(p.card.opacity(0.92))
                                        .border_1()
                                        .border_color(p.border)
                                        .flex()
                                        .items_center()
                                        .gap(px(5.0))
                                        .flex_shrink_0()
                                        .whitespace_nowrap()
                                        .text_xs()
                                        .text_color(p.foreground)
                                        .cursor_pointer()
                                        .hover(move |st| st.bg(p_bk.muted))
                                        .on_click(move |_, _, cx| {
                                            st_back.update(cx, |s, cx| {
                                                s.connections_ui.selected_process = None;
                                                cx.notify();
                                            });
                                        })
                                        .child(lucide_icon("arrow-left", px(14.0), p.foreground))
                                        .child(cx.t("connections", "backToProcesses")),
                                )
                            })
                            .child(page_heading(title, &p))
                            .child(
                                div()
                                    .flex()
                                    .flex_shrink_0()
                                    .p(px(2.0))
                                    .rounded(px(8.0))
                                    .bg(p.card.opacity(0.92))
                                    .border_1()
                                    .border_color(p.border)
                                    .child({
                                        let proc_active = group_by_process && selected_process.is_none();
                                        let p_v1 = p.clone();
                                        div()
                                            .id("conn-view-proc")
                                            .px(px(10.0))
                                            .py(px(4.0))
                                            .rounded(px(6.0))
                                            .text_size(px(11.0))
                                            .font_medium()
                                            .whitespace_nowrap()
                                            .flex()
                                            .items_center()
                                            .gap(px(6.0))
                                            .cursor_pointer()
                                            .text_color(p.muted_foreground)
                                            .when(!proc_active, |b| {
                                                b.hover(move |style| {
                                                    style
                                                        .bg(crate::theme::mix_hsla(
                                                            p_v1.muted,
                                                            0.7,
                                                            p_v1.card,
                                                        ))
                                                        .text_color(p_v1.foreground)
                                                })
                                            })
                                            .when(proc_active, |b| {
                                                b.bg(p.background).text_color(p.foreground)
                                            })
                                            .child(lucide_icon("layers", px(12.0),
                                                if proc_active { p.foreground } else { p.muted_foreground }))
                                            .on_click(move |_, _, cx| {
                                                st_mode_proc.update(cx, |s, cx| {
                                                    s.connections_ui.selected_process = None;
                                                    s.connections_ui.group_by_process = true;
                                                    cx.notify();
                                                });
                                            })
                                            .child(group_proc_lbl)
                                    })
                                    .child({
                                        let all_active = !group_by_process;
                                        let p_v2 = p.clone();
                                        div()
                                            .id("conn-view-all")
                                            .px(px(10.0))
                                            .py(px(4.0))
                                            .rounded(px(6.0))
                                            .text_size(px(11.0))
                                            .font_medium()
                                            .whitespace_nowrap()
                                            .flex()
                                            .items_center()
                                            .gap(px(6.0))
                                            .cursor_pointer()
                                            .text_color(p.muted_foreground)
                                            .when(!all_active, |b| {
                                                b.hover(move |style| {
                                                    style
                                                        .bg(crate::theme::mix_hsla(
                                                            p_v2.muted,
                                                            0.7,
                                                            p_v2.card,
                                                        ))
                                                        .text_color(p_v2.foreground)
                                                })
                                            })
                                            .when(all_active, |b| {
                                                b.bg(p.background).text_color(p.foreground)
                                            })
                                            .child(lucide_icon("list-filter", px(12.0),
                                                if all_active { p.foreground } else { p.muted_foreground }))
                                            .on_click(move |_, _, cx| {
                                                st_mode_all.update(cx, |s, cx| {
                                                    s.connections_ui.selected_process = None;
                                                    s.connections_ui.group_by_process = false;
                                                    cx.notify();
                                                });
                                            })
                                            .child(all_conns_lbl)
                                    }),
                            )
                            .child(
                                div()
                                    .h(px(28.0))
                                    .px(px(10.0))
                                    .rounded(px(7.0))
                                    .bg(p.card.opacity(0.90))
                                    .border_1()
                                    .border_color(p.border)
                                    .flex()
                                    .items_center()
                                    .flex_shrink_0()
                                    .whitespace_nowrap()
                                    .text_xs()
                                    .text_color(p.muted_foreground)
                                    .child(if group_by_process && selected_process.is_none() {
                                        cx.t_plural("connections", "processesCount", proc_count)
                                    } else {
                                        cx.t_plural("connections", "sessions", filtered_count)
                                    }),
                            ),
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
                                    .id("conn-close-all-btn")
                                    .h(px(32.0))
                                    .px(px(11.0))
                                    .rounded(px(8.0))
                                    .bg(crate::theme::mix_hsla(p.destructive, 0.18, p.card))
                                    .border_1()
                                    .border_color(p.destructive.opacity(0.4))
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .flex_shrink_0()
                                    .whitespace_nowrap()
                                    .text_xs()
                                    .font_medium()
                                    .text_color(p.destructive)
                                    .when(!has_connections, |b| b.opacity(0.45))
                                    .when(has_connections, |b| {
                                        b.cursor_pointer()
                                            .hover(move |st| {
                                                st.bg(crate::theme::mix_hsla(
                                                    p.destructive,
                                                    0.30,
                                                    p.card,
                                                ))
                                            })
                                            .on_click(move |_, _, cx| {
                                                st_close_all.update(cx, |s, cx| s.close_all_connections(cx));
                                            })
                                    })
                                    .child(lucide_icon("tabler/plug-connected-x", px(14.0), p.destructive))
                                    .child(close_all_lbl),
                            ),
                    ),
            )
            // Toolbar: Adaptive Search left | [Protocol filter -> Sort -> Pause switch] right
            .child(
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
                            .rounded(px(8.0))
                            .bg(p.card.opacity(0.92))
                            .child(Input::new(&self.search_input)),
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
                                    .flex_shrink_0()
                                    .rounded(px(8.0))
                                    .bg(p.card.opacity(0.92))
                                    .child(
                                        Button::new("conn-protocol")
                                            .min_w(px(90.)).h(px(32.)).text_xs()
                                            .outline().dropdown_caret(true)
                                            .label(match proto.as_str() {
                                                "tcp" => "TCP".to_string(),
                                                "udp" => "UDP".to_string(),
                                                _ => cx.t("connections", "all"),
                                            })
                                            .dropdown_menu(move |mut menu, _, cx| {
                                                menu = menu.min_w(px(90.));
                                                for (value, label) in [("all", cx.t("connections", "all")), ("tcp","TCP".into()), ("udp","UDP".into())] {
                                                    let state = st_proto.clone();
                                                    menu = menu.item(PopupMenuItem::new(label).checked(proto == value)
                                                        .on_click(move |_, _, cx| state.update(cx, |s, cx| {
                                                            s.connections_ui.protocol_filter = value.to_owned();
                                                            cx.notify();
                                                        })));
                                                }
                                                menu
                                            }),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .rounded(px(8.0))
                                    .bg(p.card.opacity(0.92))
                                    .child(
                                        Button::new("conn-sort")
                                            .min_w(px(130.)).h(px(32.)).text_xs()
                                            .outline().dropdown_caret(true).label(sort_lbl)
                                            .dropdown_menu(move |mut menu, _, cx| {
                                                menu = menu.min_w(px(130.));
                                                for (mode, key) in [(ConnectionSortMode::Traffic, "sortByTraffic"),
                                                    (ConnectionSortMode::Time, "sortByTime"), (ConnectionSortMode::Process, "sortByProcess")] {
                                                    let state = st_sort.clone();
                                                    menu = menu.item(PopupMenuItem::new(cx.t("connections", key)).checked(sort_mode == mode)
                                                        .on_click(move |_, _, cx| state.update(cx, |s, cx| {
                                                            s.connections_ui.sort_mode = mode;
                                                            cx.notify();
                                                        })));
                                                }
                                                menu
                                            }),
                                    ),
                            )
                            .child({
                                let p_ps = p.clone();
                                div()
                                    .id("conn-pause-btn")
                                    .h(px(32.0))
                                    .px(px(10.0))
                                    .rounded(px(8.0))
                                    .bg(p.card.opacity(0.92))
                                    .border_1()
                                    .border_color(p.border)
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .flex_shrink_0()
                                    .whitespace_nowrap()
                                    .cursor_pointer()
                                    .hover(move |st| st.bg(p_ps.muted))
                                    .on_click(move |_, _, cx| {
                                        st_pause.update(cx, |s, cx| {
                                            s.connections_ui.paused = !s.connections_ui.paused;
                                            cx.notify();
                                        });
                                    })
                                    .child(render_switch_visual(paused, &p))
                                    .child(
                                        div()
                                            .text_size(px(11.0))
                                            .font_medium()
                                            .text_color(p.foreground)
                                            .child(pause_lbl),
                                    )
                            }),
                    ),
            )
            // Level-2 ProcessGroupHero when drilled down into a process
            .when_some(selected_process.clone(), |el, proc_name| {
                let total_dl: u64 = filtered_rc.iter().map(|&i| all_items[i].download).sum();
                let total_ul: u64 = filtered_rc.iter().map(|&i| all_items[i].upload).sum();
                let path_str = filtered_rc
                    .first()
                    .map(|&i| all_items[i].process_path.clone())
                    .unwrap_or_default();
                let st_close_proc = self.state.clone();
                let st_quick_proc = self.state.clone();
                let pname_close = proc_name.clone();
                let pname_qr = proc_name.clone();
                let ppath_qr = path_str.clone();

                let hero = div()
                        .w_full()
                        .overflow_hidden()
                        .p(px(14.0))
                        .rounded(px(12.0))
                        .bg(p.card)
                        .border_1()
                        .border_color(p.border)
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(180.0))
                                .overflow_hidden()
                                .flex()
                                .items_center()
                                .gap(px(12.0))
                                .child(process_icon(&path_str, &proc_name, 34., p.muted_foreground))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .overflow_hidden()
                                        .flex()
                                        .flex_col()
                                        .gap(px(2.0))
                                        .child(
                                            div()
                                                .truncate()
                                                .text_sm()
                                                .font_semibold()
                                                .text_color(p.foreground)
                                                .child(crate::components::flag_text(&proc_name)),
                                        )
                                        .when(!path_str.is_empty(), |col| {
                                            let path_tip = path_str.clone();
                                            col.child(
                                                div()
                                                    .id("hero-proc-path")
                                                    .truncate()
                                                    .text_size(px(10.5))
                                                    .font_family("Consolas")
                                                    .text_color(p.muted_foreground)
                                                    .tooltip(app_tooltip(path_tip))
                                                    .child(path_str),
                                            )
                                        }),
                                ),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .whitespace_nowrap()
                                        .text_xs()
                                        .font_family("Consolas")
                                        .text_color(p.muted_foreground)
                                        .child(format!(
                                            "↓ {}  ↑ {}",
                                            format_bytes_locale(total_dl, cx.locale()),
                                            format_bytes_locale(total_ul, cx.locale())
                                        )),
                                )
                                .child(
                                    div()
                                        .id("hero-proc-rule")
                                        .flex_shrink_0()
                                        .whitespace_nowrap()
                                        .px(px(9.0))
                                        .py(px(5.0))
                                        .rounded(px(6.0))
                                        .bg(p.card.opacity(0.88))
                                        .border_1()
                                        .border_color(p.border)
                                        .text_xs()
                                        .text_color(p.foreground)
                                        .cursor_pointer()
                                        .hover(move |st| st.bg(p.muted))
                                        .on_click(move |_, _, cx| {
                                            st_quick_proc.update(cx, |s, cx| {
                                                s.connections_ui.quick_rule_target = Some(QuickRuleTarget {
                                                    host: String::new(),
                                                    process: pname_qr.clone(),
                                                    process_path: ppath_qr.clone(),
                                                    dest_ip: String::new(),
                                                });
                                                cx.notify();
                                            });
                                        })
                                        .child(cx.t("connections", "createRule")),
                                )
                                .child(
                                    div()
                                        .id("hero-proc-close")
                                        .flex_shrink_0()
                                        .whitespace_nowrap()
                                        .px(px(9.0))
                                        .py(px(5.0))
                                        .rounded(px(6.0))
                                        .bg(crate::theme::mix_hsla(p.destructive, 0.18, p.card))
                                        .border_1()
                                        .border_color(p.destructive.opacity(0.4))
                                        .text_xs()
                                        .text_color(p.destructive)
                                        .cursor_pointer()
                                        .hover(move |st| {
                                            st.bg(crate::theme::mix_hsla(
                                                p.destructive,
                                                0.30,
                                                p.card,
                                            ))
                                        })
                                        .on_click(move |_, _, cx| {
                                            st_close_proc.update(cx, |s, cx| {
                                                s.close_process_connections(pname_close.clone(), cx);
                                                s.connections_ui.selected_process = None;
                                            });
                                        })
                                        .child(cx.t("connections", "closeProcessConnections")),
                                ),
                        );
                if crate::components::reduced_motion() {
                    el.child(hero)
                } else {
                    el.child(hero.relative().with_animation(
                        "connection-process-enter",
                        Animation::new(std::time::Duration::from_millis(140))
                            .with_easing(crate::components::ease_ui),
                        |card, t| card.top(px(4.0 * (1.0 - t))).opacity(0.45 + 0.55 * t),
                    ))
                }
            })
            // Virtualized Content List (`uniform_list` for both ProcessGroupCards and Flat ConnectionCards)
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.0))
                    .flex()
                    .flex_col()
                    .when(filtered_count == 0, |col| {
                        col.items_center()
                            .justify_center()
                            .min_h(px(160.0))
                            .rounded(px(12.0))
                            .border_1()
                            .border_color(p.border)
                            .bg(p.card)
                            .p(px(32.0))
                            .gap(px(12.0))
                            .child(
                                div()
                                    .size(px(48.0))
                                    .rounded_full()
                                    .bg(p.muted.opacity(0.6))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(lucide_icon("tabler/plug-connected", px(24.0), p.muted_foreground)),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(p.muted_foreground)
                                    .child(if query.is_empty() {
                                        cx.t("connections", "noActiveConnections")
                                    } else {
                                        cx.t("connections", "noConnectionsMatchYourSearch")
                                    }),
                            )
                    })
                    // Level 1: Virtualized Process Group Cards
                    .when(
                        filtered_count > 0 && group_by_process && selected_process.is_none(),
                        |col| {
                            col.child(
                                div()
                                    .relative()
                                    .flex_1()
                                    .min_h(px(0.0))
                                    .w_full()
                                    .overflow_hidden()
                                    .child(
                                        uniform_list("conn-proc-list", proc_count, move |range, _, cx| {
                                    let mut rows = Vec::with_capacity(range.len());
                                    for idx in range {
                                        let Some((proc_name, proc_path, count, dl, ul)) =
                                            proc_groups_rc.get(idx)
                                        else {
                                            continue;
                                        };
                                        let st_open = st_proc_list.clone();
                                        let st_qr = st_proc_list.clone();
                                        let st_cl = st_proc_list.clone();
                                        let p_open = proc_name.clone();
                                        let p_qr = proc_name.clone();
                                        let pp_qr = proc_path.clone();
                                        let p_cl = proc_name.clone();
                                        let p_c = p_proc.clone();
                                        let p_h = p_proc.clone();
                                        let p_h2 = p_proc.clone();
                                        let p_h3 = p_proc.clone();
                                        let sess_lbl = cx.t_plural("connections", "sessions", *count);
                                        let row_key = format!("proc:{}", proc_name);
                                        let is_hovered = hovered_proc.as_deref() == Some(row_key.as_str());
                                        let view_h = view_proc.clone();
                                        let key_h = row_key.clone();
                                        let view_open = view_proc.clone();

                                        rows.push(
                                            div()
                                                .id(("proc-group-wrap", idx))
                                                .w_full()
                                                .h(px(68.0))
                                                .pb(px(8.0))
                                                .child(
                                                    div()
                                                        .id(SharedString::from(format!(
                                                            "proc-group-{}",
                                                            proc_name
                                                        )))
                                                        .w_full()
                                                        .h_full()
                                                        .px(px(14.0))
                                                        .rounded(px(11.0))
                                                        .bg(p_c.card)
                                                        .border_1()
                                                        .border_color(p_c.border)
                                                        .flex()
                                                        .items_center()
                                                        .justify_between()
                                                        .gap(px(12.0))
                                                        .cursor_pointer()
                                                        .hover(move |st| {
                                                            st.bg(crate::theme::mix_hsla(
                                                                p_h.muted,
                                                                0.42,
                                                                p_h.card,
                                                            ))
                                                            .border_color(p_h.primary.opacity(0.5))
                                                        })
                                                        .on_hover(move |hovered, _, cx| {
                                                            view_h.update(cx, |this, cx| {
                                                                if *hovered {
                                                                    if this.hovered_row.as_deref() != Some(key_h.as_str()) {
                                                                        this.hovered_row = Some(key_h.clone());
                                                                        cx.notify();
                                                                    }
                                                                } else if this.hovered_row.as_deref() == Some(key_h.as_str()) {
                                                                    this.hovered_row = None;
                                                                    cx.notify();
                                                                }
                                                            });
                                                        })
                                                        .on_click(move |_, _, cx| {
                                                            view_open.update(cx, |this, _| {
                                                                this.hovered_row = None;
                                                            });
                                                            st_open.update(cx, |s, cx| {
                                                                s.connections_ui.selected_process =
                                                                    Some(p_open.clone());
                                                                cx.notify();
                                                            });
                                                        })
                                                        .child(
                                                            div()
                                                                .flex_1()
                                                                .min_w(px(0.0))
                                                                .overflow_hidden()
                                                                .flex()
                                                                .items_center()
                                                                .gap(px(12.0))
                                                                .child(process_icon(proc_path, proc_name, 28., p_c.muted_foreground))
                                                                .child(
                                                                    div()
                                                                        .flex_1()
                                                                        .min_w(px(0.0))
                                                                        .overflow_hidden()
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
                                                                                        .truncate()
                                                                                        .text_sm()
                                                                                        .font_semibold()
                                                                                        .text_color(
                                                                                            p_c.foreground,
                                                                                        )
                                                                                        .child(
                                                                                            proc_name.clone(),
                                                                                        ),
                                                                                )
                                                                                .child(
                                                                                    div()
                                                                                        .flex_shrink_0()
                                                                                        .whitespace_nowrap()
                                                                                        .text_size(px(
                                                                                            11.0,
                                                                                        ))
                                                                                        .text_color(
                                                                                            p_c.muted_foreground,
                                                                                        )
                                                                                        .child(sess_lbl),
                                                                                ),
                                                                        )
                                                                        .when(
                                                                            !proc_path.is_empty(),
                                                                            |c| {
                                                                                c.child(
                                                                                    div()
                                                                                        .truncate()
                                                                                        .text_size(px(
                                                                                            10.5,
                                                                                        ))
                                                                                        .font_family(
                                                                                            "Consolas",
                                                                                        )
                                                                                        .text_color(
                                                                                            p_c.muted_foreground,
                                                                                        )
                                                                                        .child(
                                                                                            proc_path.clone(),
                                                                                        ),
                                                                                )
                                                                            },
                                                                        ),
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
                                                                        .flex()
                                                                        .flex_col()
                                                                        .items_end()
                                                                        .text_size(px(11.0))
                                                                        .font_family("Consolas")
                                                                        .child(
                                                                            div()
                                                                                .text_color(
                                                                                    p_c.foreground,
                                                                                )
                                                                                .child(format!(
                                                                                    "↓ {}",
                                                                                    format_bytes_locale(*dl, cx.locale())
                                                                                )),
                                                                        )
                                                                        .child(
                                                                            div()
                                                                                .text_color(
                                                                                    p_c.muted_foreground,
                                                                                )
                                                                                .child(format!(
                                                                                    "↑ {}",
                                                                                    format_bytes_locale(*ul, cx.locale())
                                                                                )),
                                                                        ),
                                                                )
                                                                .when(is_hovered, |right_row| {
                                                                    right_row.child(
                                                                        div()
                                                                            .id(SharedString::from(format!(
                                                                                "proc-actions-{}",
                                                                                p_qr
                                                                            )))
                                                                            .flex()
                                                                            .items_center()
                                                                            .gap(px(4.0))
                                                                            .child(
                                                                                div()
                                                                                    .id(SharedString::from(
                                                                                        format!(
                                                                                            "proc-qr-{}",
                                                                                            p_qr
                                                                                        ),
                                                                                    ))
                                                                                    .group("proc-qr-btn")
                                                                                    .p(px(5.0))
                                                                                    .rounded(px(6.0))
                                                                                    .cursor_pointer()
                                                                                    .hover({
                                                                                        let hover_bg = p_h2.primary.opacity(0.20);
                                                                                        move |st| st.bg(hover_bg)
                                                                                    })
                                                                                    .on_click(move |_, _, cx| {
                                                                                        cx.stop_propagation();
                                                                                        st_qr.update(cx, |s, cx| {
                                                                                            s.connections_ui
                                                                                                .quick_rule_target =
                                                                                                Some(QuickRuleTarget {
                                                                                                    host: String::new(),
                                                                                                    process: p_qr.clone(),
                                                                                                    process_path: pp_qr.clone(),
                                                                                                    dest_ip: String::new(),
                                                                                                });
                                                                                            cx.notify();
                                                                                        });
                                                                                    })
                                                                                    .child(
                                                                                        svg()
                                                                                            .path("icons/circle-plus.svg")
                                                                                            .size(px(14.0))
                                                                                            .flex_shrink_0()
                                                                                            .text_color(p_c.muted_foreground)
                                                                                            .group_hover("proc-qr-btn", move |st| {
                                                                                                st.text_color(p_h2.primary)
                                                                                            }),
                                                                                    ),
                                                                            )
                                                                            .child(
                                                                                div()
                                                                                    .id(SharedString::from(
                                                                                        format!(
                                                                                            "proc-close-{}",
                                                                                            p_cl
                                                                                        ),
                                                                                    ))
                                                                                    .group("proc-close-btn")
                                                                                    .p(px(5.0))
                                                                                    .rounded(px(6.0))
                                                                                    .cursor_pointer()
                                                                                    .hover({
                                                                                        let hover_bg = p_h3.destructive.opacity(0.20);
                                                                                        move |st| st.bg(hover_bg)
                                                                                    })
                                                                                    .on_click(move |_, _, cx| {
                                                                                        cx.stop_propagation();
                                                                                        st_cl.update(cx, |s, cx| {
                                                                                            s.close_process_connections(
                                                                                                p_cl.clone(),
                                                                                                cx,
                                                                                            );
                                                                                        });
                                                                                    })
                                                                                    .child(
                                                                                        svg()
                                                                                            .path("icons/x.svg")
                                                                                            .size(px(14.0))
                                                                                            .flex_shrink_0()
                                                                                            .text_color(p_c.muted_foreground)
                                                                                            .group_hover("proc-close-btn", move |st| {
                                                                                                st.text_color(p_h3.destructive)
                                                                                            }),
                                                                                    ),
                                                                            ),
                                                                    )
                                                                })
                                                                .child(lucide_icon(
                                                                    "chevron-right",
                                                                    px(14.0),
                                                                    p_c.muted_foreground,
                                                                )),
                                                        ),
                                                ),
                                        );
                                    }
                                    rows
                                })
                                .track_scroll(&self.proc_scroll)
                                .size_full()
                                .pr(px(12.0)),
                                    )
                                    .vertical_scrollbar(&self.proc_scroll),
                            )
                        },
                    )
                    // Flat / Drilldown Virtualized Connection Cards
                    .when(
                        filtered_count > 0 && (!group_by_process || selected_process.is_some()),
                        |col| {
                            col.child(
                                div()
                                    .relative()
                                    .flex_1()
                                    .min_h(px(0.0))
                                    .w_full()
                                    .overflow_hidden()
                                    .child(
                                        uniform_list("conn-flat-list", filtered_count, move |range, _, cx| {
                                    let emoji_paths = emoji_rc.clone();
                                    let mut rows = Vec::with_capacity(range.len());
                                    for idx in range {
                                        let Some(conn) = filtered_rc.get(idx).map(|&i| &all_items[i]) else {
                                            continue;
                                        };
                                        let p_c = p_flat.clone();
                                        let p_h = p_flat.clone();
                                        let p_h2 = p_flat.clone();
                                        let p_h3 = p_flat.clone();
                                        let is_udp = conn.network.eq_ignore_ascii_case("udp");
                                        let net_color = if is_udp { p_c.warning } else { p_c.info };
                                        let host_disp = if !conn.destination_port.is_empty() {
                                            format!("{}:{}", conn.display_host(), conn.destination_port)
                                        } else {
                                            conn.display_host().to_string()
                                        };
                                        let chain_str = conn
                                            .chains
                                            .iter()
                                            .rev()
                                            .cloned()
                                            .collect::<Vec<_>>()
                                            .join(" → ");
                                        let elapsed = format_elapsed_since_rfc3339_locale(&conn.start, cx.locale());

                                        let cid_det = conn.id.clone();
                                        let cid_close = conn.id.clone();
                                        let host_copy = host_disp.clone();
                                        let qt = QuickRuleTarget {
                                            host: conn.host.clone(),
                                            process: conn.process.clone(),
                                            process_path: conn.process_path.clone(),
                                            dest_ip: conn.destination_ip.clone(),
                                        };
                                        let st_det = st_flat_list.clone();
                                        let st_copy = st_flat_list.clone();
                                        let st_qr = st_flat_list.clone();
                                        let st_close = st_flat_list.clone();
                                        let row_key = format!("conn:{}", conn.id);
                                        let is_hovered = hovered_flat.as_deref() == Some(row_key.as_str());
                                        let view_h = view_flat.clone();
                                        let key_h = row_key.clone();

                                        rows.push(
                                            div()
                                                .id(("conn-row-wrap", idx))
                                                .w_full()
                                                .h(px(64.0))
                                                .pb(px(6.0))
                                                .child(
                                                    div()
                                                        .id(SharedString::from(format!(
                                                            "conn-row-{}",
                                                            conn.id
                                                        )))
                                                        .w_full()
                                                        .h_full()
                                                        .px(px(14.0))
                                                        .rounded(px(10.0))
                                                        .bg(p_c.card)
                                                        .border_1()
                                                        .border_color(p_c.border)
                                                        .flex()
                                                        .items_center()
                                                        .justify_between()
                                                        .gap(px(12.0))
                                                        .cursor_pointer()
                                                        .hover(move |st| {
                                                            st.bg(crate::theme::mix_hsla(
                                                                p_h.muted,
                                                                0.42,
                                                                p_h.card,
                                                            ))
                                                            .border_color(p_h.primary.opacity(0.5))
                                                        })
                                                        .on_hover(move |hovered, _, cx| {
                                                            view_h.update(cx, |this, cx| {
                                                                if *hovered {
                                                                    if this.hovered_row.as_deref() != Some(key_h.as_str()) {
                                                                        this.hovered_row = Some(key_h.clone());
                                                                        cx.notify();
                                                                    }
                                                                } else if this.hovered_row.as_deref() == Some(key_h.as_str()) {
                                                                    this.hovered_row = None;
                                                                    cx.notify();
                                                                }
                                                            });
                                                        })
                                                        .on_click({
                                                            let conn_snap = conn.clone();
                                                            move |_, _, cx| {
                                                                st_det.update(cx, |s, cx| {
                                                                    s.connections_ui.selected_id =
                                                                        Some(cid_det.clone());
                                                                    s.connections_ui.selected_snapshot =
                                                                        Some(conn_snap.clone());
                                                                    cx.notify();
                                                                });
                                                            }
                                                        })
                                                        .child(process_icon(&conn.process_path, conn.display_process(), 22., p_c.muted_foreground))
                                                        .child(
                                                            div()
                                                                .flex_1()
                                                                .min_w(px(0.0))
                                                                .overflow_hidden()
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
                                                                                .flex_shrink_0()
                                                                                .px(px(5.0))
                                                                                .py(px(1.0))
                                                                                .rounded(px(4.0))
                                                                                .bg(net_color
                                                                                    .opacity(0.14))
                                                                                .text_size(px(10.0))
                                                                                .font_family(
                                                                                    "Consolas",
                                                                                )
                                                                                .font_semibold()
                                                                                .text_color(
                                                                                    net_color,
                                                                                )
                                                                                .child(
                                                                                    conn.network
                                                                                        .to_ascii_uppercase(),
                                                                                ),
                                                                        )
                                                                        .child(
                                                                            div()
                                                                                .id(SharedString::from(
                                                                                    format!(
                                                                                        "copy-host-{}",
                                                                                        conn.id
                                                                                    ),
                                                                                ))
                                                                                .min_w(px(0.0))
                                                                                .truncate()
                                                                                .text_xs()
                                                                                .font_family(
                                                                                    "Consolas",
                                                                                )
                                                                                .font_medium()
                                                                                .text_color(
                                                                                    p_c.foreground,
                                                                                )
                                                                                .on_click(
                                                                                    move |_, _, cx| {
                                                                                        cx.stop_propagation();
                                                                                        cx.write_to_clipboard(
                                                                                            gpui::ClipboardItem::new_string(
                                                                                                host_copy.clone(),
                                                                                            ),
                                                                                        );
                                                                                        let copied_lbl = cx.t("connections", "copied");
                                                                                        st_copy.update(
                                                                                            cx,
                                                                                            |s, cx| {
                                                                                                s.push_toast(
                                                                                                    copied_lbl,
                                                                                                    ToastKind::Info,
                                                                                                    cx,
                                                                                                );
                                                                                            },
                                                                                        );
                                                                                    },
                                                                                )
                                                                                .child(crate::components::flag_text(&host_disp)),
                                                                        ),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .overflow_hidden()
                                                                        .whitespace_nowrap()
                                                                        .flex()
                                                                        .items_center()
                                                                        .gap(px(6.0))
                                                                        .text_size(px(11.0))
                                                                        .text_color(
                                                                            p_c.muted_foreground,
                                                                        )
                                                                        .child(
                                                                            conn.display_process()
                                                                                .to_string(),
                                                                        )
                                                                        .when(
                                                                            !conn.rule.is_empty(),
                                                                            |r| {
                                                                                r.child(format!(
                                                                                    "· {}",
                                                                                    conn.rule
                                                                                ))
                                                                            },
                                                                        )
                                                                        .when(
                                                                            !chain_str.is_empty(),
                                                                            |r| {
                                                                                r.child(
                                                                                    div()
                                                                                        .text_color(
                                                                                            p_c.primary,
                                                                                        )
                                                                                        .child(
                                                                                            render_emoji_text(
                                                                                                &chain_str,
                                                                                                &emoji_paths,
                                                                                                12.0,
                                                                                            ),
                                                                                        ),
                                                                                )
                                                                            },
                                                                        )
                                                                        .when(
                                                                            !elapsed.is_empty(),
                                                                            |r| {
                                                                                r.child(
                                                                                    div()
                                                                                        .font_family(
                                                                                            "Consolas",
                                                                                        )
                                                                                        .child(
                                                                                            format!(
                                                                                                "· {}",
                                                                                                elapsed
                                                                                            ),
                                                                                        ),
                                                                                )
                                                                            },
                                                                        ),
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
                                                                        .flex()
                                                                        .flex_col()
                                                                        .items_end()
                                                                        .text_size(px(11.0))
                                                                        .font_family("Consolas")
                                                                        .child(
                                                                            div()
                                                                                .text_color(
                                                                                    p_c.foreground,
                                                                                )
                                                                                .child(format!(
                                                                                    "↓ {}",
                                                                                    format_bytes_locale(
                                                                                        conn.download,
                                                                                        cx.locale()
                                                                                    )
                                                                                )),
                                                                        )
                                                                        .child(
                                                                            div()
                                                                                .text_color(
                                                                                    p_c.muted_foreground,
                                                                                )
                                                                                .child(format!(
                                                                                    "↑ {}",
                                                                                    format_bytes_locale(
                                                                                        conn.upload,
                                                                                        cx.locale()
                                                                                    )
                                                                                )),
                                                                        ),
                                                                )
                                                                .when(is_hovered, |right_row| {
                                                                    right_row.child(
                                                                        div()
                                                                            .id(SharedString::from(format!(
                                                                                "conn-actions-{}",
                                                                                conn.id
                                                                            )))
                                                                            .flex()
                                                                            .items_center()
                                                                            .gap(px(4.0))
                                                                            .child(
                                                                                div()
                                                                                    .id(SharedString::from(
                                                                                        format!(
                                                                                            "conn-qr-{}",
                                                                                            conn.id
                                                                                        ),
                                                                                    ))
                                                                                    .group("conn-qr-btn")
                                                                                    .p(px(5.0))
                                                                                    .rounded(px(5.0))
                                                                                    .cursor_pointer()
                                                                                    .hover({
                                                                                        let hover_bg = p_h2.primary.opacity(0.20);
                                                                                        move |st| st.bg(hover_bg)
                                                                                    })
                                                                                    .on_click(move |_, _, cx| {
                                                                                        cx.stop_propagation();
                                                                                        st_qr.update(cx, |s, cx| {
                                                                                            s.connections_ui
                                                                                                .quick_rule_target =
                                                                                                Some(qt.clone());
                                                                                            cx.notify();
                                                                                        });
                                                                                    })
                                                                                    .child(
                                                                                        svg()
                                                                                            .path("icons/circle-plus.svg")
                                                                                            .size(px(14.0))
                                                                                            .flex_shrink_0()
                                                                                            .text_color(p_c.muted_foreground)
                                                                                            .group_hover("conn-qr-btn", move |st| {
                                                                                                st.text_color(p_h2.primary)
                                                                                            }),
                                                                                    ),
                                                                            )
                                                                            .child(
                                                                                div()
                                                                                    .id(SharedString::from(
                                                                                        format!(
                                                                                            "conn-close-{}",
                                                                                            cid_close
                                                                                        ),
                                                                                    ))
                                                                                    .group("conn-close-btn")
                                                                                    .p(px(5.0))
                                                                                    .rounded(px(5.0))
                                                                                    .cursor_pointer()
                                                                                    .hover({
                                                                                        let hover_bg = p_h3.destructive.opacity(0.20);
                                                                                        move |st| st.bg(hover_bg)
                                                                                    })
                                                                                    .on_click(move |_, _, cx| {
                                                                                        cx.stop_propagation();
                                                                                        st_close.update(
                                                                                            cx,
                                                                                            |s, cx| {
                                                                                                s.close_connection(
                                                                                                    cid_close.clone(),
                                                                                                    cx,
                                                                                                );
                                                                                            },
                                                                                        );
                                                                                    })
                                                                                    .child(
                                                                                        svg()
                                                                                            .path("icons/x.svg")
                                                                                            .size(px(14.0))
                                                                                            .flex_shrink_0()
                                                                                            .text_color(p_c.muted_foreground)
                                                                                            .group_hover("conn-close-btn", move |st| {
                                                                                                st.text_color(p_h3.destructive)
                                                                                            }),
                                                                                    ),
                                                                            ),
                                                                    )
                                                                })
                                                                .child(lucide_icon(
                                                                    "chevron-right",
                                                                    px(14.0),
                                                                    p_c.muted_foreground,
                                                                )),
                                                        ),
                                                ),
                                        );
                                    }
                                    rows
                                })
                                .track_scroll(&self.flat_scroll)
                                .size_full()
                                .pr(px(12.0)),
                                    )
                                    .vertical_scrollbar(&self.flat_scroll),
                            )
                        },
                    ),
            )
            // 5-Section ConnectionDetailsDialog
            .when_some(selected_conn, |el, conn| {
                el.child(render_connection_details_dialog(self.state.clone(), conn, cx))
            })
            // QuickRuleDialog with editable payload & real proxy groups
            .when_some(quick_target, |el, qt| {
                el.child(self.render_quick_rule_dialog(available_groups, qt, cx))
            })
    }
}

impl ConnectionsPageView {

    fn render_quick_rule_dialog(
        &mut self,
        proxy_targets: Vec<String>,
        target: QuickRuleTarget,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = cx.palette().clone();
        let types = ["DOMAIN-SUFFIX", "DOMAIN", "PROCESS-NAME", "PROCESS-PATH", "IP-CIDR"];
        let cur_type = self.quick_rule_type.clone();
        let cur_proxy = self.quick_rule_target_proxy.clone();
        let cur_pos = self.quick_rule_position.clone();

        let title = cx.t("connections", "quickRule");
        let desc = cx.t("connections", "quickRuleDescription");
        let cancel_lbl = cx.t("profiles", "cancel");
        let save_lbl = cx.t("connections", "createRule");
        let pos_top_lbl = cx.t("connections", "positionTop");
        let pos_bot_lbl = cx.t("connections", "positionBottom");

        let st_cancel = self.state.clone();
        let st_close = self.state.clone();

        modal_backdrop("quick-rule-backdrop", self.state.read(cx).closing_dialog,
                div()
                    .w(px(460.0))
                    .max_w_full()
                    .max_h_full()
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
                            .child(process_icon(&target.process_path, &target.process, 28., p.muted_foreground))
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
                                            .child(title),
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
                                    .id("qr-x")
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
                    // Rule Type selector pills
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(6.0))
                            .children(types.iter().map(|t| {
                                let active = cur_type == *t;
                                let t_owned = (*t).to_string();
                                div()
                                    .id(SharedString::from(format!("qr-type-{}", *t)))
                                    .px(px(9.0))
                                    .py(px(5.0))
                                    .rounded(px(6.0))
                                    .bg(if active { p.primary } else { p.muted })
                                    .text_size(px(11.0))
                                    .font_medium()
                                    .text_color(if active {
                                        p.primary_foreground
                                    } else {
                                        p.foreground
                                    })
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        let mut effective_type = t_owned.clone();
                                        if let Some(ref qt) = this.state.read(cx).connections_ui.quick_rule_target {
                                            let next_val = match t_owned.as_str() {
                                                "DOMAIN-SUFFIX" => extract_domain_suffix(&qt.host),
                                                "DOMAIN" => qt.host.clone(),
                                                "PROCESS-NAME" => qt.process.clone(),
                                                "PROCESS-PATH" => qt.process_path.clone(),
                                                "IP-CIDR" => {
                                                    if qt.dest_ip.contains(':') {
                                                        effective_type = "IP-CIDR6".to_string();
                                                        format!("{}/128", qt.dest_ip)
                                                    } else if !qt.dest_ip.is_empty() {
                                                        format!("{}/32", qt.dest_ip)
                                                    } else {
                                                        String::new()
                                                    }
                                                }
                                                _ => String::new(),
                                            };
                                            if !next_val.is_empty() {
                                                this.quick_payload_input.update(cx, |inp, cx| {
                                                    inp.set_value(next_val, window, cx);
                                                });
                                            }
                                        }
                                        this.quick_rule_type = effective_type;
                                        cx.notify();
                                    }))
                                    .child(*t)
                            })),
                    )
                    // Editable Payload input
                    .child(Input::new(&self.quick_payload_input))
                    // Real Mihomo Proxy Groups + Builtins selector
                    .child({
                        let many = proxy_targets.len() > 8;
                        let inner = div()
                            .w_full()
                            .flex()
                            .flex_wrap()
                            .gap(px(6.0))
                            .children(proxy_targets.into_iter().map(|target| {
                                let active = cur_proxy == target;
                                let t_c = target.clone();
                                div()
                                    .id(SharedString::from(format!("qr-proxy-{}", target.clone())))
                                    .px(px(9.0))
                                    .py(px(5.0))
                                    .rounded(px(6.0))
                                    .bg(if active { p.primary.opacity(0.16) } else { p.background })
                                    .border_1()
                                    .border_color(if active { p.primary } else { p.border })
                                    .text_xs()
                                    .text_color(if active { p.primary } else { p.foreground })
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.quick_rule_target_proxy = t_c.clone();
                                        cx.notify();
                                    }))
                                    .child(crate::components::flag_text(&target))
                            }));
                        if many {
                            div()
                                .id("qr-proxy-list-wrap")
                                .w_full()
                                .h(px(110.0))
                                .occlude()
                                .child(
                                    inner
                                        .h(px(110.0))
                                        .pr(px(10.0))
                                        .overflow_y_scrollbar()
                                        .id("qr-proxy-list"),
                                )
                                .into_any_element()
                        } else {
                            inner.into_any_element()
                        }
                    })
                    // Position toggle (Top / Bottom)
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .id("qr-pos-top")
                                    .px(px(10.0))
                                    .py(px(5.0))
                                    .rounded(px(6.0))
                                    .bg(if cur_pos == "top" { p.primary.opacity(0.15) } else { p.muted })
                                    .text_xs()
                                    .text_color(if cur_pos == "top" { p.primary } else { p.muted_foreground })
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.quick_rule_position = "top".into();
                                        cx.notify();
                                    }))
                                    .child(pos_top_lbl),
                            )
                            .child(
                                div()
                                    .id("qr-pos-bottom")
                                    .px(px(10.0))
                                    .py(px(5.0))
                                    .rounded(px(6.0))
                                    .bg(if cur_pos == "bottom" { p.primary.opacity(0.15) } else { p.muted })
                                    .text_xs()
                                    .text_color(if cur_pos == "bottom" { p.primary } else { p.muted_foreground })
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.quick_rule_position = "bottom".into();
                                        cx.notify();
                                    }))
                                    .child(pos_bot_lbl),
                            ),
                    )
                    // Footer buttons
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(8.0))
                            .pt(px(6.0))
                            .child(
                                div()
                                    .id("qr-cancel")
                                    .px(px(14.0))
                                    .py(px(7.0))
                                    .rounded(px(8.0))
                                    .bg(p.muted)
                                    .text_xs()
                                    .text_color(p.foreground)
                                    .cursor_pointer()
                                    .on_click(move |_, _, cx| {
                                        st_cancel.update(cx, |s, cx| {
                                            s.close_active_modal(cx);
                                        });
                                    })
                                    .child(cancel_lbl),
                            )
                            .child(
                                div()
                                    .id("qr-save")
                                    .px(px(16.0))
                                    .py(px(7.0))
                                    .rounded(px(8.0))
                                    .bg(p.primary)
                                    .text_xs()
                                    .font_medium()
                                    .text_color(p.primary_foreground)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let payload = this.quick_payload_input.read(cx).value().trim().to_string();
                                        let rt = this.quick_rule_type.clone();
                                        if let Err(err) = qzyrium_core::rule_editor::validate_rule_payload(&rt, &payload) {
                                            this.state.update(cx, |s, cx| {
                                                s.push_toast(err, ToastKind::Error, cx);
                                            });
                                            return;
                                        }
                                        let proxy = this.quick_rule_target_proxy.clone();
                                        let pos = this.quick_rule_position.clone();
                                        this.state.update(cx, |s, cx| {
                                            s.connections_ui.quick_rule_target = None;
                                            s.add_quick_custom_rule(rt, payload, proxy, pos, cx);
                                        });
                                    }))
                                    .child(save_lbl),
                            ),
                    ),
            )
    }
}

fn render_connection_details_dialog(
    state_entity: Entity<AppState>,
    conn: ConnectionItem,
    cx: &mut App,
) -> impl IntoElement {
    let p = cx.palette().clone();
    let st_close = state_entity.clone();
    let st_kill = state_entity.clone();
    let st_qr = state_entity.clone();
    let cid = conn.id.clone();

    let qt = QuickRuleTarget {
        host: conn.host.clone(),
        process: conn.process.clone(),
        process_path: conn.process_path.clone(),
        dest_ip: conn.destination_ip.clone(),
    };

    let render_kv = |label: String, value: String, key_id: String| {
        let copy_val = value.clone();
        let st_cp = state_entity.clone();
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .py(px(4.0))
            .border_b_1()
            .border_color(p.border.opacity(0.4))
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(px(11.0))
                    .text_color(p.muted_foreground)
                    .child(label),
            )
            .child(
                div()
                    .id(SharedString::from(format!("kv-copy-{}", key_id)))
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(5.0))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_size(px(11.0))
                    .font_family("Consolas")
                    .text_color(p.foreground)
                    .cursor_pointer()
                    .hover(move |st| st.text_color(p.primary))
                    .on_click(move |_, _, cx| {
                        if !copy_val.is_empty() && copy_val != "-" {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy_val.clone()));
                            let copied_lbl = cx.t("connections", "copied");
                            st_cp.update(cx, |s, cx| s.push_toast(copied_lbl, ToastKind::Info, cx));
                        }
                    })
                    .child(crate::components::flag_text(if value.is_empty() { "-" } else { &value })),
            )
    };

    let render_section = |title: String, rows: Vec<(String, String, String)>| {
        div()
            .p(px(12.0))
            .rounded(px(10.0))
            .bg(p.background)
            .border_1()
            .border_color(p.border)
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                div()
                    .text_xs()
                    .font_semibold()
                    .text_color(p.primary)
                    .pb(px(4.0))
                    .child(title),
            )
            .children(rows.into_iter().map(|(l, v, id)| render_kv(l, v, id)))
    };

    modal_backdrop("conn-details-backdrop", state_entity.read(cx).closing_dialog,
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
                .gap(px(12.0))
                // Header
                .child(
                    div()
                        .flex()
                        .items_start()
                        .justify_between()
                        .gap(px(12.0))
                        .child(process_icon(&conn.process_path, conn.display_process(), 28., p.muted_foreground))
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
                                        .child(cx.t("connections", "connectionDetails")),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_family("Consolas")
                                        .text_color(p.muted_foreground)
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .child(conn.display_host().to_string()),
                                ),
                        )
                        .child(
                            div()
                                .id("conn-det-x")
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
                // Download / Upload Summary Cards
                .child(
                    div()
                        .flex()
                        .gap(px(10.0))
                        .child(
                            div()
                                .flex_1()
                                .p(px(10.0))
                                .rounded(px(9.0))
                                .bg(p.background)
                                .border_1()
                                .border_color(p.border)
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_size(px(10.5))
                                        .text_color(p.muted_foreground)
                                        .child(cx.t("connections", "download")),
                                )
                                .child(
                                    div()
                                        .text_sm()
                                        .font_family("Consolas")
                                        .font_semibold()
                                        .text_color(p.primary)
                                        .child(format_bytes_locale(conn.download, cx.locale())),
                                ),
                        )
                        .child(
                            div()
                                .flex_1()
                                .p(px(10.0))
                                .rounded(px(9.0))
                                .bg(p.background)
                                .border_1()
                                .border_color(p.border)
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_size(px(10.5))
                                        .text_color(p.muted_foreground)
                                        .child(cx.t("connections", "upload")),
                                )
                                .child(
                                    div()
                                        .text_sm()
                                        .font_family("Consolas")
                                        .font_semibold()
                                        .text_color(p.info)
                                        .child(format_bytes_locale(conn.upload, cx.locale())),
                                ),
                        ),
                )
                // 5 Structured Sections
                .child(
                    div()
                        .id("conn-det-scroll")
                        .flex_1()
                        .min_h(px(160.0))
                        .max_h(px(370.0))
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .overflow_y_scrollbar()
                        .child(render_section(
                            cx.t("connections", "destination"),
                            vec![
                                (cx.t("connections", "host"), conn.host.clone(), "host".into()),
                                (cx.t("connections", "sniffHost"), conn.sniff_host.clone(), "sniff".into()),
                                (cx.t("connections", "destinationIP"), conn.destination_ip.clone(), "dip".into()),
                                (cx.t("connections", "destinationPort"), conn.destination_port.clone(), "dport".into()),
                                (cx.t("connections", "remoteDestination"), conn.remote_destination.clone(), "rdest".into()),
                                ("ASN".into(), conn.destination_ip_asn.clone(), "asn".into()),
                                ("GeoIP".into(), conn.destination_geoip.join(", "), "geo".into()),
                            ],
                        ))
                        .child(render_section(
                            cx.t("connections", "source"),
                            vec![
                                (cx.t("connections", "sourceIP"), conn.source_ip.clone(), "sip".into()),
                                (cx.t("connections", "sourcePort"), conn.source_port.clone(), "sport".into()),
                                (cx.t("connections", "inboundName"), conn.inbound_name.clone(), "iname".into()),
                                (cx.t("connections", "inboundIP"), conn.inbound_ip.clone(), "iip".into()),
                                (cx.t("connections", "inboundPort"), conn.inbound_port.clone(), "iport".into()),
                            ],
                        ))
                        .child(render_section(
                            cx.t("connections", "networkApp"),
                            vec![
                                (cx.t("connections", "processName"), conn.process.clone(), "pname".into()),
                                (cx.t("connections", "processPath"), conn.process_path.clone(), "ppath".into()),
                            ],
                        ))
                        .child(render_section(
                            cx.t("connections", "route"),
                            vec![
                                (cx.t("connections", "rule"), conn.rule.clone(), "rule".into()),
                                (cx.t("connections", "rulePayload"), conn.rule_payload.clone(), "rpay".into()),
                                (cx.t("connections", "chains"), conn.chains.join(" <- "), "chains".into()),
                                (cx.t("connections", "network"), conn.network.clone(), "net".into()),
                                (cx.t("connections", "type"), conn.conn_type.clone(), "ctype".into()),
                            ],
                        ))
                        .child(render_section(
                            cx.t("connections", "metadata"),
                            vec![
                                (cx.t("connections", "connectionId"), conn.id.clone(), "cid".into()),
                                (cx.t("connections", "dnsMode"), conn.dns_mode.clone(), "dnsm".into()),
                                (cx.t("connections", "startTime"), conn.start.clone(), "start".into()),
                                (cx.t("connections", "duration"), format_elapsed_since_rfc3339_locale(&conn.start, cx.locale()), "dur".into()),
                            ],
                        )),
                )
                // Footer Actions: Close Connection + Create Rule
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .pt(px(6.0))
                        .child(
                            div()
                                .id("conn-det-close-conn")
                                .flex_shrink_0()
                                .px(px(12.0))
                                .py(px(7.0))
                                .rounded(px(8.0))
                                .bg(p.destructive.opacity(0.15))
                                .text_xs()
                                .font_medium()
                                .whitespace_nowrap()
                                .text_color(p.destructive)
                                .cursor_pointer()
                                .on_click(move |_, _, cx| {
                                    st_kill.update(cx, |s, cx| s.close_connection(cid.clone(), cx));
                                })
                                .child(cx.t("connections", "closeConnection")),
                        )
                        .child(
                            div()
                                .id("conn-det-create-rule")
                                .px(px(14.0))
                                .py(px(7.0))
                                .rounded(px(8.0))
                                .bg(p.primary)
                                .text_xs()
                                .font_medium()
                                .text_color(p.primary_foreground)
                                .cursor_pointer()
                                .on_click(move |_, _, cx| {
                                    st_qr.update(cx, |s, cx| {
                                        s.connections_ui.selected_id = None;
                                        s.connections_ui.quick_rule_target = Some(qt.clone());
                                        cx.notify();
                                    });
                                })
                                .child(cx.t("connections", "createRule")),
                        ),
                ),
        )
}

fn extract_domain_suffix(host: &str) -> String {
    let parts: Vec<&str> = host.split('.').filter(|s| !s.is_empty()).collect();
    if parts.len() >= 2 {
        format!("{}.{}", parts[parts.len() - 2], parts[parts.len() - 1])
    } else {
        host.to_string()
    }
}
