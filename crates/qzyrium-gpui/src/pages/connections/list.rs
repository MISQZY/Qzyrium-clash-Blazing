//! Connections page header, toolbar, Level-2 process hero, virtualized lists, and row actions.

use super::ConnectionsPageView;
use crate::components::process_icon::process_icon;
use crate::components::{
    app_tooltip, lucide_icon, page_heading, render_emoji_text, render_switch_visual,
    tour_target_probe,
};
use crate::format::{format_bytes_locale, format_elapsed_since_rfc3339_locale};
use crate::i18n::ActiveI18n;
use crate::state::{ConnectionSortMode, QuickRuleTarget, ToastKind};
use crate::theme::QzyriumPalette;
use gpui::{
    Animation, AnimationExt as _, Context, InteractiveElement, IntoElement, ParentElement,
    SharedString, SpringAnimation, SpringConfig, StatefulInteractiveElement, Styled, div,
    prelude::FluentBuilder as _, px, svg, uniform_list,
};
use gpui_component::StyledExt;
use gpui_component::button::Button;
use gpui_component::input::Input;
use gpui_component::menu::{DropdownMenu, PopupMenuItem};
use gpui_component::scroll::ScrollableElement as _;
use qzyrium_core::ConnectionItem;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

fn wrap_row_actions_spring(
    row_key: &str,
    is_hovered: bool,
    inner: gpui::Div,
) -> gpui::AnyElement {
    const ACTIONS_W: f32 = 52.0;
    const ACTIONS_ML: f32 = 8.0;
    let base = div()
        .flex_shrink_0()
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_start();
    if crate::components::reduced_motion() {
        return if is_hovered {
            base.w(px(ACTIONS_W))
                .ml(px(ACTIONS_ML))
                .child(inner.w(px(ACTIONS_W)).flex_shrink_0())
                .into_any_element()
        } else {
            base.w(px(0.0)).into_any_element()
        };
    }
    let target = if is_hovered { 1.0_f32 } else { 0.0_f32 };
    // Critically damped spring (~180ms settle, zero bounce, velocity-preserving on mid-flight hover changes).
    let spring = SpringAnimation::new(SpringConfig::new(500.0, 45.0, 1.0))
        .to(target)
        .with_epsilon(0.004);
    base.with_spring(
        SharedString::from(format!("conn-act-spring-{row_key}")),
        spring,
        move |el, value| {
            let t = value.clamp(0.0, 1.0);
            if t <= 0.002 {
                el.w(px(0.0)).ml(px(0.0)).opacity(0.0)
            } else {
                el.w(px(ACTIONS_W * t))
                    .ml(px(ACTIONS_ML * t))
                    .opacity(t)
                    .child(inner.w(px(ACTIONS_W)).flex_shrink_0())
            }
        },
    )
    .into_any_element()
}

impl ConnectionsPageView {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_header(
        &self,
        p: &QzyriumPalette,
        tour_open: bool,
        group_by_process: bool,
        has_selected_process: bool,
        has_connections: bool,
        proc_count: usize,
        filtered_count: usize,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let p = p.clone();
        let title = cx.t("connections", "connections");
        let close_all_lbl = cx.t("connections", "closeAll");
        let group_proc_lbl = cx.t("connections", "groupByProcess");
        let all_conns_lbl = cx.t("connections", "allConnections");

        let st_close_all = self.state.clone();
        let st_mode_proc = self.state.clone();
        let st_mode_all = self.state.clone();
        let st_back = self.state.clone();
        let view_back = cx.entity().clone();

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
                    .when(has_selected_process, |row| {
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
                                    view_back.update(cx, |this, _| {
                                        this.clear_row_hover();
                                    });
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
                                let proc_active = group_by_process && !has_selected_process;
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
                                    .child(lucide_icon(
                                        "layers",
                                        px(12.0),
                                        if proc_active {
                                            p.foreground
                                        } else {
                                            p.muted_foreground
                                        },
                                    ))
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
                                    .child(lucide_icon(
                                        "list-filter",
                                        px(12.0),
                                        if all_active {
                                            p.foreground
                                        } else {
                                            p.muted_foreground
                                        },
                                    ))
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
                            .child(if group_by_process && !has_selected_process {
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
            )
    }

    pub(super) fn render_toolbar(
        &self,
        p: &QzyriumPalette,
        proto: String,
        sort_mode: ConnectionSortMode,
        paused: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let p = p.clone();
        let pause_lbl = cx.t("connections", "pause");
        let sort_lbl = match sort_mode {
            ConnectionSortMode::Traffic => cx.t("connections", "sortByTraffic"),
            ConnectionSortMode::Time => cx.t("connections", "sortByTime"),
            ConnectionSortMode::Process => cx.t("connections", "sortByProcess"),
        };
        let st_pause = self.state.clone();
        let st_proto = self.state.clone();
        let st_sort = self.state.clone();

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
                                    .min_w(px(90.))
                                    .h(px(32.))
                                    .text_xs()
                                    .outline()
                                    .dropdown_caret(true)
                                    .label(match proto.as_str() {
                                        "tcp" => "TCP".to_string(),
                                        "udp" => "UDP".to_string(),
                                        _ => cx.t("connections", "all"),
                                    })
                                    .dropdown_menu(move |mut menu, _, cx| {
                                        menu = menu.min_w(px(90.));
                                        for (value, label) in [
                                            ("all", cx.t("connections", "all")),
                                            ("tcp", "TCP".into()),
                                            ("udp", "UDP".into()),
                                        ] {
                                            let state = st_proto.clone();
                                            menu = menu.item(
                                                PopupMenuItem::new(label)
                                                    .checked(proto == value)
                                                    .on_click(move |_, _, cx| {
                                                        state.update(cx, |s, cx| {
                                                            s.connections_ui.protocol_filter =
                                                                value.to_owned();
                                                            cx.notify();
                                                        })
                                                    }),
                                            );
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
                                    .min_w(px(130.))
                                    .h(px(32.))
                                    .text_xs()
                                    .outline()
                                    .dropdown_caret(true)
                                    .label(sort_lbl)
                                    .dropdown_menu(move |mut menu, _, cx| {
                                        menu = menu.min_w(px(130.));
                                        for (mode, key) in [
                                            (ConnectionSortMode::Traffic, "sortByTraffic"),
                                            (ConnectionSortMode::Time, "sortByTime"),
                                            (ConnectionSortMode::Process, "sortByProcess"),
                                        ] {
                                            let state = st_sort.clone();
                                            menu = menu.item(
                                                PopupMenuItem::new(cx.t("connections", key))
                                                    .checked(sort_mode == mode)
                                                    .on_click(move |_, _, cx| {
                                                        state.update(cx, |s, cx| {
                                                            s.connections_ui.sort_mode = mode;
                                                            cx.notify();
                                                        })
                                                    }),
                                            );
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
            )
    }

    pub(super) fn render_process_hero(
        &self,
        p: &QzyriumPalette,
        proc_name: String,
        filtered_rc: &Rc<Vec<usize>>,
        all_items: &Arc<Vec<ConnectionItem>>,
        cx: &Context<Self>,
    ) -> gpui::AnyElement {
        let p = p.clone();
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
                                st.bg(crate::theme::mix_hsla(p.destructive, 0.30, p.card))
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
            hero.into_any_element()
        } else {
            hero.relative()
                .with_animation(
                    "connection-process-enter",
                    Animation::new(std::time::Duration::from_millis(140))
                        .with_easing(crate::components::ease_ui),
                    |card, t| card.top(px(4.0 * (1.0 - t))).opacity(0.45 + 0.55 * t),
                )
                .into_any_element()
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_content_list(
        &self,
        p: &QzyriumPalette,
        query: &str,
        group_by_process: bool,
        no_selected_process: bool,
        filtered_count: usize,
        proc_count: usize,
        proc_groups_rc: Rc<Vec<(String, String, usize, u64, u64)>>,
        filtered_rc: Rc<Vec<usize>>,
        all_items: Arc<Vec<ConnectionItem>>,
        emoji_rc: Rc<HashMap<String, PathBuf>>,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let p = p.clone();
        let st_proc_list = self.state.clone();
        let st_flat_list = self.state.clone();
        let view_proc = cx.entity().clone();
        let view_flat = cx.entity().clone();
        let hovered_proc = self.hovered_row.clone();
        let hovered_flat = self.hovered_row.clone();
        let p_proc = p.clone();
        let p_flat = p.clone();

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
            .when(filtered_count > 0 && group_by_process && no_selected_process, |col| {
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
                                    let is_hovered =
                                        hovered_proc.as_deref() == Some(row_key.as_str());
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
                                                            this.set_row_hover(
                                                                key_h.clone(),
                                                                *hovered,
                                                                cx,
                                                            );
                                                        });
                                                    })
                                                    .on_click(move |_, _, cx| {
                                                        view_open.update(cx, |this, _| {
                                                            this.clear_row_hover();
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
                                                            .child(process_icon(
                                                                proc_path,
                                                                proc_name,
                                                                28.,
                                                                p_c.muted_foreground,
                                                            ))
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
                                                                                        proc_name
                                                                                            .clone(),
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
                                                                                    .child(
                                                                                        sess_lbl,
                                                                                    ),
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
                                                                                        proc_path
                                                                                            .clone(),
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
                                                                                    *dl,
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
                                                                                    *ul,
                                                                                    cx.locale()
                                                                                )
                                                                            )),
                                                                    ),
                                                            )
                                                            .child({
                                                                let actions = div()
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
                                                                                let hover_bg = p_h2
                                                                                    .primary
                                                                                    .opacity(0.20);
                                                                                move |st| {
                                                                                    st.bg(hover_bg)
                                                                                }
                                                                            })
                                                                            .on_click(
                                                                                move |_, _, cx| {
                                                                                    cx.stop_propagation();
                                                                                    st_qr.update(
                                                                                        cx,
                                                                                        |s, cx| {
                                                                                            s.connections_ui
                                                                                                .quick_rule_target =
                                                                                                Some(QuickRuleTarget {
                                                                                                    host: String::new(),
                                                                                                    process: p_qr.clone(),
                                                                                                    process_path: pp_qr.clone(),
                                                                                                    dest_ip: String::new(),
                                                                                                });
                                                                                            cx.notify();
                                                                                        },
                                                                                    );
                                                                                },
                                                                            )
                                                                            .child(
                                                                                svg()
                                                                                    .path(
                                                                                        "icons/circle-plus.svg",
                                                                                    )
                                                                                    .size(px(14.0))
                                                                                    .flex_shrink_0()
                                                                                    .text_color(
                                                                                        p_c.muted_foreground,
                                                                                    )
                                                                                    .group_hover(
                                                                                        "proc-qr-btn",
                                                                                        move |st| {
                                                                                            st.text_color(p_h2.primary)
                                                                                        },
                                                                                    ),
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
                                                                                let hover_bg = p_h3
                                                                                    .destructive
                                                                                    .opacity(0.20);
                                                                                move |st| {
                                                                                    st.bg(hover_bg)
                                                                                }
                                                                            })
                                                                            .on_click(
                                                                                move |_, _, cx| {
                                                                                    cx.stop_propagation();
                                                                                    st_cl.update(
                                                                                        cx,
                                                                                        |s, cx| {
                                                                                            s.close_process_connections(
                                                                                                p_cl.clone(),
                                                                                                cx,
                                                                                            );
                                                                                        },
                                                                                    );
                                                                                },
                                                                            )
                                                                            .child(
                                                                                svg()
                                                                                    .path(
                                                                                        "icons/x.svg",
                                                                                    )
                                                                                    .size(px(14.0))
                                                                                    .flex_shrink_0()
                                                                                    .text_color(
                                                                                        p_c.muted_foreground,
                                                                                    )
                                                                                    .group_hover(
                                                                                        "proc-close-btn",
                                                                                        move |st| {
                                                                                            st.text_color(p_h3.destructive)
                                                                                        },
                                                                                    ),
                                                                            ),
                                                                    );
                                                                wrap_row_actions_spring(
                                                                    &row_key, is_hovered, actions,
                                                                )
                                                            })
                                                            .child(
                                                                div()
                                                                    .ml(px(8.0))
                                                                    .flex_shrink_0()
                                                                    .flex()
                                                                    .items_center()
                                                                    .child(lucide_icon(
                                                                        "chevron-right",
                                                                        px(14.0),
                                                                        p_c.muted_foreground,
                                                                    )),
                                                            ),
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
            })
            // Flat / Drilldown Virtualized Connection Cards
            .when(filtered_count > 0 && (!group_by_process || !no_selected_process), |col| {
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
                                    let Some(conn) =
                                        filtered_rc.get(idx).map(|&i| &all_items[i])
                                    else {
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
                                    let elapsed = format_elapsed_since_rfc3339_locale(
                                        &conn.start,
                                        cx.locale(),
                                    );

                                    let cid_det = conn.id.clone();
                                    let cid_close = conn.id.clone();
                                    let host_copy = host_disp.clone();
                                    let qt = QuickRuleTarget {
                                        host: if !conn.host.is_empty() {
                                            conn.host.clone()
                                        } else {
                                            conn.sniff_host.clone()
                                        },
                                        process: conn.process.clone(),
                                        process_path: conn.process_path.clone(),
                                        dest_ip: conn.destination_ip.clone(),
                                    };
                                    let st_det = st_flat_list.clone();
                                    let st_copy = st_flat_list.clone();
                                    let st_qr = st_flat_list.clone();
                                    let st_close = st_flat_list.clone();
                                    let row_key = format!("conn:{}", conn.id);
                                    let is_hovered =
                                        hovered_flat.as_deref() == Some(row_key.as_str());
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
                                                            this.set_row_hover(
                                                                key_h.clone(),
                                                                *hovered,
                                                                cx,
                                                            );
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
                                                    .child(process_icon(
                                                        &conn.process_path,
                                                        conn.display_process(),
                                                        22.,
                                                        p_c.muted_foreground,
                                                    ))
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
                                                                            .font_family("Consolas")
                                                                            .font_semibold()
                                                                            .text_color(net_color)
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
                                                                            .font_family("Consolas")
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
                                                                                    let copied_lbl = cx.t(
                                                                                        "connections",
                                                                                        "copied",
                                                                                    );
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
                                                                            .child(
                                                                                crate::components::flag_text(
                                                                                    &host_disp,
                                                                                ),
                                                                            ),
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
                                                                                    .child(format!(
                                                                                        "· {}",
                                                                                        elapsed
                                                                                    )),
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
                                                            .child({
                                                                let actions = div()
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
                                                                                let hover_bg = p_h2
                                                                                    .primary
                                                                                    .opacity(0.20);
                                                                                move |st| {
                                                                                    st.bg(hover_bg)
                                                                                }
                                                                            })
                                                                            .on_click(
                                                                                move |_, _, cx| {
                                                                                    cx.stop_propagation();
                                                                                    st_qr.update(
                                                                                        cx,
                                                                                        |s, cx| {
                                                                                            s.connections_ui
                                                                                                .quick_rule_target =
                                                                                                Some(qt.clone());
                                                                                            cx.notify();
                                                                                        },
                                                                                    );
                                                                                },
                                                                            )
                                                                            .child(
                                                                                svg()
                                                                                    .path(
                                                                                        "icons/circle-plus.svg",
                                                                                    )
                                                                                    .size(px(14.0))
                                                                                    .flex_shrink_0()
                                                                                    .text_color(
                                                                                        p_c.muted_foreground,
                                                                                    )
                                                                                    .group_hover(
                                                                                        "conn-qr-btn",
                                                                                        move |st| {
                                                                                            st.text_color(p_h2.primary)
                                                                                        },
                                                                                    ),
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
                                                                                let hover_bg = p_h3
                                                                                    .destructive
                                                                                    .opacity(0.20);
                                                                                move |st| {
                                                                                    st.bg(hover_bg)
                                                                                }
                                                                            })
                                                                            .on_click(
                                                                                move |_, _, cx| {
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
                                                                                },
                                                                            )
                                                                            .child(
                                                                                svg()
                                                                                    .path(
                                                                                        "icons/x.svg",
                                                                                    )
                                                                                    .size(px(14.0))
                                                                                    .flex_shrink_0()
                                                                                    .text_color(
                                                                                        p_c.muted_foreground,
                                                                                    )
                                                                                    .group_hover(
                                                                                        "conn-close-btn",
                                                                                        move |st| {
                                                                                            st.text_color(p_h3.destructive)
                                                                                        },
                                                                                    ),
                                                                            ),
                                                                    );
                                                                wrap_row_actions_spring(
                                                                    &row_key, is_hovered, actions,
                                                                )
                                                            })
                                                            .child(
                                                                div()
                                                                    .ml(px(8.0))
                                                                    .flex_shrink_0()
                                                                    .flex()
                                                                    .items_center()
                                                                    .child(lucide_icon(
                                                                        "chevron-right",
                                                                        px(14.0),
                                                                        p_c.muted_foreground,
                                                                    )),
                                                            ),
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
            })
    }
}
