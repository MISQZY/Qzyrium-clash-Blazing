//! ConnectionsPage with virtualized list, ConnectionDetailsDialog, and QuickRuleDialog.

use crate::components::lucide_icon;
use crate::format::format_bytes;
use crate::i18n::ActiveI18n;
use crate::state::{AppState, CoreState};
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder as _, px, uniform_list,
};
use gpui_component::StyledExt;
use gpui_component::input::{Input, InputState};

pub struct ConnectionsPageView {
    pub state: Entity<AppState>,
    pub search_input: Entity<InputState>,
}

impl ConnectionsPageView {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search_input = cx.new(|cx| InputState::new(window, cx).placeholder("Search host / IP / rule..."));
        Self {
            state,
            search_input,
        }
    }

    pub fn render_page(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let query = self.search_input.read(cx).value().to_lowercase();
        let s = self.state.read(cx);
        let running = s.core_status == CoreState::Running;
        let paused = s.connections_ui.paused;
        let selected_id = s.connections_ui.selected_id.clone();

        let filtered: Vec<_> = s
            .connections_ui
            .items
            .iter()
            .filter(|c| {
                if query.is_empty() {
                    return true;
                }
                c.host.to_lowercase().contains(&query)
                    || c.destination.to_lowercase().contains(&query)
                    || c.rule.to_lowercase().contains(&query)
                    || c.chains.iter().any(|ch| ch.to_lowercase().contains(&query))
            })
            .cloned()
            .collect();

        let total_count = filtered.len();
        let selected_conn = selected_id
            .as_deref()
            .and_then(|id| s.connections_ui.items.iter().find(|c| c.id == id))
            .cloned();

        let pause_ent = self.state.clone();
        let refresh_ent = self.state.clone();
        let close_all_ent = self.state.clone();
        let list_items = filtered.clone();
        let list_state_ent = self.state.clone();

        div()
            .relative()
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
                                    .child(cx.t("common", "connections")),
                            )
                            .child(
                                div()
                                    .px(px(8.0))
                                    .py(px(2.0))
                                    .rounded_full()
                                    .bg(p.muted)
                                    .text_xs()
                                    .text_color(p.muted_foreground)
                                    .child(format!("{}", total_count)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("conn-pause-btn")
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
                                            s.connections_ui.paused = !s.connections_ui.paused;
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
                                    .id("conn-refresh-btn")
                                    .p(px(7.0))
                                    .rounded(px(8.0))
                                    .border_1()
                                    .border_color(p.border)
                                    .bg(p.card)
                                    .cursor_pointer()
                                    .hover(move |st| st.bg(p.muted))
                                    .on_click(move |_, _, cx| {
                                        refresh_ent.update(cx, |s, cx| s.fetch_connections(cx));
                                    })
                                    .child(lucide_icon("refresh-cw", px(14.0), p.foreground)),
                            )
                            .child(
                                div()
                                    .id("conn-close-all")
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .px(px(10.0))
                                    .py(px(6.0))
                                    .rounded(px(8.0))
                                    .border_1()
                                    .border_color(p.destructive.opacity(0.35))
                                    .bg(p.destructive.opacity(0.10))
                                    .text_xs()
                                    .text_color(p.destructive)
                                    .cursor_pointer()
                                    .on_click(move |_, _, cx| {
                                        close_all_ent
                                            .update(cx, |s, cx| s.close_all_connections(cx));
                                    })
                                    .child(lucide_icon("x", px(13.0), p.destructive))
                                    .child(cx.t("connections", "closeAll")),
                            ),
                    ),
            )
            // Search toolbar
            .child(div().w(px(320.0)).child(Input::new(&self.search_input)))
            // Virtualized Connections List
            .child(if !running {
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_sm()
                    .text_color(p.muted_foreground)
                    .child(cx.t("common", "providersRequireCore"))
                    .into_any_element()
            } else if filtered.is_empty() {
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_sm()
                    .text_color(p.muted_foreground)
                    .child(cx.t("connections", "noConnections"))
                    .into_any_element()
            } else {
                div()
                    .flex_1()
                    .min_h(px(0.0))
                    .child(
                        uniform_list("connections-list", total_count, move |range, _window, _cx| {
                            range
                                .map(|idx| {
                                    let conn = &list_items[idx];
                                    let host = if conn.host.is_empty() {
                                        conn.destination.clone()
                                    } else {
                                        conn.host.clone()
                                    };
                                    let chain_str = conn.chains.join(" → ");
                                    let cid_sel = conn.id.clone();
                                    let cid_cls = conn.id.clone();
                                    let sel_ent = list_state_ent.clone();
                                    let cls_ent = list_state_ent.clone();

                                    div()
                                        .id(("conn-row", idx))
                                        .pb(px(8.0))
                                        .child(
                                            div()
                                                .id(("conn-card", idx))
                                                .px(px(14.0))
                                                .py(px(10.0))
                                                .rounded(px(12.0))
                                                .border_1()
                                                .border_color(p.border)
                                                .bg(p.card)
                                                .cursor_pointer()
                                                .hover(move |st| {
                                                    st.border_color(p.primary.opacity(0.5))
                                                })
                                                .on_click(move |_, _, cx| {
                                                    sel_ent.update(cx, |s, cx| {
                                                        s.connections_ui.selected_id =
                                                            Some(cid_sel.clone());
                                                        cx.notify();
                                                    });
                                                })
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
                                                                .gap(px(8.0))
                                                                .child(
                                                                    div()
                                                                        .text_xs()
                                                                        .font_semibold()
                                                                        .text_color(p.foreground)
                                                                        .overflow_hidden()
                                                                        .whitespace_nowrap()
                                                                        .child(host),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .px(px(6.0))
                                                                        .py(px(1.0))
                                                                        .rounded(px(4.0))
                                                                        .bg(p.muted)
                                                                        .text_size(px(10.0))
                                                                        .text_color(
                                                                            p.muted_foreground,
                                                                        )
                                                                        .child(
                                                                            conn.network
                                                                                .to_uppercase(),
                                                                        ),
                                                                ),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_size(px(11.0))
                                                                .text_color(p.muted_foreground)
                                                                .overflow_hidden()
                                                                .whitespace_nowrap()
                                                                .child(format!(
                                                                    "{} • {}",
                                                                    conn.rule, chain_str
                                                                )),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap(px(12.0))
                                                        .child(
                                                            div()
                                                                .text_size(px(11.0))
                                                                .text_color(p.muted_foreground)
                                                                .child(format!(
                                                                    "↑ {}  ↓ {}",
                                                                    format_bytes(conn.upload),
                                                                    format_bytes(conn.download)
                                                                )),
                                                        )
                                                        .child(
                                                            div()
                                                                .id(("conn-close", idx))
                                                                .p(px(5.0))
                                                                .rounded(px(6.0))
                                                                .hover(move |st| {
                                                                    st.bg(p
                                                                        .destructive
                                                                        .opacity(0.15))
                                                                })
                                                                .on_click(move |_, _, cx| {
                                                                    cx.stop_propagation();
                                                                    cls_ent.update(cx, |s, cx| {
                                                                        s.close_connection(
                                                                            cid_cls.clone(),
                                                                            cx,
                                                                        );
                                                                    });
                                                                })
                                                                .child(lucide_icon(
                                                                    "x",
                                                                    px(13.0),
                                                                    p.muted_foreground,
                                                                )),
                                                        ),
                                                ),
                                        )
                                })
                                .collect()
                        })
                        .size_full(),
                    )
                    .into_any_element()
            })
            // ConnectionDetailsDialog
            .when_some(selected_conn, |el, conn| {
                let close_ent = self.state.clone();
                let kv = |label: &str, val: String| {
                    div()
                        .flex()
                        .justify_between()
                        .gap(px(12.0))
                        .py(px(6.0))
                        .border_b_1()
                        .border_color(p.border)
                        .child(
                            div()
                                .text_xs()
                                .text_color(p.muted_foreground)
                                .child(label.to_string()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_medium()
                                .text_color(p.foreground)
                                .child(val),
                        )
                };
                el.child(
                    div()
                        .id("conn-details-backdrop")
                        .absolute()
                        .inset_0()
                        .bg(gpui::black().opacity(0.55))
                        .flex()
                        .items_center()
                        .justify_center()
                        .on_click(move |_, _, cx| {
                            close_ent.update(cx, |s, cx| {
                                s.connections_ui.selected_id = None;
                                cx.notify();
                            });
                        })
                        .child(
                            div()
                                .id("conn-details-card")
                                .w(px(480.0))
                                .p(px(20.0))
                                .rounded(px(16.0))
                                .bg(p.popover)
                                .border_1()
                                .border_color(p.border)
                                .shadow_lg()
                                .flex()
                                .flex_col()
                                .gap(px(8.0))
                                .on_click(|_, _, cx| cx.stop_propagation())
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .pb(px(6.0))
                                        .child(
                                            div()
                                                .text_base()
                                                .font_semibold()
                                                .text_color(p.foreground)
                                                .child(cx.t("connections", "details")),
                                        )
                                        .child(
                                            div()
                                                .id("conn-details-close")
                                                .p(px(4.0))
                                                .rounded(px(6.0))
                                                .cursor_pointer()
                                                .on_click({
                                                    let c = self.state.clone();
                                                    move |_, _, cx| {
                                                        c.update(cx, |s, cx| {
                                                            s.connections_ui.selected_id = None;
                                                            cx.notify();
                                                        });
                                                    }
                                                })
                                                .child(lucide_icon(
                                                    "x",
                                                    px(16.0),
                                                    p.muted_foreground,
                                                )),
                                        ),
                                )
                                .child(kv("ID", conn.id))
                                .child(kv("Host", conn.host))
                                .child(kv("Destination", conn.destination))
                                .child(kv("Network", conn.network))
                                .child(kv("Rule", conn.rule))
                                .child(kv("Chains", conn.chains.join(" → ")))
                                .child(kv("Upload", format_bytes(conn.upload)))
                                .child(kv("Download", format_bytes(conn.download))),
                        ),
                )
            })
    }
}
