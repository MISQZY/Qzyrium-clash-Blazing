//! ProxiesPageView, ProxyGroupCard, DelayBadge, ProvidersDialog, and ServiceCheckDialog.

use crate::components::lucide_icon;
use crate::i18n::ActiveI18n;
use crate::state::{AppState, CoreState, ProxySortMode};
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    App, AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt;
use gpui_component::input::{Input, InputState};

pub struct ProxiesPageView {
    pub state: Entity<AppState>,
    pub search_input: Entity<InputState>,
}

impl ProxiesPageView {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search proxy nodes..."));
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
        let ui = &s.proxies_ui;
        let sort_mode = ui.sort_mode;
        let only_available = ui.only_available;
        let providers_open = ui.providers_open;
        let providers_list = ui.providers_list.clone();
        let updating_providers = ui.updating_providers.clone();
        let service_check_node = ui.service_check_node.clone();
        let service_check_running = ui.service_check_running;
        let service_check_results = ui.service_check_results.clone();

        let groups: Vec<_> = ui
            .groups
            .iter()
            .filter(|g| g.name != "DIRECT" && g.name != "REJECT")
            .cloned()
            .collect();

        let refresh_entity = self.state.clone();
        let sort_entity = self.state.clone();
        let avail_entity = self.state.clone();
        let providers_entity = self.state.clone();
        let expand_all_entity = self.state.clone();

        let sort_label = match sort_mode {
            ProxySortMode::Default => cx.t("proxies", "sortDefault"),
            ProxySortMode::Latency => cx.t("proxies", "sortLatency"),
            ProxySortMode::Name => cx.t("proxies", "sortName"),
        };

        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(16.0))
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
                            .text_xl()
                            .font_semibold()
                            .text_color(p.foreground)
                            .child(cx.t("common", "proxies")),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("proxies-providers-btn")
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .px(px(12.0))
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
                                        providers_entity.update(cx, |s, cx| {
                                            s.proxies_ui.providers_open = true;
                                            s.fetch_providers(cx);
                                            cx.notify();
                                        });
                                    })
                                    .child(lucide_icon("server", px(14.0), p.muted_foreground))
                                    .child(cx.t("proxies", "providers")),
                            )
                            .child(
                                div()
                                    .id("proxies-expand-all")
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
                                        expand_all_entity.update(cx, |s, cx| {
                                            if s.proxies_ui.expanded_groups.len()
                                                >= s.proxies_ui.groups.len()
                                            {
                                                s.proxies_ui.expanded_groups.clear();
                                            } else {
                                                for g in &s.proxies_ui.groups {
                                                    s.proxies_ui.expanded_groups.insert(g.name.clone());
                                                }
                                            }
                                            cx.notify();
                                        });
                                    })
                                    .child(lucide_icon("chevrons-up-down", px(14.0), p.muted_foreground)),
                            )
                            .child(
                                div()
                                    .id("proxies-refresh-btn")
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .px(px(12.0))
                                    .py(px(6.0))
                                    .rounded(px(8.0))
                                    .bg(p.primary)
                                    .text_xs()
                                    .font_medium()
                                    .text_color(p.primary_foreground)
                                    .cursor_pointer()
                                    .hover(move |st| st.bg(p.primary.opacity(0.9)))
                                    .on_click(move |_, _, cx| {
                                        refresh_entity.update(cx, |s, cx| s.fetch_proxies(cx));
                                    })
                                    .child(lucide_icon("refresh-cw", px(14.0), p.primary_foreground))
                                    .child(cx.t("proxies", "refresh")),
                            ),
                    ),
            )
            // Toolbar: Search + Sort + Available filter
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(div().w(px(260.0)).child(Input::new(&self.search_input)))
                    .child(
                        div()
                            .id("proxies-sort-btn")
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
                                sort_entity.update(cx, |s, cx| {
                                    s.proxies_ui.sort_mode = s.proxies_ui.sort_mode.next();
                                    cx.notify();
                                });
                            })
                            .child(lucide_icon("arrow-up-down", px(13.0), p.muted_foreground))
                            .child(sort_label),
                    )
                    .child(
                        div()
                            .id("proxies-avail-btn")
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .px(px(10.0))
                            .py(px(6.0))
                            .rounded(px(8.0))
                            .border_1()
                            .border_color(if only_available { p.primary } else { p.border })
                            .bg(if only_available {
                                p.primary.opacity(0.12)
                            } else {
                                p.card
                            })
                            .text_xs()
                            .text_color(if only_available {
                                p.primary
                            } else {
                                p.foreground
                            })
                            .cursor_pointer()
                            .on_click(move |_, _, cx| {
                                avail_entity.update(cx, |s, cx| {
                                    s.proxies_ui.only_available = !s.proxies_ui.only_available;
                                    cx.notify();
                                });
                            })
                            .child(lucide_icon(
                                "circle-check",
                                px(13.0),
                                if only_available {
                                    p.primary
                                } else {
                                    p.muted_foreground
                                },
                            ))
                            .child(cx.t("proxies", "onlyAvailable")),
                    ),
            )
            // Groups list
            .child(if !running {
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(8.0))
                    .text_sm()
                    .text_color(p.muted_foreground)
                    .child(lucide_icon("globe", px(32.0), p.muted_foreground.opacity(0.5)))
                    .child(cx.t("common", "providersRequireCore"))
                    .into_any_element()
            } else if groups.is_empty() {
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_sm()
                    .text_color(p.muted_foreground)
                    .child(cx.t("proxies", "noProxies"))
                    .into_any_element()
            } else {
                div()
                    .id("proxies-scroll")
                    .flex_1()
                    .min_h(px(0.0))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .pb(px(16.0))
                    .children(groups.into_iter().enumerate().map(|(g_idx, group)| {
                        let expanded = ui.expanded_groups.contains(&group.name);
                        let testing_group = ui.testing_groups.contains(&group.name);
                        let g_name_toggle = group.name.clone();
                        let g_name_test = group.name.clone();
                        let toggle_ent = self.state.clone();
                        let test_ent = self.state.clone();

                        let mut members: Vec<String> = group
                            .all
                            .iter()
                            .filter(|m| query.is_empty() || m.to_lowercase().contains(&query))
                            .filter(|m| {
                                if !only_available {
                                    return true;
                                }
                                ui.delays.get(*m).copied().unwrap_or(1) > 0
                            })
                            .cloned()
                            .collect();

                        match sort_mode {
                            ProxySortMode::Default => {}
                            ProxySortMode::Name => members.sort(),
                            ProxySortMode::Latency => {
                                members.sort_by_key(|m| match ui.delays.get(m).copied() {
                                    Some(d) if d > 0 => d,
                                    _ => i64::MAX,
                                });
                            }
                        }

                        let count_str = format!("{}", members.len());

                        div()
                            .id(("proxy-group", g_idx))
                            .rounded(px(14.0))
                            .border_1()
                            .border_color(p.border)
                            .bg(p.card)
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .id(("proxy-group-hdr", g_idx))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .px(px(16.0))
                                    .py(px(12.0))
                                    .cursor_pointer()
                                    .on_click(move |_, _, cx| {
                                        toggle_ent.update(cx, |s, cx| {
                                            if s.proxies_ui.expanded_groups.contains(&g_name_toggle)
                                            {
                                                s.proxies_ui.expanded_groups.remove(&g_name_toggle);
                                            } else {
                                                s.proxies_ui
                                                    .expanded_groups
                                                    .insert(g_name_toggle.clone());
                                            }
                                            cx.notify();
                                        });
                                    })
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(10.0))
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_semibold()
                                                    .text_color(p.foreground)
                                                    .child(group.name.clone()),
                                            )
                                            .child(
                                                div()
                                                    .px(px(8.0))
                                                    .py(px(2.0))
                                                    .rounded(px(6.0))
                                                    .bg(p.muted)
                                                    .text_size(px(11.0))
                                                    .text_color(p.muted_foreground)
                                                    .child(group.group_type.clone()),
                                            )
                                            .child(
                                                div()
                                                    .px(px(8.0))
                                                    .py(px(2.0))
                                                    .rounded(px(6.0))
                                                    .bg(p.primary.opacity(0.12))
                                                    .text_size(px(11.0))
                                                    .font_medium()
                                                    .text_color(p.primary)
                                                    .child(group.now.clone()),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(10.0))
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(p.muted_foreground)
                                                    .child(count_str),
                                            )
                                            .child(
                                                div()
                                                    .id(("proxy-group-test", g_idx))
                                                    .p(px(6.0))
                                                    .rounded(px(6.0))
                                                    .hover(move |st| st.bg(p.muted))
                                                    .on_click(move |_, _, cx| {
                                                        cx.stop_propagation();
                                                        test_ent.update(cx, |s, cx| {
                                                            s.test_proxy_group(
                                                                g_name_test.clone(),
                                                                cx,
                                                            );
                                                        });
                                                    })
                                                    .child(lucide_icon(
                                                        if testing_group {
                                                            "loader-circle"
                                                        } else {
                                                            "zap"
                                                        },
                                                        px(14.0),
                                                        p.primary,
                                                    )),
                                            )
                                            .child(lucide_icon(
                                                if expanded {
                                                    "chevron-up"
                                                } else {
                                                    "chevron-down"
                                                },
                                                px(16.0),
                                                p.muted_foreground,
                                            )),
                                    ),
                            )
                            .when(expanded, |card| {
                                card.child(
                                    div()
                                        .border_t_1()
                                        .border_color(p.border)
                                        .p(px(12.0))
                                        .flex()
                                        .flex_wrap()
                                        .gap(px(8.0))
                                        .children(members.into_iter().enumerate().map(|(n_idx, m)| {
                                            let is_selected = group.now == m;
                                            let node_type = ui
                                                .nodes
                                                .get(&m)
                                                .map(|n| n.node_type.clone())
                                                .unwrap_or_else(|| "Proxy".into());
                                            let delay = ui.delays.get(&m).copied();
                                            let is_testing = ui.testing_nodes.contains(&m);

                                            let sel_ent = self.state.clone();
                                            let ping_ent = self.state.clone();
                                            let check_ent = self.state.clone();
                                            let g_name_sel = group.name.clone();
                                            let m_sel = m.clone();
                                            let m_ping = m.clone();
                                            let m_check = m.clone();

                                            div()
                                                .id(("proxy-node", g_idx * 10000 + n_idx))
                                                .w(px(220.0))
                                                .p(px(10.0))
                                                .rounded(px(10.0))
                                                .border_1()
                                                .border_color(if is_selected {
                                                    p.primary
                                                } else {
                                                    p.border
                                                })
                                                .bg(if is_selected {
                                                    p.primary.opacity(0.10)
                                                } else {
                                                    p.background
                                                })
                                                .cursor_pointer()
                                                .hover(move |st| {
                                                    st.border_color(p.primary.opacity(0.6))
                                                })
                                                .on_click(move |_, _, cx| {
                                                    sel_ent.update(cx, |s, cx| {
                                                        s.select_proxy_node(
                                                            g_name_sel.clone(),
                                                            m_sel.clone(),
                                                            cx,
                                                        );
                                                    });
                                                })
                                                .flex()
                                                .flex_col()
                                                .gap(px(6.0))
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_medium()
                                                        .text_color(if is_selected {
                                                            p.primary
                                                        } else {
                                                            p.foreground
                                                        })
                                                        .overflow_hidden()
                                                        .whitespace_nowrap()
                                                        .child(m),
                                                )
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .justify_between()
                                                        .gap(px(6.0))
                                                        .child(
                                                            div()
                                                                .text_size(px(10.0))
                                                                .text_color(p.muted_foreground)
                                                                .child(node_type),
                                                        )
                                                        .child(
                                                            div()
                                                                .flex()
                                                                .items_center()
                                                                .gap(px(6.0))
                                                                .child(
                                                                    div()
                                                                        .id((
                                                                            "node-svc",
                                                                            g_idx * 10000 + n_idx,
                                                                        ))
                                                                        .p(px(2.0))
                                                                        .rounded(px(4.0))
                                                                        .hover(move |st| {
                                                                            st.bg(p.muted)
                                                                        })
                                                                        .on_click(move |_, _, cx| {
                                                                            cx.stop_propagation();
                                                                            check_ent.update(
                                                                                cx,
                                                                                |s, cx| {
                                                                                    s.run_service_check(
                                                                                        m_check.clone(),
                                                                                        cx,
                                                                                    );
                                                                                },
                                                                            );
                                                                        })
                                                                        .child(lucide_icon(
                                                                            "shield-check",
                                                                            px(12.0),
                                                                            p.muted_foreground,
                                                                        )),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .id((
                                                                            "node-ping",
                                                                            g_idx * 10000 + n_idx,
                                                                        ))
                                                                        .px(px(4.0))
                                                                        .py(px(1.0))
                                                                        .rounded(px(4.0))
                                                                        .hover(move |st| {
                                                                            st.bg(p.muted)
                                                                        })
                                                                        .on_click(move |_, _, cx| {
                                                                            cx.stop_propagation();
                                                                            ping_ent.update(
                                                                                cx,
                                                                                |s, cx| {
                                                                                    s.test_proxy_node(
                                                                                        m_ping.clone(),
                                                                                        cx,
                                                                                    );
                                                                                },
                                                                            );
                                                                        })
                                                                        .child(render_delay_badge(
                                                                            delay, is_testing, cx,
                                                                        )),
                                                                ),
                                                        ),
                                                )
                                        })),
                                )
                            })
                    }))
                    .into_any_element()
            })
            // ProvidersDialog
            .when(providers_open, |el| {
                let close_ent = self.state.clone();
                el.child(
                    div()
                        .id("providers-modal-backdrop")
                        .absolute()
                        .inset_0()
                        .bg(gpui::black().opacity(0.55))
                        .flex()
                        .items_center()
                        .justify_center()
                        .on_click(move |_, _, cx| {
                            close_ent.update(cx, |s, cx| {
                                s.proxies_ui.providers_open = false;
                                cx.notify();
                            });
                        })
                        .child(
                            div()
                                .id("providers-modal-card")
                                .w(px(540.0))
                                .max_h(px(560.0))
                                .p(px(20.0))
                                .rounded(px(16.0))
                                .bg(p.popover)
                                .border_1()
                                .border_color(p.border)
                                .shadow_lg()
                                .flex()
                                .flex_col()
                                .gap(px(12.0))
                                .on_click(|_, _, cx| cx.stop_propagation())
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .text_base()
                                                .font_semibold()
                                                .text_color(p.foreground)
                                                .child(cx.t("proxies", "providers")),
                                        )
                                        .child(
                                            div()
                                                .id("providers-close")
                                                .p(px(4.0))
                                                .rounded(px(6.0))
                                                .cursor_pointer()
                                                .hover(move |st| st.bg(p.muted))
                                                .on_click({
                                                    let c = self.state.clone();
                                                    move |_, _, cx| {
                                                        c.update(cx, |s, cx| {
                                                            s.proxies_ui.providers_open = false;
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
                                .child(if providers_list.is_empty() {
                                    div()
                                        .p(px(16.0))
                                        .rounded(px(10.0))
                                        .bg(p.muted.opacity(0.5))
                                        .text_xs()
                                        .text_color(p.muted_foreground)
                                        .child(cx.t("common", "noProviders"))
                                        .into_any_element()
                                } else {
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(8.0))
                                        .children(providers_list.into_iter().enumerate().map(
                                            |(i, prov)| {
                                                let upd_ent = self.state.clone();
                                                let pname = prov.name.clone();
                                                let is_upd =
                                                    updating_providers.contains(&prov.name);
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .justify_between()
                                                    .px(px(12.0))
                                                    .py(px(10.0))
                                                    .rounded(px(10.0))
                                                    .bg(p.muted.opacity(0.5))
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .flex_col()
                                                            .gap(px(2.0))
                                                            .child(
                                                                div()
                                                                    .text_xs()
                                                                    .font_semibold()
                                                                    .text_color(p.foreground)
                                                                    .child(format!(
                                                                        "{} ({})",
                                                                        prov.name,
                                                                        if prov.is_proxy {
                                                                            "Proxy"
                                                                        } else {
                                                                            "Rule"
                                                                        }
                                                                    )),
                                                            )
                                                            .child(
                                                                div()
                                                                    .text_size(px(11.0))
                                                                    .text_color(p.muted_foreground)
                                                                    .child(format!(
                                                                        "{} • {} items",
                                                                        prov.vehicle_type,
                                                                        prov.count
                                                                    )),
                                                            ),
                                                    )
                                                    .child(
                                                        div()
                                                            .id(("prov-upd-btn", i))
                                                            .px(px(10.0))
                                                            .py(px(5.0))
                                                            .rounded(px(6.0))
                                                            .bg(p.primary.opacity(0.14))
                                                            .text_xs()
                                                            .text_color(p.primary)
                                                            .cursor_pointer()
                                                            .on_click(move |_, _, cx| {
                                                                upd_ent.update(cx, |s, cx| {
                                                                    s.update_provider(
                                                                        prov.is_proxy,
                                                                        pname.clone(),
                                                                        cx,
                                                                    );
                                                                });
                                                            })
                                                            .child(if is_upd {
                                                                "Updating..."
                                                            } else {
                                                                "Update"
                                                            }),
                                                    )
                                            },
                                        ))
                                        .into_any_element()
                                }),
                        ),
                )
            })
            // ServiceCheckDialog
            .when_some(service_check_node, |el, node_name| {
                let close_ent = self.state.clone();
                let targets = ["YouTube", "ChatGPT", "Netflix", "Google", "GitHub"];
                el.child(
                    div()
                        .id("svc-check-backdrop")
                        .absolute()
                        .inset_0()
                        .bg(gpui::black().opacity(0.55))
                        .flex()
                        .items_center()
                        .justify_center()
                        .on_click(move |_, _, cx| {
                            close_ent.update(cx, |s, cx| {
                                s.proxies_ui.service_check_node = None;
                                cx.notify();
                            });
                        })
                        .child(
                            div()
                                .id("svc-check-card")
                                .w(px(460.0))
                                .p(px(20.0))
                                .rounded(px(16.0))
                                .bg(p.popover)
                                .border_1()
                                .border_color(p.border)
                                .shadow_lg()
                                .flex()
                                .flex_col()
                                .gap(px(12.0))
                                .on_click(|_, _, cx| cx.stop_propagation())
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .text_base()
                                                .font_semibold()
                                                .text_color(p.foreground)
                                                .child(format!("Service Check — {}", node_name)),
                                        )
                                        .child(
                                            div()
                                                .id("svc-close")
                                                .p(px(4.0))
                                                .rounded(px(6.0))
                                                .cursor_pointer()
                                                .hover(move |st| st.bg(p.muted))
                                                .on_click({
                                                    let c = self.state.clone();
                                                    move |_, _, cx| {
                                                        c.update(cx, |s, cx| {
                                                            s.proxies_ui.service_check_node = None;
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
                                .children(targets.into_iter().map(|label| {
                                    let status = if service_check_running {
                                        ("Checking...".to_string(), p.muted_foreground)
                                    } else {
                                        match service_check_results.get(label) {
                                            Some(Ok(ms)) => (format!("OK ({} ms)", ms), p.success),
                                            Some(Err(e)) => (e.clone(), p.destructive),
                                            None => ("Pending".to_string(), p.muted_foreground),
                                        }
                                    };
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .px(px(12.0))
                                        .py(px(8.0))
                                        .rounded(px(8.0))
                                        .bg(p.muted.opacity(0.5))
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_medium()
                                                .text_color(p.foreground)
                                                .child(label),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.0))
                                                .font_semibold()
                                                .text_color(status.1)
                                                .child(status.0),
                                        )
                                })),
                        ),
                )
            })
    }
}

fn render_delay_badge(delay: Option<i64>, loading: bool, cx: &App) -> impl IntoElement {
    let p = cx.palette();
    if loading {
        return div()
            .flex()
            .items_center()
            .gap(px(4.0))
            .text_size(px(11.0))
            .text_color(p.muted_foreground)
            .child(lucide_icon("loader-circle", px(12.0), p.primary));
    }

    let Some(ms) = delay else {
        return div();
    };

    if ms <= 0 {
        return div()
            .text_size(px(11.0))
            .font_semibold()
            .text_color(p.muted_foreground)
            .child(cx.t("proxies", "timeout"));
    }

    let color = if ms < 200 {
        p.success
    } else if ms < 500 {
        p.warning
    } else {
        p.destructive
    };

    div()
        .text_size(px(11.0))
        .font_semibold()
        .text_color(color)
        .child(format!("{} ms", ms))
}
