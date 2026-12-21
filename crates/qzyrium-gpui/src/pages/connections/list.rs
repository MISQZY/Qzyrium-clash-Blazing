//! Connections page header, toolbar, Level-2 process hero, and virtualized content list orchestrator.

use super::ConnectionsPageView;
use super::list_rows::{render_flat_connection_row, render_process_group_row};
use super::traffic_value::{TrafficDirection, TrafficPulse, render_traffic_value};
use crate::components::form::{SelectConfig, mode_card, plain_select};
use crate::components::process_icon::process_icon;
use crate::components::toolbar::{
    search_toolbar, segmented_tabs, toolbar_btn, toolbar_checkbox_pill,
};
use crate::components::{
    BadgeTone, app_tooltip, badge_pill, card_frame, copy_with_feedback, empty_state, lucide_icon,
    page_heading, tour_target_probe,
};
use crate::i18n::ActiveI18n;
use crate::state::{ConnectionSortMode, QuickRuleTarget};
use crate::theme::QzyriumPalette;
use gpui::{
    Animation, AnimationExt as _, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder as _, px, uniform_list,
};
use gpui_component::StyledExt;
use gpui_component::scroll::ScrollableElement as _;
use qzyrium_core::ConnectionItem;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

pub(super) type ProcGroupSummary = (String, String, usize, u64, u64);

impl ConnectionsPageView {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_header(
        &self,
        p: &QzyriumPalette,
        tour_open: bool,
        group_by_process: bool,
        has_selected_process: bool,
        has_connections: bool,
        paused: bool,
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
                        row.child(
                            toolbar_btn(
                                &p,
                                "conn-back-to-procs",
                                Some("arrow-left"),
                                cx.t("connections", "backToProcesses"),
                            )
                            .text_color(p.foreground)
                            .on_click(move |_, _, cx| {
                                view_back.update(cx, |this, _| {
                                    this.clear_row_hover();
                                });
                                st_back.update(cx, |s, cx| {
                                    s.connections_ui.selected_process = None;
                                    cx.notify();
                                });
                            }),
                        )
                    })
                    .child(page_heading(title, &p))
                    .child(segmented_tabs(
                        &p,
                        [
                            mode_card(
                                &p,
                                "conn-view-proc",
                                Some("layers"),
                                group_proc_lbl,
                                group_by_process && !has_selected_process,
                                false,
                                move |_, _, cx| {
                                    st_mode_proc.update(cx, |s, cx| {
                                        s.connections_ui.selected_process = None;
                                        s.connections_ui.group_by_process = true;
                                        cx.notify();
                                    });
                                },
                            )
                            .into_any_element(),
                            mode_card(
                                &p,
                                "conn-view-all",
                                Some("list-filter"),
                                all_conns_lbl,
                                !group_by_process,
                                false,
                                move |_, _, cx| {
                                    st_mode_all.update(cx, |s, cx| {
                                        s.connections_ui.selected_process = None;
                                        s.connections_ui.group_by_process = false;
                                        cx.notify();
                                    });
                                },
                            )
                            .into_any_element(),
                        ],
                    ))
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
                    )
                    .when(paused, |row| {
                        row.child(badge_pill(
                            &p,
                            cx.t("connections", "paused"),
                            BadgeTone::Warning,
                            false,
                        ))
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
        let st_pause = self.state.clone();
        let st_proto = self.state.clone();
        let st_sort = self.state.clone();
        let proto_items = vec![
            ("all".to_string(), cx.t("connections", "all")),
            ("tcp".to_string(), "TCP".into()),
            ("udp".to_string(), "UDP".into()),
        ];
        let sort_items = vec![
            (
                ConnectionSortMode::Traffic,
                cx.t("connections", "sortByTraffic"),
            ),
            (ConnectionSortMode::Time, cx.t("connections", "sortByTime")),
            (
                ConnectionSortMode::Process,
                cx.t("connections", "sortByProcess"),
            ),
        ];

        search_toolbar(
            &p,
            &self.search_input,
            None,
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
                        .child(plain_select(
                            "conn-protocol",
                            proto,
                            proto_items,
                            SelectConfig {
                                min_width: Some(px(90.0)),
                                menu_min_w: px(90.0),
                                scrollable: false,
                                ..Default::default()
                            },
                            move |value, cx| {
                                st_proto.update(cx, |s, cx| {
                                    s.connections_ui.protocol_filter = value;
                                    cx.notify();
                                });
                            },
                        )),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .rounded(px(8.0))
                        .bg(p.card.opacity(0.92))
                        .child(plain_select(
                            "conn-sort",
                            sort_mode,
                            sort_items,
                            SelectConfig {
                                min_width: Some(px(130.0)),
                                menu_min_w: px(130.0),
                                scrollable: false,
                                ..Default::default()
                            },
                            move |mode, cx| {
                                st_sort.update(cx, |s, cx| {
                                    s.connections_ui.sort_mode = mode;
                                    cx.notify();
                                });
                            },
                        )),
                )
                .child(if paused {
                    let warn_hover = crate::theme::mix_hsla(p.warning, 0.22, p.card);
                    let warn_active = crate::theme::mix_hsla(p.warning, 0.30, p.card);
                    let warn_fg = p.warning;
                    div()
                        .id("conn-pause-btn")
                        .h(px(32.0))
                        .px(px(10.0))
                        .rounded(px(8.0))
                        .bg(crate::theme::mix_hsla(p.warning, 0.14, p.card))
                        .border_1()
                        .border_color(p.warning.opacity(0.45))
                        .flex()
                        .items_center()
                        .gap(px(7.0))
                        .flex_shrink_0()
                        .whitespace_nowrap()
                        .cursor_pointer()
                        .hover(move |st| st.bg(warn_hover).text_color(warn_fg))
                        .active(move |st| st.bg(warn_active).text_color(warn_fg))
                        .on_click(move |_, _, cx| {
                            st_pause.update(cx, |s, cx| {
                                s.connections_ui.paused = !s.connections_ui.paused;
                                cx.notify();
                            });
                        })
                        .child(crate::components::render_checkbox_visual(true, &p))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .font_medium()
                                .text_color(p.warning)
                                .child(pause_lbl),
                        )
                        .into_any_element()
                } else {
                    toolbar_checkbox_pill(
                        &p,
                        "conn-pause-btn",
                        false,
                        pause_lbl,
                        move |_, _, cx| {
                            st_pause.update(cx, |s, cx| {
                                s.connections_ui.paused = !s.connections_ui.paused;
                                cx.notify();
                            });
                        },
                    )
                    .into_any_element()
                }),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_process_hero(
        &self,
        p: &QzyriumPalette,
        proc_name: String,
        filtered_rc: &Rc<Vec<usize>>,
        all_items: &Arc<Vec<ConnectionItem>>,
        hero_key_prefix: &str,
        dl_pulse: Option<TrafficPulse>,
        ul_pulse: Option<TrafficPulse>,
        animate_pulse: bool,
        cx: &Context<Self>,
    ) -> gpui::AnyElement {
        let p = p.clone();
        let total_dl: u64 = filtered_rc.iter().map(|&i| all_items[i].download).sum();
        let total_ul: u64 = filtered_rc.iter().map(|&i| all_items[i].upload).sum();
        let mono = crate::theme::mono_font(cx);
        let path_str = filtered_rc
            .first()
            .map(|&i| all_items[i].process_path.clone())
            .unwrap_or_default();
        let st_close_proc = self.state.clone();
        let st_quick_proc = self.state.clone();
        let pname_close = proc_name.clone();
        let pname_qr = proc_name.clone();
        let ppath_qr = path_str.clone();

        let hero = card_frame(&p)
            .w_full()
            .overflow_hidden()
            .p(px(14.0))
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .child(
                        div()
                            .size(px(38.0))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(process_icon(&path_str, &proc_name, 28., p.muted_foreground)),
                    )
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
                                let path_copy = path_str.clone();
                                let st_copy_path = self.state.clone();
                                let hero_path_copied =
                                    self.state.read(cx).is_copied("conn:hero-path");
                                let p_hover = p.clone();
                                col.child(
                                    div()
                                        .flex()
                                        .min_w(px(0.0))
                                        .overflow_hidden()
                                        .child(
                                            div()
                                                .id("hero-proc-path")
                                                .group("hero-path")
                                                .max_w_full()
                                                .min_w(px(0.0))
                                                .overflow_hidden()
                                                .flex()
                                                .items_center()
                                                .gap(px(5.0))
                                                .cursor_pointer()
                                                .text_color(p.muted_foreground)
                                                .hover(move |st| st.text_color(p_hover.foreground))
                                                .tooltip(app_tooltip(path_tip))
                                                .on_click(move |_, _, cx| {
                                                    copy_with_feedback(
                                                        &st_copy_path,
                                                        "conn:hero-path",
                                                        path_copy.clone(),
                                                        cx.t("connections", "copied"),
                                                        cx,
                                                    );
                                                })
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w(px(0.0))
                                                        .truncate()
                                                        .text_size(px(11.0))
                                                        .font_family(mono.clone())
                                                        .child(path_str),
                                                )
                                                .child(
                                                    div()
                                                        .flex_shrink_0()
                                                        .when(hero_path_copied, |ic| {
                                                            ic.opacity(1.0)
                                                        })
                                                        .when(!hero_path_copied, |ic| {
                                                            ic.opacity(0.0).group_hover(
                                                                "hero-path",
                                                                |st| st.opacity(0.8),
                                                            )
                                                        })
                                                        .child(lucide_icon(
                                                            if hero_path_copied {
                                                                "check"
                                                            } else {
                                                                "copy"
                                                            },
                                                            px(11.0),
                                                            if hero_path_copied {
                                                                p.success
                                                            } else {
                                                                p.muted_foreground
                                                            },
                                                        )),
                                                ),
                                        ),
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
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .whitespace_nowrap()
                            .child(render_traffic_value(
                                &p,
                                &format!("{hero_key_prefix}:dl"),
                                total_dl,
                                TrafficDirection::Download,
                                dl_pulse,
                                true,
                                px(12.0),
                                false,
                                animate_pulse,
                                cx.locale(),
                                mono.clone(),
                            ))
                            .child(render_traffic_value(
                                &p,
                                &format!("{hero_key_prefix}:ul"),
                                total_ul,
                                TrafficDirection::Upload,
                                ul_pulse,
                                true,
                                px(12.0),
                                false,
                                animate_pulse,
                                cx.locale(),
                                mono,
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
        let hero_el = if crate::components::reduced_motion() {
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
        };
        div()
            .w_full()
            .pr(px(crate::components::SCROLLBAR_GUTTER))
            .child(hero_el)
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_content_list(
        &self,
        p: &QzyriumPalette,
        query: &str,
        group_by_process: bool,
        no_selected_process: bool,
        paused: bool,
        filtered_count: usize,
        proc_count: usize,
        proc_groups_rc: Rc<Vec<ProcGroupSummary>>,
        filtered_rc: Rc<Vec<usize>>,
        all_items: Arc<Vec<ConnectionItem>>,
        emoji_paths: Arc<HashMap<String, PathBuf>>,
        active_pulses: Rc<HashMap<String, TrafficPulse>>,
        animate_pulse: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let p = p.clone();
        let st_proc_list = self.state.clone();
        let st_flat_list = self.state.clone();
        let view_proc = cx.entity().clone();
        let view_flat = cx.entity().clone();
        let hovered_proc = self.hovered_row.clone();
        let hovered_flat = self.hovered_row.clone();
        let pulses_proc = active_pulses.clone();
        let pulses_flat = active_pulses;
        let p_proc = p.clone();
        let p_flat = p.clone();

        div()
            .flex_1()
            .min_h(px(0.0))
            .flex()
            .flex_col()
            .when(paused, |el| {
                el.rounded(px(12.0))
                    .border_1()
                    .border_color(p.warning.opacity(0.35))
                    .p(px(4.0))
            })
            .when(filtered_count == 0, |col| {
                col.child(
                    card_frame(&p)
                        .flex_1()
                        .min_h(px(160.0))
                        .child(empty_state(
                            &p,
                            "tabler/plug-connected",
                            true,
                            if query.is_empty() {
                                cx.t("connections", "noActiveConnections")
                            } else {
                                cx.t("connections", "noConnectionsMatchYourSearch")
                            },
                            None,
                            None,
                        )),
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
                                    let dl_pulse = pulses_proc
                                        .get(&format!("proc:{proc_name}:dl"))
                                        .copied();
                                    let ul_pulse = pulses_proc
                                        .get(&format!("proc:{proc_name}:ul"))
                                        .copied();
                                    rows.push(render_process_group_row(
                                        idx,
                                        proc_name,
                                        proc_path,
                                        *count,
                                        *dl,
                                        *ul,
                                        &p_proc,
                                        &st_proc_list,
                                        &view_proc,
                                        hovered_proc.as_deref(),
                                        dl_pulse,
                                        ul_pulse,
                                        animate_pulse,
                                        cx,
                                    ));
                                }
                                rows
                            })
                            .track_scroll(&self.proc_scroll)
                            .size_full()
                            .pr(px(crate::components::SCROLLBAR_GUTTER)),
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
                                let mut rows = Vec::with_capacity(range.len());
                                for idx in range {
                                    let Some(conn) =
                                        filtered_rc.get(idx).and_then(|&i| all_items.get(i))
                                    else {
                                        continue;
                                    };
                                    let dl_pulse = pulses_flat
                                        .get(&format!("conn:{}:dl", conn.id))
                                        .copied();
                                    let ul_pulse = pulses_flat
                                        .get(&format!("conn:{}:ul", conn.id))
                                        .copied();
                                    rows.push(render_flat_connection_row(
                                        idx,
                                        conn,
                                        &p_flat,
                                        &st_flat_list,
                                        &view_flat,
                                        hovered_flat.as_deref(),
                                        &emoji_paths,
                                        dl_pulse,
                                        ul_pulse,
                                        animate_pulse,
                                        !no_selected_process,
                                        cx,
                                    ));
                                }
                                rows
                            })
                            .track_scroll(&self.flat_scroll)
                            .size_full()
                            .pr(px(crate::components::SCROLLBAR_GUTTER)),
                        )
                        .vertical_scrollbar(&self.flat_scroll),
                )
            })
    }
}
