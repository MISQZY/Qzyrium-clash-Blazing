//! LogsPage adapted from `QzyriumVPN/src/renderer/src/pages/LogsPage.tsx`.
//!
//! - Variable height virtualized rows with autoscroll
//! - Lazy `copy_text` computed ONLY on click (zero per-frame string allocation!)
//! - Electron-exact header: `20px` `<h1>Logs</h1>` + muted segmented source switcher right beside it
//!   + 2 compact `32x32` icon-only outline buttons (`Copy`, `Trash2`)
//! - Toolbar: `288px` search + muted segmented Level selector + `36x20` `Autoscroll` Switch
//! - Bracketless centered level column + semantic connection log syntax highlighting

use crate::components::{app_tooltip, lucide_icon, render_switch_visual};
use crate::components::{page_heading, page_spacing};
use crate::i18n::ActiveI18n;
use crate::state::{AppState, ToastKind};
use crate::theme::{ActiveQzyriumPalette, QzyriumPalette};
use gpui::{
    Context, Entity, InteractiveElement, IntoElement, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, Subscription,
    Window, deferred, div, prelude::FluentBuilder as _, px, list, ListAlignment, ListState,
};
use gpui_component::StyledExt;
use gpui_component::input::{Input, InputState};
use qzyrium_core::{LogMessage, LogSource};
use serde_json::json;
use std::rc::Rc;

pub struct LogsPageView {
    state: Entity<AppState>,
    search_input: Entity<InputState>,
    last_filter_key: (u64, LogSource, String, String),
    last_scrolled_key: (u64, LogSource, String, String, bool),
    level_picker_open: bool,
    rows: ListState,
    previous: Rc<Vec<std::sync::Arc<LogMessage>>>,
    _subs: Vec<Subscription>,
}

impl LogsPageView {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let placeholder = cx.t("logs", "searchLogs");
        let query = state.read(cx).log_search.clone();
        let (search_input, sub1) = super::search_field(
            &state, placeholder, &query, |s, q| s.log_search = q, window, cx,
        );
        let sub2 = cx.observe(&state, |_, _, cx| cx.notify());
        Self {
            state,
            search_input,
            last_filter_key: (u64::MAX, LogSource::Mihomo, String::new(), String::new()),
            last_scrolled_key: (u64::MAX, LogSource::Mihomo, String::new(), String::new(), false),
            level_picker_open: false,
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
        let query = self.search_input.read(cx).value().trim().to_ascii_lowercase();

        let raw_logs = match source {
            LogSource::Mihomo => &s.logs,
            LogSource::App => &s.app_logs,
        };
        let total_count = raw_logs.len();

        // Memoize filtered log snapshot so unrelated repaints skip O(N) filtering & remeasuring!
        let filter_key = (logs_version, source, level_filter.clone(), query.clone());
        if self.last_filter_key != filter_key {
            self.last_filter_key = filter_key;
            let norm_filter = normalize_level(&level_filter);
            let filtered: Vec<std::sync::Arc<LogMessage>> = raw_logs
                .iter()
                .filter(|entry| {
                    if level_filter != "all" && normalize_level(&entry.log_type) != norm_filter {
                        return false;
                    }
                    query.is_empty()
                        || entry.payload.to_ascii_lowercase().contains(&query)
                        || entry.time.to_ascii_lowercase().contains(&query)
                })
                .cloned()
                .collect();

            let visible_count = filtered.len();
            let old_len = self.rows.item_count();
            let common = old_len.min(visible_count);
            if let Some(first) = self
                .previous
                .iter()
                .zip(&filtered)
                .position(|(a, b)| !std::sync::Arc::ptr_eq(a, b))
            {
                self.rows.remeasure_items(first..common);
            }
            if old_len != visible_count {
                self.rows.splice(common..old_len, visible_count - common);
            }
            self.previous = Rc::new(filtered);
        }

        let entries_rc = self.previous.clone();
        let visible_count = entries_rc.len();
        let scroll_key = (logs_version, source, level_filter.clone(), query, auto_scroll);
        if auto_scroll && visible_count > 0 && self.last_scrolled_key != scroll_key {
            self.last_scrolled_key = scroll_key;
            self.rows.scroll_to_end();
        }
        let entries_for_copy = entries_rc.clone();
        let p_list = p.clone();
        let levels = ["error", "warning", "debug", "info"]
            .map(|key| SharedString::from(cx.t("common", key).to_uppercase()));

        let st_src_mihomo = self.state.clone();
        let st_src_app = self.state.clone();
        let st_copy = self.state.clone();
        let st_clear = self.state.clone();
        let st_autoscroll = self.state.clone();

        div()
            .size_full()
            .flex()
            .flex_col()
            .p(page_spacing(window).0)
            .gap(page_spacing(window).1)
            // Header: `20px` h1 + muted segmented source switcher right beside it + 2 compact 32x32 icon buttons
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .flex_wrap()
                    .gap(px(14.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(12.0))
                            .child(page_heading(cx.t("logs", "logs"), &p))
                            // Muted segmented Dual Log Source Switcher (`bg-muted/40`)
                            .child(
                                div()
                                    .flex()
                                    .p(px(2.0))
                                    .rounded(px(8.0))
                                    .bg(p.muted.opacity(0.4))
                                    .border_1()
                                    .border_color(p.border.opacity(0.8))
                                    .child(
                                        div()
                                            .id("logs-src-mihomo")
                                            .px(px(10.0))
                                            .py(px(4.0))
                                            .rounded(px(6.0))
                                            .text_size(px(11.0))
                                            .font_medium()
                                            .cursor_pointer()
                                            .when(source == LogSource::Mihomo, |b| {
                                                b.bg(p.background)
                                                    .shadow_sm()
                                                    .text_color(p.foreground)
                                            })
                                            .when(source != LogSource::Mihomo, |b| {
                                                b.text_color(p.muted_foreground)
                                                    .hover(move |style| style.text_color(p.foreground))
                                            })
                                            .on_click(move |_, _, cx| {
                                                st_src_mihomo.update(cx, |s, cx| {
                                                    s.log_source = LogSource::Mihomo;
                                                    s.save_settings_patch(
                                                        json!({ "general": { "logsSource": "mihomo" } }),
                                                        cx,
                                                    );
                                                    cx.notify();
                                                });
                                            })
                                            .child(cx.t("logs", "connectionLogs")),
                                    )
                                    .child(
                                        div()
                                            .id("logs-src-app")
                                            .px(px(10.0))
                                            .py(px(4.0))
                                            .rounded(px(6.0))
                                            .text_size(px(11.0))
                                            .font_medium()
                                            .cursor_pointer()
                                            .when(source == LogSource::App, |b| {
                                                b.bg(p.background)
                                                    .shadow_sm()
                                                    .text_color(p.foreground)
                                            })
                                            .when(source != LogSource::App, |b| {
                                                b.text_color(p.muted_foreground)
                                                    .hover(move |style| style.text_color(p.foreground))
                                            })
                                            .on_click(move |_, _, cx| {
                                                st_src_app.update(cx, |s, cx| {
                                                    s.log_source = LogSource::App;
                                                    s.save_settings_patch(
                                                        json!({ "general": { "logsSource": "app" } }),
                                                        cx,
                                                    );
                                                    cx.notify();
                                                });
                                            })
                                            .child(cx.t("logs", "applicationLogs")),
                                    ),
                            ),
                    )
                    // 2 compact 32x32 icon-only outline buttons (`Copy`, `Trash2`)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .id("logs-copy-btn")
                                    .size(px(32.0))
                                    .rounded(px(8.0))
                                    .bg(p.card.opacity(0.6))
                                    .border_1()
                                    .border_color(p.border)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .when(visible_count == 0, |b| b.opacity(0.45))
                                    .when(visible_count > 0, |b| {
                                        b.cursor_pointer()
                                            .hover(move |st| st.bg(p.muted))
                                            .on_click(move |_, _, cx| {
                                                // Lazy formatting only when user actually clicks Copy!
                                                let copy_text: String = entries_for_copy
                                                    .iter()
                                                    .map(|e| {
                                                        format!(
                                                            "[{}] {} {}",
                                                            e.time,
                                                            normalize_level(&e.log_type).to_ascii_uppercase(),
                                                            e.payload
                                                        )
                                                    })
                                                    .collect::<Vec<_>>()
                                                    .join("\n");
                                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                                    copy_text,
                                                ));
                                                st_copy.update(cx, |s, cx| {
                                                    s.push_toast(cx.t("logs", "copied"), ToastKind::Info, cx);
                                                });
                                            })
                                    })
                                    .child(lucide_icon("copy", px(14.0), p.muted_foreground)),
                            )
                            .child(
                                div()
                                    .id("logs-clear-btn")
                                    .size(px(32.0))
                                    .rounded(px(8.0))
                                    .bg(p.card.opacity(0.6))
                                    .border_1()
                                    .border_color(p.border)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .when(total_count == 0, |b| b.opacity(0.45))
                                    .when(total_count > 0, |b| {
                                        b.cursor_pointer()
                                            .tooltip(app_tooltip(cx.t("logs", "clearLogs")))
                                            .hover(move |st| st.bg(p.destructive.opacity(0.14)))
                                            .on_click(move |_, _, cx| {
                                                st_clear.update(cx, |s, cx| s.clear_logs(cx));
                                            })
                                    })
                                    .child(lucide_icon("trash", px(14.0), p.muted_foreground)),
                            ),
                    ),
            )
            // Toolbar: justify_between -> 288px Search left; right group = compact Level dropdown + 36x20 Autoscroll Switch (exact Electron LogsPage.tsx)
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
                            .min_w(px(200.0))
                            .max_w(px(360.0))
                            .child(Input::new(&self.search_input)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .relative()
                                    .child(
                                        div()
                                            .id("logs-level-dropdown-btn")
                                            .h(px(32.0))
                                            .min_w(px(120.0))
                                            .px(px(10.0))
                                            .rounded(px(8.0))
                                            .bg(p.card.opacity(0.6))
                                            .border_1()
                                            .border_color(p.border)
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap(px(8.0))
                                            .text_xs()
                                            .text_color(if level_filter == "all" {
                                                p.muted_foreground
                                            } else {
                                                p.foreground
                                            })
                                            .cursor_pointer()
                                            .hover(move |st| st.bg(p.muted))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.level_picker_open = !this.level_picker_open;
                                                cx.notify();
                                            }))
                                            .child(cx.t("common", &level_filter))
                                            .child(lucide_icon(
                                                "chevron-down",
                                                px(13.0),
                                                p.muted_foreground,
                                            )),
                                    )
                                    .when(self.level_picker_open, |wrap| {
                                        wrap.child(
                                            deferred(
                                                div()
                                                    .id("logs-level-popover")
                                                    .absolute()
                                                    .top(px(36.0))
                                                    .right_0()
                                                    .occlude()
                                                    .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
                                                    .on_scroll(|_, _, cx| cx.stop_propagation())
                                                    .w(px(148.0))
                                                    .p(px(4.0))
                                                    .rounded(px(9.0))
                                                    .bg(p.popover)
                                                    .border_1()
                                                    .border_color(p.border)
                                                    .shadow_lg()
                                                    .flex()
                                                    .flex_col()
                                                    .gap(px(2.0))
                                                    .children(
                                                        ["all", "debug", "info", "warning", "error"]
                                                            .iter()
                                                            .map(|lvl| {
                                                                let active = level_filter == *lvl;
                                                                let st_lvl = self.state.clone();
                                                                let l_owned = (*lvl).to_string();
                                                                let label = cx.t("common", lvl);
                                                                div()
                                                                    .id(SharedString::from(format!(
                                                                        "log-lvl-{}",
                                                                        *lvl
                                                                    )))
                                                                    .px(px(9.0))
                                                                    .py(px(5.0))
                                                                    .rounded(px(6.0))
                                                                    .text_xs()
                                                                    .whitespace_nowrap()
                                                                    .text_color(if active {
                                                                        p.primary
                                                                    } else {
                                                                        p.popover_foreground
                                                                    })
                                                                    .cursor_pointer()
                                                                    .hover(move |st| st.bg(p.muted))
                                                                    .on_click(cx.listener(
                                                                        move |this, _, _, cx| {
                                                                            this.level_picker_open =
                                                                                false;
                                                                            st_lvl.update(cx, |s, cx| {
                                                                                s.log_level_filter =
                                                                                    l_owned.clone();
                                                                                s.save_settings_patch(
                                                                                    json!({ "general": { "logsLevel": l_owned } }),
                                                                                    cx,
                                                                                );
                                                                                cx.notify();
                                                                            });
                                                                        },
                                                                    ))
                                                                    .child(label)
                                                            }),
                                                    ),
                                            )
                                            .with_priority(20),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .id("logs-autoscroll-toggle")
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .cursor_pointer()
                                    .on_click(move |_, _, cx| {
                                        st_autoscroll.update(cx, |s, cx| {
                                            let next = !s.log_auto_scroll;
                                            s.log_auto_scroll = next;
                                            s.save_settings_patch(
                                                json!({ "general": { "logsAutoScroll": next } }),
                                                cx,
                                            );
                                            cx.notify();
                                        });
                                    })
                                    .child(render_switch_visual(auto_scroll, &p))
                                    .child(
                                        div()
                                            .text_size(px(11.0))
                                            .font_medium()
                                            .text_color(p.foreground)
                                            .child(cx.t("logs", "autoscroll")),
                                    ),
                            ),
                    ),
            )
            // Virtualized Monospace Terminal Log Panel
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.0))
                    .rounded(px(12.0))
                    .border_1()
                    .border_color(p.border)
                    .bg(p.card)
                    .font_family("Consolas")
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .when(visible_count == 0, |col| {
                        col.items_center()
                            .justify_center()
                            .py(px(64.0))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(p.muted_foreground)
                                    .child(if total_count == 0 {
                                        cx.t("logs", "noLogEntriesRecordedYet")
                                    } else {
                                        cx.t("logs", "noMatchingEntries")
                                    }),
                            )
                    })
                    .when(visible_count > 0, |col| {
                        col.child(
                            list(self.rows.clone(), move |idx, _, _| {
                                let entry = &entries_rc[idx];
                                let p_c = p_list.clone();
                                let p_h = p_list.clone();
                                let norm = normalize_level(&entry.log_type);
                                let (lvl_text, lvl_color) = match norm {
                                    "error" => (levels[0].clone(), p_c.log_error),
                                    "warning" => (levels[1].clone(), p_c.log_warning),
                                    "debug" => (levels[2].clone(), p_c.log_debug),
                                    _ => (levels[3].clone(), p_c.log_info),
                                };
                                div()
                                    .id(("log-row", idx))
                                    .w_full()
                                    .py(px(4.0)).line_height(px(19.5))
                                    .px(px(16.0))
                                    .border_b_1()
                                    .border_color(p_c.border.opacity(0.4))
                                    .font_family("Consolas")
                                    .text_size(px(12.0))
                                    .flex()
                                    .items_start()
                                    .gap(px(12.0))
                                    .hover(move |st| st.bg(p_h.muted.opacity(0.2)))
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .text_color(p_c.muted_foreground)
                                            .child(format!("[{}]", entry.time.rsplit_once(' ').map_or(entry.time.as_str(), |(_, time)| time))),
                                    )
                                    .child(
                                        div()
                                            .w(px(96.0))
                                            .text_size(px(10.0))
                                            .flex_shrink_0()
                                            .text_center()
                                            .when(norm != "debug", |el| el.font_semibold())
                                            .text_color(lvl_color)
                                            .child(lvl_text),
                                    )
                                    .child(render_highlighted_payload(&p_c, &entry.payload))
                                    .into_any_element()
                            })
                            .size_full(),
                        )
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

/// Syntax-highlight Mihomo connection logs:
/// `[TCP] 127.0.0.1:52341 --> example.com:443 match DomainSuffix using PROXY[DE-1]`
fn render_highlighted_payload(p: &QzyriumPalette, payload: &str) -> impl IntoElement {
    // A single text run wraps as a paragraph even across highlighted sections.
    let mut text = String::new();
    let mut spans = Vec::new();
    let mut append = |value: &str, color| {
        let start = text.len();
        text.push_str(value);
        if !value.is_empty() {
            spans.push((start..text.len(), gpui::HighlightStyle {
                color: Some(color),
                ..Default::default()
            }));
        }
    };
    if let Some((left, rest)) = payload.split_once("-->") {
        append(left, p.log_source);
        append("\u{2192}", p.log_arrow);
        let (route, via) = rest.split_once(" using ").unwrap_or((rest, ""));
        if let Some((destination, rule)) = route.split_once(" match ") {
            append(destination, p.log_destination);
            append(" match ", p.foreground);
            append(rule, p.log_rule);
        } else {
            append(route, p.log_destination);
        }
        if !via.is_empty() {
            append(" using ", p.foreground);
            if let Some((proxy, node)) = via.split_once('[') {
                append(proxy, p.log_proxy);
                append(" [", p.foreground);
                append(node, p.log_node);
            } else {
                append(via, p.log_proxy);
            }
        }
    } else {
        append(payload, p.foreground.opacity(0.9));
    }
    let row = div().flex_1().min_w(px(0.0));
    if crate::components::has_flag(&text) {
        let mut row = row.flex().flex_wrap().items_center();
        for (range, style) in spans {
            for (emoji, segment) in qzyrium_core::split_emoji_segments(&text[range]) {
                if emoji {
                    row = row.child(crate::components::flag_text(&segment));
                } else {
                    row = row.child(div().min_w(px(0.)).text_color(style.color.unwrap_or(p.foreground)).child(segment));
                }
            }
        }
        row
    } else {
        row.child(gpui::StyledText::new(text).with_highlights(spans))
    }
}
