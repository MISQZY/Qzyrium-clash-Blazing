//! LogsPage adapted from `QzyriumVPN/src/renderer/src/pages/LogsPage.tsx`.
//!
//! - Variable height virtualized rows with autoscroll
//! - Lazy `copy_text` computed ONLY on click (zero per-frame string allocation!)
//! - Electron-exact header: `20px` `<h1>Logs</h1>` + muted segmented source switcher right beside it
//!   + 2 compact `32x32` icon-only outline buttons (`Copy`, `Trash2`)
//! - Toolbar: `288px` search + muted segmented Level selector + `36x20` `Autoscroll` Switch
//! - Bracketless centered level column + semantic connection log syntax highlighting

use crate::components::form::{mode_card, plain_select, SelectConfig};
use crate::components::toolbar::{
    icon_btn, icon_btn_disabled, search_toolbar, segmented_tabs, toolbar_checkbox_pill,
};
use crate::components::{
    app_tooltip, content_viewport_size, copy_with_feedback, empty_state, lucide_icon, page_heading,
    page_spacing_for,
};
use crate::i18n::ActiveI18n;
use crate::state::AppState;
use crate::theme::{ActiveQzyriumPalette, QzyriumPalette};
use gpui::{
    div, list, prelude::FluentBuilder as _, px, Context, Entity, InteractiveElement, IntoElement,
    ListAlignment, ListState, ParentElement, Render, SharedString, StatefulInteractiveElement,
    Styled, Subscription, Window,
};
use gpui_component::input::InputState;
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::StyledExt;
use qzyrium_core::log_format::{
    clean_log_message, parse_connection_log_parts, parse_mihomo_log_line, ConnectionLogPartKind,
};
use qzyrium_core::{LogMessage, LogSource};
use serde_json::json;
use std::rc::Rc;

use crate::format::contains_ci;

fn entry_matches_log_filter(
    entry: &LogMessage,
    level_filter: &str,
    norm_filter: &str,
    query: &str,
) -> bool {
    if level_filter != "all" && normalize_level(&entry.log_type) != norm_filter {
        return false;
    }
    query.is_empty() || contains_ci(&entry.payload, query) || contains_ci(&entry.time, query)
}

pub struct LogsPageView {
    state: Entity<AppState>,
    search_input: Entity<InputState>,
    last_filter_key: (u64, LogSource, String, String),
    last_clear_gen: u64,
    last_seq: u64,
    last_raw_len: usize,
    last_scrolled_key: (u64, LogSource, String, String, bool),
    rows: ListState,
    previous: Rc<Vec<std::sync::Arc<LogMessage>>>,
    _subs: Vec<Subscription>,
}

impl LogsPageView {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let placeholder = cx.t("logs", "searchLogs");
        let query = state.read(cx).log_search.clone();
        let (search_input, sub1) = super::search_field(
            &state,
            placeholder,
            &query,
            |s, q| s.log_search = q,
            window,
            cx,
        );
        let sub2 = cx.observe(&state, |_, _, cx| cx.notify());
        Self {
            state,
            search_input,
            last_filter_key: (u64::MAX, LogSource::Mihomo, String::new(), String::new()),
            last_clear_gen: 0,
            last_seq: 0,
            last_raw_len: 0,
            last_scrolled_key: (
                u64::MAX,
                LogSource::Mihomo,
                String::new(),
                String::new(),
                false,
            ),
            rows: ListState::new(0, ListAlignment::Top, px(120.0)),
            previous: Rc::new(Vec::new()),
            _subs: vec![sub1, sub2],
        }
    }

    pub fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = gpui::Focusable::focus_handle(self.search_input.read(cx), cx);
        window.focus(&handle, cx);
    }
}

impl Render for LogsPageView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let s = self.state.read(cx);
        let source = s.log_source;
        let level_filter = s.log_level_filter.clone();
        let auto_scroll = s.log_auto_scroll;
        let logs_version = s.logs_version;
        let query = self.search_input.read(cx).value().trim().to_lowercase();

        let (raw_logs, cur_seq, cur_clear_gen) = match source {
            LogSource::Mihomo => (&s.logs, s.logs_seq, s.logs_clear_gen),
            LogSource::App => (&s.app_logs, s.app_logs_seq, s.app_logs_clear_gen),
        };
        let total_count = raw_logs.len();

        // Incremental memoized log filtering: splice evicted front rows and newly appended tail
        // rows without re-filtering the whole ring buffer or invalidating measured heights.
        let filter_key = (logs_version, source, level_filter.clone(), query.clone());
        if self.last_filter_key != filter_key {
            let filter_changed = self.last_filter_key.0 == u64::MAX
                || self.last_filter_key.1 != filter_key.1
                || self.last_filter_key.2 != filter_key.2
                || self.last_filter_key.3 != filter_key.3
                || self.last_clear_gen != cur_clear_gen;
            let norm_filter = normalize_level(&level_filter);

            let pushed = cur_seq.wrapping_sub(self.last_seq) as usize;
            let can_incremental = !filter_changed
                && !raw_logs.is_empty()
                && pushed <= raw_logs.len()
                && self.last_raw_len.saturating_add(pushed) >= raw_logs.len();

            if can_incremental {
                let evicted_raw = self
                    .last_raw_len
                    .saturating_add(pushed)
                    .saturating_sub(raw_logs.len());
                let prev = Rc::make_mut(&mut self.previous);
                if evicted_raw > 0 && !prev.is_empty() {
                    // Find how many leading filtered items were evicted from the front of `raw_logs`.
                    let keep_front = raw_logs.front().map(std::sync::Arc::as_ptr);
                    let evicted_filtered = if let Some(front_ptr) = keep_front {
                        if let Some(pos) = prev
                            .iter()
                            .position(|item| std::sync::Arc::as_ptr(item) == front_ptr)
                        {
                            pos
                        } else {
                            // Front raw item was filtered out or all prior visible items were evicted.
                            let raw_ptrs: std::collections::HashSet<*const LogMessage> = raw_logs
                                .iter()
                                .take(raw_logs.len().saturating_sub(pushed))
                                .map(std::sync::Arc::as_ptr)
                                .collect();
                            prev.iter()
                                .take_while(|item| {
                                    !raw_ptrs.contains(&std::sync::Arc::as_ptr(item))
                                })
                                .count()
                        }
                    } else {
                        prev.len()
                    };
                    if evicted_filtered > 0 {
                        prev.drain(0..evicted_filtered);
                        self.rows.splice(0..evicted_filtered, 0);
                    }
                }
                if pushed > 0 {
                    let tail_start = raw_logs.len().saturating_sub(pushed);
                    let mut added = 0usize;
                    for entry in raw_logs.iter().skip(tail_start) {
                        if entry_matches_log_filter(entry, &level_filter, norm_filter, &query) {
                            prev.push(entry.clone());
                            added += 1;
                        }
                    }
                    if added > 0 {
                        let end = self.rows.item_count();
                        self.rows.splice(end..end, added);
                    }
                }
            } else {
                let filtered: Vec<std::sync::Arc<LogMessage>> = raw_logs
                    .iter()
                    .filter(|entry| {
                        entry_matches_log_filter(entry, &level_filter, norm_filter, &query)
                    })
                    .cloned()
                    .collect();
                let visible_count = filtered.len();
                self.rows.reset_with_uniform_height(visible_count, px(28.0));
                self.previous = Rc::new(filtered);
            }
            self.last_filter_key = filter_key;
            self.last_clear_gen = cur_clear_gen;
            self.last_seq = cur_seq;
            self.last_raw_len = total_count;
        }

        let visible_count = self.previous.len();
        let scroll_key = (
            logs_version,
            source,
            level_filter.clone(),
            query,
            auto_scroll,
        );
        if auto_scroll && visible_count > 0 && self.last_scrolled_key != scroll_key {
            self.last_scrolled_key = scroll_key;
            self.rows.scroll_to_end();
        }
        let p_list = p.clone();
        let levels = ["error", "warning", "debug", "info"]
            .map(|key| SharedString::from(cx.t("common", key).to_uppercase()));
        let max_lvl_chars = levels.iter().map(|s| s.chars().count()).max().unwrap_or(7);
        let lvl_col_w = ((max_lvl_chars as f32) * 6.5 + 8.0).clamp(64.0, 108.0);

        let st_src_mihomo = self.state.clone();
        let st_src_app = self.state.clone();
        let st_open_dir = self.state.clone();
        let st_row_copy = self.state.clone();
        let logs_copied = self.state.read(cx).is_copied("logs:all");
        let logs_redacted_copied = self.state.read(cx).is_copied("logs:redacted");
        let logs_dir = self.state.read(cx).services.data_dir.join("logs");
        let copied_msg = cx.t("logs", "copied");
        let st_clear = self.state.clone();
        let st_lvl = self.state.clone();
        let st_autoscroll = self.state.clone();
        let level_items: Vec<(String, String)> = ["all", "debug", "info", "warning", "error"]
            .into_iter()
            .map(|lvl| (lvl.to_string(), cx.t("common", lvl)))
            .collect();

        let (padding, gap) =
            page_spacing_for(content_viewport_size(self.state.read(cx), window).width);
        div()
            .size_full()
            .flex()
            .flex_col()
            .p(padding)
            .gap(gap)
            // Header: h1 + Segmented source switcher left | [Copy -> Clear] actions right
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(10.0))
                            .child(page_heading(cx.t("logs", "logs"), &p))
                            // Muted segmented Dual Log Source Switcher (`bg-muted/40`)
                            .child(segmented_tabs(
                                &p,
                                [
                                    mode_card(
                                        &p,
                                        "logs-src-mihomo",
                                        None,
                                        cx.t("logs", "connectionLogs"),
                                        source == LogSource::Mihomo,
                                        false,
                                        move |_, _, cx| {
                                            st_src_mihomo.update(cx, |s, cx| {
                                                s.log_source = LogSource::Mihomo;
                                                s.save_settings_patch(
                                                    json!({ "general": { "logsSource": "mihomo" } }),
                                                    cx,
                                                );
                                                cx.notify();
                                            });
                                        },
                                    )
                                    .into_any_element(),
                                    mode_card(
                                        &p,
                                        "logs-src-app",
                                        None,
                                        cx.t("logs", "applicationLogs"),
                                        source == LogSource::App,
                                        false,
                                        move |_, _, cx| {
                                            st_src_app.update(cx, |s, cx| {
                                                s.log_source = LogSource::App;
                                                s.save_settings_patch(
                                                    json!({ "general": { "logsSource": "app" } }),
                                                    cx,
                                                );
                                                cx.notify();
                                            });
                                        },
                                    )
                                    .into_any_element(),
                                ],
                            )),
                    )
                    // Compact toolbar action buttons (`Copy Redacted`, `Copy`, `Open Folder`, `Clear`)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap(px(8.0))
                            .child(if logs_redacted_copied {
                                div()
                                    .id("logs-copy-redacted-btn")
                                    .size(px(32.0))
                                    .rounded_full()
                                    .bg(p.success.opacity(0.14))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .flex_shrink_0()
                                    .cursor_pointer()
                                    .child(lucide_icon("check", px(14.0), p.success))
                                    .into_any_element()
                            } else if visible_count == 0 {
                                icon_btn_disabled(&p, "logs-copy-redacted-btn", "shield-check", 32.0)
                                    .into_any_element()
                            } else {
                                icon_btn(&p, "logs-copy-redacted-btn", "shield-check", 32.0)
                                    .tooltip(app_tooltip(cx.t("logs", "copyRedacted")))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let raw_text: String = this
                                            .previous
                                            .iter()
                                            .map(|e| {
                                                format!(
                                                    "[{}] {} {}",
                                                    e.time,
                                                    normalize_level(&e.log_type)
                                                        .to_ascii_uppercase(),
                                                    e.payload
                                                )
                                            })
                                            .collect::<Vec<_>>()
                                            .join("\n");
                                        let redacted =
                                            qzyrium_core::backup::redact_diagnostic_text(
                                                &raw_text,
                                            );
                                        let msg = cx.t("logs", "copied");
                                        copy_with_feedback(
                                            &this.state,
                                            "logs:redacted",
                                            redacted,
                                            msg,
                                            cx,
                                        );
                                    }))
                                    .into_any_element()
                            })
                            .child(if logs_copied {
                                div()
                                    .id("logs-copy-btn")
                                    .size(px(32.0))
                                    .rounded_full()
                                    .bg(p.success.opacity(0.14))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .flex_shrink_0()
                                    .cursor_pointer()
                                    .child(lucide_icon("check", px(14.0), p.success))
                                    .into_any_element()
                            } else if visible_count == 0 {
                                icon_btn_disabled(&p, "logs-copy-btn", "copy", 32.0)
                                    .into_any_element()
                            } else {
                                icon_btn(&p, "logs-copy-btn", "copy", 32.0)
                                    .tooltip(app_tooltip(cx.t("logs", "copyLogs")))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        // Lazy formatting only when user actually clicks Copy!
                                        let copy_text: String = this
                                            .previous
                                            .iter()
                                            .map(|e| {
                                                format!(
                                                    "[{}] {} {}",
                                                    e.time,
                                                    normalize_level(&e.log_type)
                                                        .to_ascii_uppercase(),
                                                    e.payload
                                                )
                                            })
                                            .collect::<Vec<_>>()
                                            .join("\n");
                                        let msg = cx.t("logs", "copied");
                                        copy_with_feedback(
                                            &this.state, "logs:all", copy_text, msg, cx,
                                        );
                                    }))
                                    .into_any_element()
                            })
                            .child(
                                icon_btn(&p, "logs-open-folder-btn", "folder-open", 32.0)
                                    .tooltip(app_tooltip(cx.t("logs", "openLogsFolder")))
                                    .on_click(move |_, _, cx| {
                                        let _ = std::fs::create_dir_all(&logs_dir);
                                        if let Err(e) =
                                            st_open_dir.read(cx).services.hooks.open_path(logs_dir.clone())
                                        {
                                            st_open_dir.update(cx, |s, cx| {
                                                s.push_toast(
                                                    e.to_string(),
                                                    crate::state::ToastKind::Error,
                                                    cx,
                                                );
                                            });
                                        }
                                    }),
                            )
                            .child(if total_count > 0 {
                                let dest = p.destructive;
                                div()
                                    .id("logs-clear-btn")
                                    .size(px(32.0))
                                    .rounded_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .flex_shrink_0()
                                    .cursor_pointer()
                                    .tooltip(app_tooltip(cx.t("logs", "clearLogs")))
                                    .hover(move |st| st.bg(dest.opacity(0.14)))
                                    .active(move |st| st.bg(dest.opacity(0.22)))
                                    .on_click(move |_, _, cx| {
                                        st_clear.update(cx, |s, cx| s.clear_logs(cx));
                                    })
                                    .child(lucide_icon("trash", px(14.0), p.muted_foreground))
                                    .into_any_element()
                            } else {
                                icon_btn_disabled(&p, "logs-clear-btn", "trash", 32.0)
                                    .into_any_element()
                            }),
                    ),
            )
            // Toolbar: Adaptive Search left | [Level filter -> Autoscroll switch] right
            .child(search_toolbar(
                &p,
                &self.search_input,
                None,
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.0))
                    .child(plain_select(
                        "logs-level-dropdown-btn",
                        level_filter,
                        level_items,
                        SelectConfig {
                            min_width: Some(px(120.0)),
                            menu_min_w: px(176.0),
                            scrollable: false,
                            ..Default::default()
                        },
                        move |lvl, cx| {
                            st_lvl.update(cx, |s, cx| {
                                s.log_level_filter = lvl.clone();
                                s.save_settings_patch(
                                    json!({ "general": { "logsLevel": lvl } }),
                                    cx,
                                );
                                cx.notify();
                            });
                        },
                    ))
                    .child(toolbar_checkbox_pill(
                        &p,
                        "logs-autoscroll-toggle",
                        auto_scroll,
                        cx.t("logs", "autoscroll"),
                        move |_, _, cx| {
                            st_autoscroll.update(cx, |s, cx| {
                                let next = !s.log_auto_scroll;
                                s.log_auto_scroll = next;
                                s.save_settings_patch(
                                    json!({ "general": { "logsAutoScroll": next } }),
                                    cx,
                                );
                                cx.notify();
                            });
                        },
                    )),
            ))
            // Virtualized Monospace Terminal Log Panel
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
                            .font_family(crate::theme::mono_font(cx))
                            .overflow_hidden()
                    .when(visible_count == 0, |col| {
                        col.child(empty_state(
                            &p,
                            "tabler/list-details",
                            false,
                            if total_count == 0 {
                                cx.t("logs", "noLogEntriesRecordedYet")
                            } else {
                                cx.t("logs", "noMatchingEntries")
                            },
                            None,
                            None,
                        ))
                    })
                    .when(visible_count > 0, |col| {
                        col.child(
                            div()
                                .relative()
                                .flex_1()
                                .min_w(px(0.0))
                                .min_h(px(0.0))
                                .w_full()
                                .py(px(6.0))
                                .overflow_hidden()
                                .child(
                                    list(
                                        self.rows.clone(),
                                        cx.processor(move |this, idx: usize, _, cx| {
                                        let entry = &this.previous[idx];
                                        let p_c = p_list.clone();
                                        let p_h = p_list.clone();
                                        let norm = normalize_level(&entry.log_type);
                                        let (lvl_text, lvl_color) = match norm {
                                            "error" => (levels[0].clone(), p_c.log_error),
                                            "warning" => (levels[1].clone(), p_c.log_warning),
                                            "debug" => (levels[2].clone(), p_c.log_debug),
                                            _ => (levels[3].clone(), p_c.log_info),
                                        };
                                        let time_short = entry
                                            .time
                                            .rsplit_once(' ')
                                            .map_or(entry.time.as_str(), |(_, time)| time);
                                        let is_mihomo = entry.source == LogSource::Mihomo;
                                        let st_cp = st_row_copy.clone();
                                        let row_copy_key = {
                                            use std::hash::{Hash, Hasher};
                                            let mut h = std::collections::hash_map::DefaultHasher::new();
                                            entry.timestamp_ms.hash(&mut h);
                                            entry.time.hash(&mut h);
                                            entry.payload.hash(&mut h);
                                            format!("log-row:{:x}", h.finish())
                                        };
                                        let row_copied = st_row_copy.read(cx).is_copied(&row_copy_key);
                                        let raw_copy = entry.payload.clone();
                                        let copied_lbl = copied_msg.clone();
                                        div()
                                            .id(("log-row", idx))
                                            .group("log-row")
                                            .w_full()
                                            .py(px(4.0))
                                            .line_height(px(19.5))
                                            .px(px(16.0))
                                            .border_b_1()
                                            .border_color(p_c.foreground.opacity(0.06))
                                            .font_family(crate::theme::mono_font(cx))
                                            .text_size(px(12.0))
                                            .flex()
                                            .items_start()
                                            .gap(px(12.0))
                                            .cursor_pointer()
                                            .hover(move |st| {
                                                let hover_alpha = if p_h.mode == crate::theme::ThemeModeKind::Dark {
                                                    0.06
                                                } else {
                                                    0.045
                                                };
                                                st.bg(p_h.foreground.opacity(hover_alpha))
                                            })
                                            .on_click(move |_, _, cx| {
                                                copy_with_feedback(
                                                    &st_cp,
                                                    row_copy_key.clone(),
                                                    raw_copy.clone(),
                                                    copied_lbl.clone(),
                                                    cx,
                                                );
                                            })
                                            .child(
                                                div()
                                                    .w(px(62.0))
                                                    .flex_shrink_0()
                                                    .whitespace_nowrap()
                                                    .text_size(px(11.0))
                                                    .text_color(p_c.muted_foreground.opacity(0.78))
                                                    .child(time_short.to_string()),
                                            )
                                            .child(
                                                div()
                                                    .w(px(lvl_col_w))
                                                    .flex_shrink_0()
                                                    .overflow_hidden()
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .text_size(px(10.5))
                                                    .font_semibold()
                                                    .text_color(lvl_color)
                                                    .child(div().min_w(px(0.0)).truncate().child(lvl_text)),
                                            )
                                            .child(render_highlighted_payload(
                                                &p_c,
                                                &entry.payload,
                                                is_mihomo,
                                            ))
                                            .child(
                                                div()
                                                    .flex_shrink_0()
                                                    .when(row_copied, |el| el.opacity(1.0))
                                                    .when(!row_copied, |el| {
                                                        el.opacity(0.0).group_hover(
                                                            "log-row",
                                                            |st| st.opacity(0.75),
                                                        )
                                                    })
                                                    .child(lucide_icon(
                                                        if row_copied { "check" } else { "copy" },
                                                        px(12.0),
                                                        if row_copied {
                                                            p_c.success
                                                        } else {
                                                            p_c.muted_foreground
                                                        },
                                                    )),
                                            )
                                            .into_any_element()
                                    }),
                                    )
                                    .size_full()
                                    .pr(px(crate::components::SCROLLBAR_GUTTER)),
                                )
                                .vertical_scrollbar(&self.rows),
                        )
                    }),
                    )
                    .when(p.seasonal_effect.is_some(), |el| {
                        el.child(crate::components::seasonal::card_seasonal_overlay(
                            &p, 14.0, false,
                        ))
                    }),
            )
    }
}

fn normalize_level(raw: &str) -> &'static str {
    match raw.to_ascii_lowercase().as_str() {
        "error" | "fatal" => "error",
        "warn" | "warning" => "warning",
        "debug" => "debug",
        _ => "info",
    }
}

/// Syntax-highlight Mihomo connection logs with neutral brackets (matching Electron `log-presentation.ts`).
fn render_highlighted_payload(
    p: &QzyriumPalette,
    payload: &str,
    is_mihomo: bool,
) -> impl IntoElement {
    let cleaned = if is_mihomo {
        parse_mihomo_log_line(payload).1
    } else {
        clean_log_message(payload)
    };
    let default_color = p.foreground.opacity(0.9);
    let color_for = |kind: Option<ConnectionLogPartKind>| match kind {
        Some(ConnectionLogPartKind::Source) => p.log_source,
        Some(ConnectionLogPartKind::Arrow) => p.log_arrow,
        Some(ConnectionLogPartKind::Destination) => p.log_destination,
        Some(ConnectionLogPartKind::Rule) => p.log_rule,
        Some(ConnectionLogPartKind::Proxy) => p.log_proxy,
        Some(ConnectionLogPartKind::Node) => p.log_node,
        None => default_color,
    };

    let mut text = String::new();
    let mut spans = Vec::new();
    if is_mihomo {
        if let Some(parts) = parse_connection_log_parts(&cleaned) {
            for part in parts {
                if part.text.is_empty() {
                    continue;
                }
                let start = text.len();
                text.push_str(&part.text);
                spans.push((
                    start..text.len(),
                    gpui::HighlightStyle {
                        color: Some(color_for(part.kind)),
                        ..Default::default()
                    },
                ));
            }
        }
    }
    if text.is_empty() {
        text = cleaned;
        if !text.is_empty() {
            spans.push((
                0..text.len(),
                gpui::HighlightStyle {
                    color: Some(default_color),
                    ..Default::default()
                },
            ));
        }
    }

    let row = div().flex_1().min_w(px(0.0)).overflow_hidden();
    if crate::components::has_flag(&text) {
        let mut row = row.flex().flex_wrap().items_start();
        for (range, style) in spans {
            let color = style.color.unwrap_or(default_color);
            for (emoji, segment) in qzyrium_core::split_emoji_segments(&text[range]) {
                if emoji {
                    row = row.child(
                        div()
                            .max_w_full()
                            .min_w(px(0.0))
                            .child(crate::components::flag_text(&segment)),
                    );
                } else if !segment.is_empty() {
                    row = row.child(
                        div()
                            .min_w(px(0.))
                            .max_w_full()
                            .text_color(color)
                            .child(segment),
                    );
                }
            }
        }
        row
    } else {
        row.child(gpui::StyledText::new(text).with_highlights(spans))
    }
}
