//! LogsPage with virtualized log list, level filters, search, pause, and clear.

use crate::components::lucide_icon;
use crate::i18n::ActiveI18n;
use crate::state::AppState;
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, px, uniform_list,
};
use gpui_component::StyledExt;
use gpui_component::input::{Input, InputState};

pub struct LogsPageView {
    pub state: Entity<AppState>,
    pub search_input: Entity<InputState>,
}

impl LogsPageView {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search_input = cx.new(|cx| InputState::new(window, cx).placeholder("Filter logs..."));
        Self {
            state,
            search_input,
        }
    }

    pub fn render_page(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let query = self.search_input.read(cx).value().to_lowercase();
        let s = self.state.read(cx);
        let level_filter = s.logs_ui.level_filter.clone();
        let paused = s.logs_ui.paused;

        let filtered: Vec<_> = s
            .logs
            .iter()
            .rev()
            .filter(|l| level_filter == "all" || l.log_type.eq_ignore_ascii_case(&level_filter))
            .filter(|l| query.is_empty() || l.payload.to_lowercase().contains(&query))
            .cloned()
            .collect();

        let total = filtered.len();
        let pause_ent = self.state.clone();
        let clear_ent = self.state.clone();
        let levels = ["all", "info", "warning", "error", "debug"];

        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .px(px(24.0))
            .py(px(16.0))
            // Header
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .text_xl()
                                    .font_semibold()
                                    .text_color(p.foreground)
                                    .child(cx.t("common", "logs")),
                            )
                            .child(
                                div()
                                    .px(px(8.0))
                                    .py(px(2.0))
                                    .rounded_full()
                                    .bg(p.muted)
                                    .text_xs()
                                    .text_color(p.muted_foreground)
                                    .child(format!("{}", total)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("logs-pause")
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .px(px(10.0))
                                    .py(px(6.0))
                                    .rounded(px(8.0))
                                    .border_1()
                                    .border_color(if paused { p.warning } else { p.border })
                                    .bg(if paused {
                                        p.warning.opacity(0.12)
                                    } else {
                                        p.card
                                    })
                                    .text_xs()
                                    .text_color(if paused { p.warning } else { p.foreground })
                                    .cursor_pointer()
                                    .on_click(move |_, _, cx| {
                                        pause_ent.update(cx, |s, cx| {
                                            s.logs_ui.paused = !s.logs_ui.paused;
                                            cx.notify();
                                        });
                                    })
                                    .child(lucide_icon(
                                        if paused { "play" } else { "pause" },
                                        px(13.0),
                                        if paused { p.warning } else { p.muted_foreground },
                                    ))
                                    .child(if paused { "Resume" } else { "Pause" }),
                            )
                            .child(
                                div()
                                    .id("logs-clear")
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .px(px(10.0))
                                    .py(px(6.0))
                                    .rounded(px(8.0))
                                    .border_1()
                                    .border_color(p.border)
                                    .bg(p.card)
                                    .text_xs()
                                    .text_color(p.foreground)
                                    .cursor_pointer()
                                    .hover(move |st| st.bg(p.muted))
                                    .on_click(move |_, _, cx| {
                                        clear_ent.update(cx, |s, cx| s.clear_logs(cx));
                                    })
                                    .child(lucide_icon("trash-2", px(13.0), p.muted_foreground))
                                    .child(cx.t("logs", "clear")),
                            ),
                    ),
            )
            // Level filters + Search
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.0))
                            .p(px(3.0))
                            .rounded(px(8.0))
                            .border_1()
                            .border_color(p.border)
                            .bg(p.card)
                            .children(levels.iter().enumerate().map(|(i, lvl)| {
                                let active = level_filter == *lvl;
                                let ent = self.state.clone();
                                let l_str = (*lvl).to_string();
                                div()
                                    .id(("log-lvl", i))
                                    .px(px(10.0))
                                    .py(px(4.0))
                                    .rounded(px(6.0))
                                    .text_xs()
                                    .cursor_pointer()
                                    .bg(if active {
                                        p.primary.opacity(0.15)
                                    } else {
                                        gpui::transparent_black()
                                    })
                                    .text_color(if active {
                                        p.primary
                                    } else {
                                        p.muted_foreground
                                    })
                                    .on_click(move |_, _, cx| {
                                        ent.update(cx, |s, cx| {
                                            s.logs_ui.level_filter = l_str.clone();
                                            cx.notify();
                                        });
                                    })
                                    .child(cx.t("common", lvl))
                            })),
                    )
                    .child(div().w(px(260.0)).child(Input::new(&self.search_input))),
            )
            // Virtualized Log Rows
            .child(if filtered.is_empty() {
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_sm()
                    .text_color(p.muted_foreground)
                    .child(cx.t("logs", "noLogs"))
                    .into_any_element()
            } else {
                div()
                    .flex_1()
                    .min_h(px(0.0))
                    .rounded(px(12.0))
                    .border_1()
                    .border_color(p.border)
                    .bg(p.card)
                    .p(px(8.0))
                    .child(
                        uniform_list("logs-list", total, move |range, _window, _cx| {
                            range
                                .map(|idx| {
                                    let log = &filtered[idx];
                                    let badge_color = match log.log_type.as_str() {
                                        "error" => p.destructive,
                                        "warning" | "warn" => p.warning,
                                        "info" => p.primary,
                                        _ => p.muted_foreground,
                                    };

                                    div()
                                        .id(("log-row", idx))
                                        .px(px(8.0))
                                        .py(px(4.0))
                                        .flex()
                                        .items_center()
                                        .gap(px(10.0))
                                        .text_xs()
                                        .child(
                                            div()
                                                .w(px(64.0))
                                                .flex_shrink_0()
                                                .text_size(px(11.0))
                                                .text_color(p.muted_foreground)
                                                .child(log.time.clone()),
                                        )
                                        .child(
                                            div()
                                                .w(px(58.0))
                                                .flex_shrink_0()
                                                .px(px(6.0))
                                                .py(px(1.0))
                                                .rounded(px(4.0))
                                                .bg(badge_color.opacity(0.14))
                                                .text_size(px(10.0))
                                                .font_semibold()
                                                .text_color(badge_color)
                                                .text_center()
                                                .child(log.log_type.to_uppercase()),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .overflow_hidden()
                                                .whitespace_nowrap()
                                                .text_color(p.foreground)
                                                .child(log.payload.clone()),
                                        )
                                })
                                .collect()
                        })
                        .size_full(),
                    )
                    .into_any_element()
            })
    }
}
