use super::lucide_icon;
use crate::i18n::ActiveI18n;
use crate::state::{AppState, CoreState, NavTab, SidebarPosition, TunnelMode};
use crate::theme::ActiveQzyriumPalette;
use gpui::{
    App, Entity, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    Window, div, prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt;

fn tab_icon_name(tab: NavTab) -> &'static str {
    match tab {
        NavTab::Dashboard => "house",
        NavTab::Proxies => "globe",
        NavTab::Profiles => "file-text",
        NavTab::Connections => "arrow-down-up",
        NavTab::Rules => "sliders-horizontal",
        NavTab::Logs => "square-terminal",
        NavTab::Settings => "settings",
        NavTab::SysProxy => "globe",
        NavTab::Tun => "shield",
        NavTab::Dns => "server",
        NavTab::Sniffer => "search",
        NavTab::Resources => "folder",
        NavTab::Mihomo => "cpu",
    }
}

/// Sidebar ported 1-to-1 from `QzyriumVPN/src/renderer/src/components/Sidebar.tsx`.
/// Supports expanded/collapsed, `left`/`right`/`top`/`bottom`, VPN status dot, and routing mode toggle.
pub fn render_sidebar(
    state_entity: Entity<AppState>,
    _window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let p = cx.palette().clone();
    let s = state_entity.read(cx);
    let position = s.sidebar_position;
    let is_horizontal = position.is_horizontal();
    let open = if is_horizontal { false } else { s.sidebar_open };
    let active_tab = s.active_tab;
    let core_status = s.core_status;
    let tun_enabled = s.tun_enabled;
    let sys_proxy_enabled = s.sys_proxy_enabled;
    let mode = s.mode;
    let busy = s.busy;

    let vpn_enabled = core_status == CoreState::Running;
    let status_text = match core_status {
        CoreState::Starting => cx.t("common", "vpnStarting"),
        CoreState::Error => cx.t("common", "vpnError"),
        CoreState::Running => {
            if tun_enabled {
                cx.t("common", "tunMode")
            } else if sys_proxy_enabled {
                cx.t("common", "systemProxy")
            } else {
                cx.t("common", "vpnOn")
            }
        }
        CoreState::Stopped => cx.t("common", "disconnected"),
    };

    let dot_color = match core_status {
        CoreState::Running => {
            if tun_enabled {
                p.success
            } else {
                p.primary
            }
        }
        CoreState::Starting => p.warning,
        CoreState::Error => p.destructive,
        CoreState::Stopped => p.muted_foreground,
    };

    let collapse_label = cx.t("common", if open { "collapse" } else { "expand" });
    let rule_active = mode == TunnelMode::Rule;
    let global_active = mode == TunnelMode::Global;

    let render_nav_btn = |tab: NavTab| {
        let is_active = active_tab == tab
            || (tab == NavTab::Settings && active_tab.is_network_subtab());
        let label = cx.t("common", tab.id());
        let entity = state_entity.clone();
        let p_hover = p.sidebar_accent;
        let fg = if is_active {
            p.sidebar_accent_foreground
        } else {
            p.sidebar_foreground
        };
        let icon_color = if is_active {
            p.sidebar_primary
        } else {
            p.sidebar_foreground
        };

        div()
            .id(("sidebar-tab", tab as usize))
            .flex()
            .items_center()
            .gap(px(10.0))
            .min_h(px(36.0))
            .when(!is_horizontal, |el| el.w_full())
            .when(open || is_horizontal, |el| el.px(px(10.0)))
            .when(!open && !is_horizontal, |el| el.justify_center())
            .py(px(8.0))
            .rounded(px(6.0))
            .text_xs()
            .when(is_active, |el| el.bg(p.sidebar_accent).font_medium())
            .text_color(fg)
            .cursor_pointer()
            .hover(move |s| s.bg(p_hover))
            .on_click(move |_, _, cx| {
                entity.update(cx, |state, cx| state.set_tab(tab, cx));
            })
            .child(lucide_icon(tab_icon_name(tab), px(16.0), icon_color))
            .when(open, |el| {
                el.child(
                    div()
                        .flex_1()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .child(label),
                )
            })
    };

    let workspace_items: Vec<_> = NavTab::sidebar_workspace_tabs()
        .iter()
        .copied()
        .map(&render_nav_btn)
        .collect();
    let settings_btn = render_nav_btn(NavTab::Settings);

    let toggle_entity = state_entity.clone();
    let rail_entity = state_entity.clone();
    let rule_entity = state_entity.clone();
    let global_entity = state_entity.clone();

    div()
        .id("app-sidebar")
        .relative()
        .flex()
        .flex_shrink_0()
        .bg(p.sidebar)
        .border_color(p.sidebar_border)
        .map(|el| match position {
            SidebarPosition::Left => el
                .flex_col()
                .w(px(if open { 256.0 } else { 64.0 }))
                .h_full()
                .px(px(8.0))
                .border_r_1(),
            SidebarPosition::Right => el
                .flex_col()
                .w(px(if open { 256.0 } else { 64.0 }))
                .h_full()
                .px(px(8.0))
                .border_l_1(),
            SidebarPosition::Top => el
                .flex_row()
                .items_center()
                .w_full()
                .h(px(52.0))
                .px(px(12.0))
                .gap(px(8.0))
                .border_b_1(),
            SidebarPosition::Bottom => el
                .flex_row()
                .items_center()
                .w_full()
                .h(px(52.0))
                .px(px(12.0))
                .gap(px(8.0))
                .border_t_1(),
        })
        // Collapse / Expand header (vertical only)
        .when(!is_horizontal, |el| {
            let p_hover = p.sidebar_accent;
            el.child(
                div()
                    .h(px(44.0))
                    .flex()
                    .items_center()
                    .border_b_1()
                    .border_color(p.border)
                    .child(
                        div()
                            .id("sidebar-toggle")
                            .w_full()
                            .min_h(px(36.0))
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .when(open, |b| b.px(px(10.0)))
                            .when(!open, |b| b.justify_center())
                            .rounded(px(6.0))
                            .text_xs()
                            .text_color(p.sidebar_foreground)
                            .cursor_pointer()
                            .hover(move |s| s.bg(p_hover))
                            .on_click(move |_, _, cx| {
                                toggle_entity.update(cx, |s, cx| s.toggle_sidebar(cx));
                            })
                            .child(lucide_icon("panel-left", px(16.0), p.sidebar_foreground))
                            .when(open, |b| {
                                b.child(
                                    div()
                                        .flex_1()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .child(collapse_label),
                                )
                            }),
                    ),
            )
        })
        // Navigation groups
        .child(
            div()
                .flex()
                .flex_1()
                .min_h(px(0.0))
                .min_w(px(0.0))
                .map(|nav| {
                    if is_horizontal {
                        nav.flex_row().items_center().gap(px(8.0))
                    } else {
                        nav.flex_col().py(px(8.0)).gap(px(4.0))
                    }
                })
                .child(
                    div()
                        .flex()
                        .map(|g| {
                            if is_horizontal {
                                g.flex_row().items_center().gap(px(6.0))
                            } else {
                                g.flex_col().py(px(8.0)).gap(px(4.0))
                            }
                        })
                        .children(workspace_items),
                )
                .child(
                    div()
                        .flex()
                        .map(|g| {
                            if is_horizontal {
                                g.ml_auto().flex_row().items_center().gap(px(6.0))
                            } else {
                                g.mt_auto().flex_col().py(px(8.0)).gap(px(4.0))
                            }
                        })
                        .child(settings_btn),
                ),
        )
        // Footer: VPN status dot + Rule/Global routing mode switcher
        .child(
            div()
                .flex()
                .flex_shrink_0()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .map(|f| {
                    if is_horizontal {
                        f.flex_row().pl(px(8.0)).border_l_1().border_color(p.border)
                    } else if open {
                        f.flex_row().py(px(12.0)).border_t_1().border_color(p.border)
                    } else {
                        f.flex_col().py(px(12.0)).border_t_1().border_color(p.border)
                    }
                })
                // VPN status badge
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .min_h(px(36.0))
                        .px(px(8.0))
                        .when(!open && !is_horizontal, |b| b.w_full().justify_center().px(px(0.0)))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_center()
                                .size(px(16.0))
                                .flex_shrink_0()
                                .child(
                                    div()
                                        .size(px(10.0))
                                        .rounded_full()
                                        .bg(dot_color)
                                        .when(vpn_enabled, |d| d.border_1().border_color(dot_color.opacity(0.4))),
                                ),
                        )
                        .when(open, |b| {
                            b.child(
                                div()
                                    .text_size(px(11.0))
                                    .line_height(px(14.0))
                                    .text_color(p.muted_foreground)
                                    .max_w(px(120.0))
                                    .child(status_text),
                            )
                        }),
                )
                // Routing mode toggle (Rule / Global)
                .child(
                    div()
                        .flex()
                        .gap(px(2.0))
                        .p(px(3.0))
                        .rounded(px(8.0))
                        .border_1()
                        .border_color(p.border)
                        .bg(p.background)
                        .when(!open && !is_horizontal, |r| r.flex_col())
                        .child(
                            div()
                                .id("mode-rule")
                                .flex()
                                .items_center()
                                .justify_center()
                                .w(px(32.0))
                                .h(px(28.0))
                                .rounded(px(6.0))
                                .cursor_pointer()
                                .when(rule_active, |m| {
                                    m.bg(p.sidebar_accent).text_color(p.primary)
                                })
                                .when(!rule_active, |m| m.text_color(p.muted_foreground))
                                .when(!busy, |m| {
                                    let hover_bg = p.muted;
                                    m.hover(move |s| s.bg(hover_bg))
                                })
                                .on_click(move |_, _, cx| {
                                    rule_entity.update(cx, |s, cx| s.update_mode(TunnelMode::Rule, cx));
                                })
                                .child(lucide_icon(
                                    "git-branch",
                                    px(15.0),
                                    if rule_active {
                                        p.primary
                                    } else {
                                        p.muted_foreground
                                    },
                                )),
                        )
                        .child(
                            div()
                                .id("mode-global")
                                .flex()
                                .items_center()
                                .justify_center()
                                .w(px(32.0))
                                .h(px(28.0))
                                .rounded(px(6.0))
                                .cursor_pointer()
                                .when(global_active, |m| {
                                    m.bg(p.sidebar_accent).text_color(p.primary)
                                })
                                .when(!global_active, |m| m.text_color(p.muted_foreground))
                                .when(!busy, |m| {
                                    let hover_bg = p.muted;
                                    m.hover(move |s| s.bg(hover_bg))
                                })
                                .on_click(move |_, _, cx| {
                                    global_entity
                                        .update(cx, |s, cx| s.update_mode(TunnelMode::Global, cx));
                                })
                                .child(lucide_icon(
                                    "globe",
                                    px(15.0),
                                    if global_active {
                                        p.primary
                                    } else {
                                        p.muted_foreground
                                    },
                                )),
                        ),
                ),
        )
        // Clickable edge rail (vertical only)
        .when(!is_horizontal, |el| {
            let rail_hover = p.primary.opacity(0.2);
            el.child(
                div()
                    .id("sidebar-rail")
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .w(px(6.0))
                    .when(position == SidebarPosition::Left, |r| r.right(px(-3.0)))
                    .when(position == SidebarPosition::Right, |r| r.left(px(-3.0)))
                    .cursor_ew_resize()
                    .hover(move |s| s.bg(rail_hover))
                    .on_click(move |_, _, cx| {
                        rail_entity.update(cx, |s, cx| s.toggle_sidebar(cx));
                    }),
            )
        })
}
