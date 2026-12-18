use super::{app_tooltip, lucide_icon, tour_target_probe};
use crate::i18n::ActiveI18n;
use crate::state::{AppState, NavTab, SidebarPosition, TunnelMode};
use crate::theme::{ActiveQzyriumPalette, mix_hsla};
use gpui::{
    App, Entity, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement,
    Styled, Window, div, prelude::FluentBuilder as _, px,
};
use gpui_component::StyledExt;
use qzyrium_core::VpnStatusKind;

/// Domain icon mapping matching Electron `src/renderer/src/lib/icons.ts` 1-to-1.
pub fn tab_icon_name(tab: NavTab) -> &'static str {
    match tab {
        NavTab::Dashboard => "tabler/home",
        NavTab::Proxies => "tabler/server-2",
        NavTab::Profiles => "tabler/files",
        NavTab::Connections => "tabler/plug-connected",
        NavTab::Rules => "tabler/route",
        NavTab::Logs => "tabler/list-details",
        NavTab::Settings => "tabler/settings",
        NavTab::SysProxy => "tabler/device-desktop-cog",
        NavTab::Tun => "tabler/network",
        NavTab::Dns => "tabler/world-search",
        NavTab::Sniffer => "tabler/radar",
        NavTab::Resources => "tabler/database",
        NavTab::Mihomo => "tabler/cpu",
    }
}

struct SidebarMotion {
    width: Transition,
    label: Transition,
    routing: Transition,
}

// Start at the saved value, and reverse from the current frame on rapid clicks.
struct Transition {
    value: f32,
    start: f32,
    target: bool,
    changed: std::time::Instant,
}

impl Transition {
    fn new(target: bool) -> Self {
        let value = if target { 1.0 } else { 0.0 };
        Self {
            value,
            start: value,
            target,
            changed: std::time::Instant::now(),
        }
    }

    fn sample(&mut self, target: bool, delay: f32, duration: f32, ease_out: bool) -> (f32, bool) {
        if self.target != target {
            self.start = self.value;
            self.target = target;
            self.changed = std::time::Instant::now();
        }
        let end = if target { 1.0 } else { 0.0 };
        let t =
            ((self.changed.elapsed().as_secs_f32() * 1000.0 - delay) / duration).clamp(0.0, 1.0);
        if self.start == end || t >= 1.0 {
            self.value = end;
            return (end, false);
        }
        let k = if ease_out {
            super::cubic_bezier(t, 0.0, 0.0, 0.58, 1.0)
        } else {
            super::ease_ui(t)
        };
        self.value = self.start + (end - self.start) * k;
        (self.value, true)
    }
}

fn link_hover(
    key: impl Into<gpui::ElementId>,
    animate: bool,
    window: &mut Window,
    cx: &mut App,
) -> (f32, Entity<(bool, Transition)>) {
    let hover = window.use_keyed_state(key, cx, |_, _| (false, Transition::new(false)));
    let progress = hover.update(cx, |(hovered, transition), _| {
        if !animate {
            *transition = Transition::new(*hovered);
        }
        let (value, running) = transition.sample(*hovered, 0.0, 150.0, false);
        if running {
            window.request_animation_frame();
        }
        value
    });
    (progress, hover)
}

#[derive(Default)]
struct VpnRippleDotView {
    dot_color: gpui::Hsla,
    has_ripple: bool,
    animate: bool,
    stopping: bool,
    ms: u64,
}

impl gpui::Render for VpnRippleDotView {
    fn render(&mut self, _window: &mut Window, _cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let dot_color = self.dot_color;
        let stopping = self.stopping;
        let ms = self.ms.max(1);
        div()
            .flex()
            .items_center()
            .justify_center()
            .size(px(16.0))
            .rounded_full()
            .relative()
            .flex_shrink_0()
            .when(self.has_ripple && self.animate, |r| {
                use gpui::AnimationExt;
                r.child(
                    div()
                        .absolute()
                        .rounded_full()
                        .border_1()
                        .border_color(dot_color)
                        .with_animation(
                            ("vpn-ripple", ms as usize),
                            gpui::Animation::new(std::time::Duration::from_millis(ms)).repeat(),
                            move |ring, t| {
                                let k = super::cubic_bezier(
                                    (if stopping { 1. - t } else { t / 0.7 }).min(1.0),
                                    0.0,
                                    0.0,
                                    0.58,
                                    1.0,
                                );
                                let size = 14.0 * (0.75 + 0.6 * k);
                                ring.size(px(size))
                                    .left(px(8.0 - size / 2.0))
                                    .top(px(8.0 - size / 2.0))
                                    .opacity(0.6 * (1.0 - k))
                            },
                        ),
                )
            })
            .child(div().size(px(10.0)).rounded_full().bg(dot_color))
    }
}

pub fn render_sidebar(
    state_entity: Entity<AppState>,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let p = cx.palette().clone();
    let s = state_entity.read(cx);
    let position = s.sidebar_position;
    let is_horizontal = position.is_horizontal();
    let open = if is_horizontal { false } else { s.sidebar_open };
    let active_tab = s.active_tab;
    let mode = s.mode;
    let status_kind = s.vpn_status_kind();
    let busy = s.busy || matches!(status_kind, VpnStatusKind::Starting);
    let low_memory = s.settings["general"]["lowMemoryMode"]
        .as_bool()
        .unwrap_or(false);
    let app_update_version = s.app_update_version.clone();
    let app_downloading_update = s.app_downloading_update;
    let app_update_progress = s.app_update_progress;
    let tour_open = s.tour_open;

    let animate = window.is_window_active()
        && !s.has_page_modal_open()
        && !super::reduced_motion()
        && !low_memory;
    let rule_active = mode == TunnelMode::Rule;
    let global_active = mode == TunnelMode::Global;
    let motion = window.use_state(cx, |_, _| SidebarMotion {
        width: Transition::new(open),
        label: Transition::new(open),
        routing: Transition::new(global_active),
    });
    let (width, label_alpha, route_progress) = motion.update(cx, |m, _| {
        if !animate {
            m.width = Transition::new(open);
            m.label = Transition::new(open);
            m.routing = Transition::new(global_active);
        }
        let width = m
            .width
            .sample(open, if open { 0.0 } else { 120.0 }, 220.0, false);
        let label = m.label.sample(
            open,
            if open { 80.0 } else { 0.0 },
            if open { 110.0 } else { 120.0 },
            true,
        );
        let routing = m.routing.sample(global_active, 0.0, 180.0, false);
        if [width, label, routing].iter().any(|(_, active)| *active) {
            window.request_animation_frame();
        }
        (64.0 + 192.0 * width.0, label.0, routing.0)
    });
    let show_labels = !is_horizontal && (open || label_alpha > 0.0);
    // Switch footer & routing orientation smoothly mid-collapse instead of snapping before width shrinks.
    let compact_vertical = !is_horizontal && width < 148.0;
    let status_text = match status_kind {
        VpnStatusKind::Starting => cx.t("common", "vpnStarting"),
        VpnStatusKind::Error => cx.t("common", "vpnError"),
        VpnStatusKind::Tun => cx.t("common", "tunMode"),
        VpnStatusKind::SysProxy => cx.t("common", "systemProxy"),
        VpnStatusKind::CoreOnly => cx.t("dashboard", "coreRunningState"),
        VpnStatusKind::Disconnected => cx.t("common", "disconnected"),
    };

    let (dot_color, has_ripple) = match status_kind {
        VpnStatusKind::Tun => (p.success, true),
        VpnStatusKind::SysProxy => (p.info, true),
        VpnStatusKind::CoreOnly => (p.warning, true),
        VpnStatusKind::Starting => (p.warning, true),
        VpnStatusKind::Error => (p.destructive, false),
        VpnStatusKind::Disconnected => (p.muted_foreground, false),
    };

    let collapse_label = cx.t("common", if open { "collapse" } else { "expand" });
    let rules_mode_tip = cx.t("common", "rulesMode");
    let global_mode_tip = cx.t("common", "globalMode");
    let mut render_nav_btn = |tab: NavTab| {
        let is_active =
            active_tab == tab || (tab == NavTab::Settings && active_tab.is_network_subtab());
        let label = cx.t("common", tab.id());
        let tip_label = label.clone();
        let entity = state_entity.clone();
        let (progress, hover) = link_hover(("sidebar-hover", tab as usize), animate, window, cx);
        let default_fg = if is_active {
            p.sidebar_accent_foreground
        } else {
            p.sidebar_foreground
        };
        let fg = mix_hsla(p.foreground, progress, default_fg);
        let icon_color = if is_active { p.sidebar_primary } else { fg };

        div()
            .id(("sidebar-tab", tab as usize))
            .flex()
            .items_center()
            .gap(px(10.0))
            .when(is_horizontal, |el| {
                el.size(px(36.0)).justify_center().rounded(px(8.0))
            })
            .when(!is_horizontal, |el| {
                el.w_full()
                    .h(px(36.0))
                    .py(px(8.0))
                    .rounded(px(6.0))
                    .pl(px(10.0 + 5.5 * (256.0 - width) / 192.0))
            })
            .text_xs()
            .when(is_active, |el| el.bg(p.sidebar_accent).font_medium())
            .when(!is_active, |el| el.bg(p.sidebar_accent.opacity(progress)))
            .text_color(fg)
            .cursor_pointer()
            .when(!open, |el| el.tooltip(app_tooltip(tip_label)))
            .on_hover(move |hovered, window, cx| {
                hover.update(cx, |(value, _), _| *value = *hovered);
                window.refresh();
            })
            .on_click(move |_, _, cx| {
                entity.update(cx, |state, cx| state.set_tab(tab, cx));
            })
            .child(lucide_icon(tab_icon_name(tab), px(16.0), icon_color))
            .when(show_labels, |el| {
                el.child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .opacity(label_alpha)
                        .child(label),
                )
            })
    };

    let workspace_items: Vec<_> = NavTab::sidebar_workspace_tabs()
        .iter()
        .copied()
        .map(&mut render_nav_btn)
        .collect();
    let settings_btn = render_nav_btn(NavTab::Settings);

    let toggle_entity = state_entity.clone();
    let rail_entity = state_entity.clone();
    let rule_entity = state_entity.clone();
    let global_entity = state_entity.clone();
    let collapse_tip = collapse_label.clone();
    let status_tip = status_text.clone();

    div()
        .id("app-sidebar")
        .relative()
        .flex()
        .flex_shrink_0()
        .bg(p.sidebar)
        .border_color(p.sidebar_border)
        .map(|el| match position {
            SidebarPosition::Left => el.flex_col().w(px(width)).h_full().px(px(8.0)).border_r_1(),
            SidebarPosition::Right => el.flex_col().w(px(width)).h_full().px(px(8.0)).border_l_1(),
            SidebarPosition::Top => el
                .flex_row()
                .items_center()
                .w_full()
                .h(px(48.0))
                .px(px(16.0))
                .gap(px(12.0))
                .border_b_1(),
            SidebarPosition::Bottom => el
                .flex_row()
                .items_center()
                .w_full()
                .h(px(48.0))
                .px(px(16.0))
                .gap(px(12.0))
                .border_t_1(),
        })
        // Collapse / Expand header (exact `.sidebar-header` height 44px, `panel-left` icon)
        .when(!is_horizontal, |el| {
            let (progress, hover) = link_hover("toggle-hover", animate, window, cx);
            let fg = mix_hsla(p.foreground, progress, p.sidebar_foreground);
            el.child(
                div()
                    .h(px(44.0))
                    .flex_shrink_0()
                    .border_b_1()
                    .border_color(p.border)
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .id("sidebar-toggle")
                            .w_full()
                            .h(px(36.0))
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .pl(px(10.0 + 5.5 * (256.0 - width) / 192.0))
                            .rounded(px(6.0))
                            .text_xs()
                            .text_color(fg)
                            .bg(p.sidebar_accent.opacity(progress))
                            .cursor_pointer()
                            .when(!open, |b| b.tooltip(app_tooltip(collapse_tip)))
                            .on_hover(move |hovered, window, cx| {
                                hover.update(cx, |(value, _), _| *value = *hovered);
                                window.refresh();
                            })
                            .on_click(move |_, _, cx| {
                                toggle_entity.update(cx, |s, cx| s.toggle_sidebar(cx));
                            })
                            .child(lucide_icon(
                                if position == SidebarPosition::Right {
                                    "panel-right"
                                } else {
                                    "panel-left"
                                },
                                px(16.0),
                                fg,
                            ))
                            .when(show_labels, |b| {
                                b.child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .opacity(label_alpha)
                                        .child(collapse_label),
                                )
                            }),
                    ),
            )
        })
        // Navigation groups (exact `.sidebar-nav` padding `8px 0 12px`, `.sidebar-group` padding `8px 0`)
        .child(
            div()
                .relative()
                .flex()
                .flex_1()
                .min_h(px(0.0))
                .min_w(px(0.0))
                .id("sidebar-navigation")
                .child(tour_target_probe("navigation", tour_open))
                .map(|nav| {
                    if is_horizontal {
                        nav.flex_row()
                            .items_center()
                            .gap(px(8.0))
                    } else {
                        nav.flex_col().pt(px(8.0)).pb(px(12.0))
                    }
                })
                .child(
                    div()
                        .flex()
                        .flex_shrink_0()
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
                        .flex_shrink_0()
                        .map(|g| {
                            if is_horizontal {
                                g.ml_auto().flex_row().items_center().gap(px(6.0))
                            } else {
                                g.mt_auto().flex_col().py(px(8.0)).gap(px(4.0))
                            }
                        })
                        // UpdateIndicator badge if a newer app version is available
                        .when_some(app_update_version, |g, ver| {
                            let st = state_entity.clone();
                            let hover_bg = p.primary.opacity(0.22);
                            let tip = cx.t_args(
                                "networksettings",
                                "updateAvailable",
                                &[("version", &ver)],
                            );
                            let dl_label = if app_downloading_update {
                                match app_update_progress {
                                    Some(pct) => format!("{} {}%", cx.t("networksettings", "updateDownloading"), pct),
                                    None => cx.t("networksettings", "updateDownloading"),
                                }
                            } else {
                                format!("v{}", ver)
                            };
                            g.child(
                                div()
                                    .id("sidebar-update-indicator")
                                    .flex()
                                    .items_center()
                                    .gap(px(10.0))
                                    .min_h(px(44.0))
                                    .mb(px(8.0))
                                    .when(!is_horizontal && !compact_vertical, |b| {
                                        b.pl(px(10.0 + 5.5 * (256.0 - width) / 192.0)).pr(px(10.0))
                                    })
                                    .when(compact_vertical, |b| {
                                        b.flex_col().justify_center().gap(px(3.0)).py(px(6.0)).px(px(0.0))
                                    })
                                    .when(is_horizontal, |b| {
                                        b.size(px(36.0)).min_h(px(36.0)).mb(px(0.0)).gap(px(2.0)).justify_center()
                                    })
                                    .rounded(px(8.0))
                                    .bg(p.primary.opacity(0.12))
                                    .text_xs()
                                    .font_medium()
                                    .text_color(p.primary)
                                    .when(!app_downloading_update, |b| {
                                        b.cursor_pointer()
                                            .hover(move |s| s.bg(hover_bg))
                                            .on_click(move |_, _, cx| {
                                                st.update(cx, |s, cx| s.download_and_launch_app_update(cx));
                                            })
                                    })
                                    .tooltip(app_tooltip(tip))
                                    .child(if app_downloading_update {
                                        super::rotating_icon(
                                            "sidebar-upd-spin",
                                            "loader-circle",
                                            px(16.0),
                                            p.primary,
                                        )
                                        .into_any_element()
                                    } else {
                                        lucide_icon("download", px(16.0), p.primary).into_any_element()
                                    })
                                    .when(show_labels && !compact_vertical, |b| {
                                        b.child(
                                            div()
                                                .flex_1()
                                                .min_w(px(0.0))
                                                .overflow_hidden()
                                                .whitespace_nowrap()
                                                .opacity(label_alpha)
                                                .child(dl_label),
                                        )
                                    })
                                    .when(compact_vertical && app_downloading_update, |b| {
                                        b.child(
                                            div()
                                                .text_size(px(10.0))
                                                .line_height(px(12.0))
                                                .child(format!("{}%", app_update_progress.unwrap_or(0))),
                                        )
                                    }),
                            )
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
                .border_color(p.border)
                .map(|f| {
                    if is_horizontal {
                        f.flex_row()
                            .border_l_1()
                            .pl(px(12.0))
                            .gap(px(12.0))
                    } else if !compact_vertical {
                        f.flex_row()
                            .border_t_1()
                            .py(px(12.0))
                    } else {
                        f.flex_col()
                            .border_t_1()
                            .items_center()
                            .py(px(12.0))
                    }
                })
                // VPN status dot with isolated ripple halo (never forces root view 60-144 FPS repaints)
                .child({
                    let ripple_dot = window.use_state(cx, |_, _| VpnRippleDotView::default());
                    let stopping = busy && !matches!(status_kind, VpnStatusKind::Starting);
                    let ms = if busy { 1250 } else { 2800 };
                    ripple_dot.update(cx, |v, _| {
                        v.dot_color = dot_color;
                        v.has_ripple = has_ripple;
                        v.animate = animate;
                        v.stopping = stopping;
                        v.ms = ms;
                    });
                    div()
                        .id("sidebar-vpn-status")
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .min_h(px(36.0))
                        .px(px(8.0))
                        .when(compact_vertical, |b| {
                            b.w_full().justify_center().px(px(0.0))
                        })
                        .when(!open, |b| b.tooltip(app_tooltip(status_tip)))
                        .child(ripple_dot)
                        .when(show_labels && !compact_vertical, |b| {
                            b.child(
                                div()
                                    .text_size(px(11.0))
                                    .line_height(px(14.0))
                                    .text_color(p.muted_foreground)
                                    .max_w(px(115.0))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .opacity(label_alpha)
                                    .child(status_text),
                            )
                        })
                })
                // Routing mode toggle (Rule / Global)
                .child(
                    div()
                        .relative()
                        .flex()
                        .gap(px(2.0))
                        .p(px(3.0))
                        .rounded(px(8.0))
                        .border_1()
                        .border_color(p.border)
                        .bg(p.background)
                        .when(compact_vertical, |r| r.flex_col())
                        .relative()
                        .child(tour_target_probe("routing", tour_open))
                        .when(rule_active || global_active, |r| {
                            let vertical = compact_vertical;
                            r.child(
                                div()
                                    .absolute()
                                    .left(px(
                                        3.0 + if vertical { 0.0 } else { 34.0 * route_progress }
                                    ))
                                    .top(px(
                                        3.0 + if vertical { 30.0 * route_progress } else { 0.0 }
                                    ))
                                    .w(px(32.0))
                                    .h(px(28.0))
                                    .rounded(px(6.0))
                                    .bg(p.sidebar_accent),
                            )
                        })
                        .child(
                            div()
                                .id("mode-rule")
                                .when(busy, |b| b.opacity(0.5))
                                .flex()
                                .items_center()
                                .justify_center()
                                .w(px(32.0))
                                .h(px(28.0))
                                .rounded(px(6.0))
                                .cursor_pointer()
                                .tooltip(app_tooltip(rules_mode_tip))
                                .when(rule_active, |m| m.text_color(p.primary))
                                .when(!rule_active, |m| m.text_color(p.muted_foreground))
                                .when(!busy && !rule_active, |m| {
                                    let hover_bg = p.muted;
                                    m.hover(move |s| s.bg(hover_bg))
                                })
                                .on_click(move |_, _, cx| {
                                    rule_entity
                                        .update(cx, |s, cx| s.update_mode(TunnelMode::Rule, cx));
                                })
                                .child(lucide_icon(
                                    "tabler/route",
                                    px(16.0),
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
                                .when(busy, |b| b.opacity(0.5))
                                .flex()
                                .items_center()
                                .justify_center()
                                .w(px(32.0))
                                .h(px(28.0))
                                .rounded(px(6.0))
                                .cursor_pointer()
                                .tooltip(app_tooltip(global_mode_tip))
                                .when(global_active, |m| m.text_color(p.primary))
                                .when(!global_active, |m| m.text_color(p.muted_foreground))
                                .when(!busy && !global_active, |m| {
                                    let hover_bg = p.muted;
                                    m.hover(move |s| s.bg(hover_bg))
                                })
                                .on_click(move |_, _, cx| {
                                    global_entity
                                        .update(cx, |s, cx| s.update_mode(TunnelMode::Global, cx));
                                })
                                .child(lucide_icon(
                                    "tabler/world",
                                    px(16.0),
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
