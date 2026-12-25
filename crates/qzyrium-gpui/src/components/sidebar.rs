use super::{app_tooltip, lucide_icon, tour_target_probe};
use crate::i18n::ActiveI18n;
use crate::state::{AppState, NavTab, SidebarPosition};
use crate::theme::{ActiveQzyriumPalette, QzyriumPalette};
use gpui::{
    canvas, div, point, prelude::FluentBuilder as _, px, quad, size, App, BorderStyle, Bounds,
    Corners, Div, Edges, Entity, Hsla, InteractiveElement, IntoElement, ParentElement, Pixels,
    StatefulInteractiveElement, Styled, Task, Window,
};
use gpui_component::StyledExt;
use qzyrium_core::{VpnMode, VpnStatusKind};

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

fn ripple_eased(t: f32, stopping: bool) -> f32 {
    let u = (if stopping { 1.0 - t } else { t }).clamp(0.0, 1.0);
    super::cubic_bezier(u, 0.0, 0.0, 0.58, 1.0)
}

const fn ripple_timings(busy: bool, power_saver: bool) -> (u64, u64, u64) {
    match (busy, power_saver) {
        // (active_ms, pause_ms, frame_ms): wave phase at low FPS, then 0 FPS rest pause
        (true, false) => (900, 350, 33),
        (true, true) => (900, 550, 50),
        (false, false) => (1400, 1600, 36),
        (false, true) => (1400, 2600, 66),
    }
}

#[derive(Default)]
struct VpnRippleDotView {
    dot_color: Hsla,
    has_halo: bool,
    animate_ripple: bool,
    busy: bool,
    stopping: bool,
    wave_k: Option<f32>,
    ticker: Option<Task<()>>,
}

impl VpnRippleDotView {
    fn sync(
        &mut self,
        dot_color: Hsla,
        has_halo: bool,
        animate_ripple: bool,
        busy: bool,
        stopping: bool,
        cx: &mut gpui::Context<Self>,
    ) {
        if self.dot_color == dot_color
            && self.has_halo == has_halo
            && self.animate_ripple == animate_ripple
            && self.busy == busy
            && self.stopping == stopping
            && self.ticker.is_some() == animate_ripple
        {
            return;
        }

        let restart_ticker = animate_ripple
            && (self.ticker.is_none() || self.busy != busy || self.stopping != stopping);
        self.dot_color = dot_color;
        self.has_halo = has_halo;
        self.animate_ripple = animate_ripple;
        self.busy = busy;
        self.stopping = stopping;

        if !animate_ripple {
            self.ticker = None;
            self.wave_k = None;
        } else if restart_ticker {
            self.wave_k = None;
            self.ticker = Some(cx.spawn(async move |this, cx| loop {
                let (active_ms, pause_ms, frame_ms) =
                    ripple_timings(busy, super::power_saver_active());
                let frame_dur = std::time::Duration::from_millis(frame_ms);
                let pause_dur = std::time::Duration::from_millis(pause_ms);
                let started = std::time::Instant::now();
                loop {
                    let elapsed = started.elapsed().as_millis() as u64;
                    if elapsed >= active_ms {
                        break;
                    }
                    let k = ripple_eased(elapsed as f32 / active_ms as f32, stopping);
                    if this
                        .update(cx, |v, cx| {
                            v.wave_k = Some(k);
                            cx.notify();
                        })
                        .is_err()
                    {
                        return;
                    }
                    cx.background_executor().timer(frame_dur).await;
                }
                if this
                    .update(cx, |v, cx| {
                        v.wave_k = None;
                        cx.notify();
                    })
                    .is_err()
                {
                    return;
                }
                cx.background_executor().timer(pause_dur).await;
            }));
        }

        cx.notify();
    }
}

impl gpui::Render for VpnRippleDotView {
    fn render(&mut self, _window: &mut Window, _cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let dot_color = self.dot_color;
        let has_halo = self.has_halo;
        let animate_ripple = self.animate_ripple;
        let wave_k = self.wave_k;

        canvas(
            |_, _, _| {},
            move |bounds: Bounds<Pixels>, _, window, _| {
                let cx_f = f32::from(bounds.origin.x) + f32::from(bounds.size.width) * 0.5;
                let cy_f = f32::from(bounds.origin.y) + f32::from(bounds.size.height) * 0.5;

                if let Some(k) = wave_k {
                    let d = 14.0 * (0.75 + 0.6 * k);
                    let alpha = (0.65 * (1.0 - k)).clamp(0.0, 1.0);
                    if alpha > 0.01 {
                        window.paint_quad(quad(
                            Bounds::new(
                                point(px(cx_f - d * 0.5), px(cy_f - d * 0.5)),
                                size(px(d), px(d)),
                            ),
                            Corners::all(px(d * 0.5)),
                            Hsla::transparent_black(),
                            Edges::all(px(1.0)),
                            dot_color.opacity(alpha),
                            BorderStyle::Solid,
                        ));
                    }
                } else if !animate_ripple && has_halo {
                    window.paint_quad(quad(
                        Bounds::new(
                            point(px(cx_f - 8.0), px(cy_f - 8.0)),
                            size(px(16.0), px(16.0)),
                        ),
                        Corners::all(px(8.0)),
                        dot_color.opacity(0.22),
                        Edges::all(px(1.0)),
                        dot_color.opacity(0.4),
                        BorderStyle::Solid,
                    ));
                }

                window.paint_quad(quad(
                    Bounds::new(
                        point(px(cx_f - 5.0), px(cy_f - 5.0)),
                        size(px(10.0), px(10.0)),
                    ),
                    Corners::all(px(5.0)),
                    dot_color,
                    Edges::default(),
                    Hsla::transparent_black(),
                    BorderStyle::default(),
                ));
            },
        )
        .size(px(16.0))
        .flex_shrink_0()
    }
}

pub fn render_vpn_status_dot(
    dot_color: Hsla,
    has_halo: bool,
    animate_ripple: bool,
    busy: bool,
    stopping: bool,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let ripple_dot = window.use_state(cx, |_, _| VpnRippleDotView::default());
    ripple_dot.update(cx, |v, cx| {
        v.sync(dot_color, has_halo, animate_ripple, busy, stopping, cx);
    });
    ripple_dot
}

struct SidebarFrame {
    palette: QzyriumPalette,
    state: Entity<AppState>,
    position: SidebarPosition,
    is_horizontal: bool,
    open: bool,
    animate: bool,
    width: f32,
    label_alpha: f32,
    route_progress: f32,
    show_labels: bool,
    compact_vertical: bool,
    tour_open: bool,
}

fn render_sidebar_toggle(frame: &SidebarFrame, _window: &mut Window, cx: &mut App) -> Div {
    let p = &frame.palette;
    let fg = p.sidebar_foreground;
    let hover_bg = p.sidebar_accent.opacity(0.60);
    let hover_fg = p.foreground;
    let collapse_label = cx.t("common", if frame.open { "collapse" } else { "expand" });
    let collapse_tip = collapse_label.clone();
    let toggle_entity = frame.state.clone();

    div()
        .h(px(44.0))
        .flex_shrink_0()
        .border_b_1()
        .border_color(p.foreground.opacity(0.06))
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
                .pl(px(10.0 + 5.5 * (256.0 - frame.width) / 192.0))
                .rounded(px(8.0))
                .text_xs()
                .text_color(fg)
                .cursor_pointer()
                .hover(move |st| st.bg(hover_bg).text_color(hover_fg))
                .when(!frame.open, |b| b.tooltip(app_tooltip(collapse_tip)))
                .on_click(move |_, _, cx| {
                    toggle_entity.update(cx, |s, cx| s.toggle_sidebar(cx));
                })
                .child(lucide_icon(
                    if frame.position == SidebarPosition::Right {
                        "panel-right"
                    } else {
                        "panel-left"
                    },
                    px(16.0),
                    fg,
                ))
                .when(frame.show_labels, |b| {
                    b.child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .truncate()
                            .opacity(frame.label_alpha)
                            .child(collapse_label),
                    )
                }),
        )
}

fn render_update_indicator(frame: &SidebarFrame, ver: String, cx: &App) -> impl IntoElement {
    let p = &frame.palette;
    let s = frame.state.read(cx);
    let app_downloading_update = s.app_downloading_update;
    let app_update_progress = s.app_update_progress;
    let app_update_ready = s.has_ready_app_update();
    let st = frame.state.clone();
    let hover_bg = p.primary.opacity(0.22);
    let tip = if app_update_ready {
        cx.t_args(
            "networksettings",
            "updateReadyToRestart",
            &[("version", &ver)],
        )
    } else {
        cx.t_args("networksettings", "updateAvailable", &[("version", &ver)])
    };
    let dl_label = if app_downloading_update {
        match app_update_progress {
            Some(pct) => {
                let base = cx.t("networksettings", "updateDownloading");
                let base = base.trim_end_matches(['…', '.', ' ']);
                format!("{} {}%", base, pct)
            }
            None => cx.t("networksettings", "updateDownloading"),
        }
    } else if app_update_ready {
        cx.t("networksettings", "restartToUpdate")
    } else {
        format!("v{}", ver)
    };

    div()
        .id("sidebar-update-indicator")
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(px(10.0))
        .min_h(px(44.0))
        .mb(px(8.0))
        .when(!frame.is_horizontal && !frame.compact_vertical, |b| {
            b.pl(px(10.0 + 5.5 * (256.0 - frame.width) / 192.0))
                .pr(px(10.0))
                .py(px(8.0))
        })
        .when(frame.compact_vertical, |b| {
            b.flex_col()
                .justify_center()
                .gap(px(3.0))
                .py(px(6.0))
                .px(px(0.0))
        })
        .when(frame.is_horizontal, |b| {
            b.size(px(36.0))
                .min_h(px(36.0))
                .mb(px(0.0))
                .gap(px(2.0))
                .justify_center()
        })
        .rounded(px(10.0))
        .bg(p.primary.opacity(0.14))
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
                frame.animate,
            )
            .into_any_element()
        } else if app_update_ready {
            lucide_icon("rotate-cw", px(16.0), p.primary).into_any_element()
        } else {
            lucide_icon("download", px(16.0), p.primary).into_any_element()
        })
        .when(frame.show_labels && !frame.compact_vertical, |b| {
            let allow_wrap = frame.width >= 180.0;
            b.child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .line_height(px(15.0))
                    .when(allow_wrap, |el| el.whitespace_normal())
                    .when(!allow_wrap, |el| el.truncate())
                    .opacity(frame.label_alpha)
                    .child(dl_label),
            )
        })
        .when(frame.compact_vertical && app_downloading_update, |b| {
            b.child(
                div()
                    .text_size(px(10.0))
                    .line_height(px(12.0))
                    .child(format!("{}%", app_update_progress.unwrap_or(0))),
            )
        })
}

fn render_sidebar_footer(frame: &SidebarFrame, window: &mut Window, cx: &mut App) -> Div {
    let p = &frame.palette;
    let s = frame.state.read(cx);
    let mode = s.mode;
    let status_kind = s.vpn_status_kind();
    let busy = s.busy || matches!(status_kind, VpnStatusKind::Starting);
    let rule_active = mode == VpnMode::Rule;
    let global_active = mode == VpnMode::Global;

    let status_text = match status_kind {
        VpnStatusKind::Starting => cx.t("common", "vpnStarting"),
        VpnStatusKind::Error => cx.t("common", "vpnError"),
        VpnStatusKind::Tun => cx.t("common", "tunMode"),
        VpnStatusKind::SysProxy => cx.t("common", "systemProxy"),
        VpnStatusKind::CoreOnly => cx.t("dashboard", "coreRunningState"),
        VpnStatusKind::Disconnected => cx.t("common", "disconnected"),
    };
    let (dot_color, has_halo) = match status_kind {
        VpnStatusKind::Tun => (p.success, true),
        VpnStatusKind::SysProxy => (p.info, true),
        VpnStatusKind::CoreOnly => (p.warning, true),
        VpnStatusKind::Starting => (p.warning, true),
        VpnStatusKind::Error => (p.destructive, false),
        VpnStatusKind::Disconnected => (p.muted_foreground, false),
    };
    let status_tip = status_text.clone();
    let rules_mode_tip = cx.t("common", "rulesMode");
    let global_mode_tip = cx.t("common", "globalMode");

    let render_mode_btn =
        |id: &'static str, icon: &'static str, tip: String, active: bool, target_mode: VpnMode| {
            let mode_entity = frame.state.clone();
            let hover_bg = p.muted;
            let fg = if active {
                p.primary
            } else {
                p.muted_foreground
            };
            div()
                .id(id)
                .flex_shrink_0()
                .when(busy, |b| b.opacity(0.5))
                .flex()
                .items_center()
                .justify_center()
                .w(px(32.0))
                .h(px(28.0))
                .rounded(px(6.0))
                .when(!busy, |m| m.cursor_pointer())
                .tooltip(app_tooltip(tip))
                .text_color(fg)
                .when(!busy && !active, |m| m.hover(move |s| s.bg(hover_bg)))
                .on_click(move |_, _, cx| {
                    if !busy {
                        mode_entity.update(cx, |s, cx| s.update_mode(target_mode, cx));
                    }
                })
                .child(lucide_icon(icon, px(16.0), fg))
        };

    let stopping = busy && !matches!(status_kind, VpnStatusKind::Starting);
    // Low-FPS isolated canvas ripple with 0-FPS rest pause; stops when unfocused/minimized/modal/low-memory.
    let animate_ripple = frame.animate && (has_halo || busy);
    let ripple_dot = render_vpn_status_dot(
        dot_color,
        has_halo,
        animate_ripple,
        busy,
        stopping,
        window,
        cx,
    );

    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .border_color(p.foreground.opacity(0.06))
        .map(|f| {
            if frame.is_horizontal {
                f.flex_row().border_l_1().pl(px(12.0)).gap(px(12.0))
            } else if !frame.compact_vertical {
                f.flex_row().border_t_1().py(px(12.0))
            } else {
                f.flex_col().border_t_1().items_center().py(px(12.0))
            }
        })
        // VPN status dot with isolated ripple halo (never forces root view 60-144 FPS repaints)
        .child(
            div()
                .id("sidebar-vpn-status")
                .flex()
                .flex_1()
                .min_w(px(0.0))
                .overflow_hidden()
                .items_center()
                .gap(px(8.0))
                .min_h(px(36.0))
                .px(px(8.0))
                .when(frame.compact_vertical, |b| {
                    b.w_full().justify_center().px(px(0.0))
                })
                .when(!frame.open, |b| b.tooltip(app_tooltip(status_tip)))
                .child(ripple_dot)
                .when(frame.show_labels && !frame.compact_vertical, |b| {
                    b.child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .text_size(px(11.0))
                            .line_height(px(14.0))
                            .text_color(p.muted_foreground)
                            .max_w(px(115.0))
                            .truncate()
                            .opacity(frame.label_alpha)
                            .child(status_text),
                    )
                }),
        )
        // Routing mode toggle (borderless Android DesktopRoutingToggle)
        .child(
            div()
                .relative()
                .flex()
                .flex_shrink_0()
                .gap(px(2.0))
                .p(px(3.0))
                .rounded(px(9.0))
                .bg(super::tonal_track_bg(p))
                .when(frame.compact_vertical, |r| r.flex_col())
                .child(tour_target_probe("routing", frame.tour_open))
                .when(rule_active || global_active, |r| {
                    let vertical = frame.compact_vertical;
                    r.child(
                        div()
                            .absolute()
                            .left(px(3.0
                                + if vertical {
                                    0.0
                                } else {
                                    34.0 * frame.route_progress
                                }))
                            .top(px(3.0
                                + if vertical {
                                    30.0 * frame.route_progress
                                } else {
                                    0.0
                                }))
                            .w(px(32.0))
                            .h(px(28.0))
                            .rounded(px(7.0))
                            .bg(super::tonal_thumb_bg(p)),
                    )
                })
                .child(render_mode_btn(
                    "mode-rule",
                    "tabler/route",
                    rules_mode_tip,
                    rule_active,
                    VpnMode::Rule,
                ))
                .child(render_mode_btn(
                    "mode-global",
                    "tabler/world",
                    global_mode_tip,
                    global_active,
                    VpnMode::Global,
                )),
        )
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
    let global_active = s.mode == VpnMode::Global;
    let low_memory = s.settings["general"]["lowMemoryMode"]
        .as_bool()
        .unwrap_or(false);
    let app_update_version = s.app_update_version.clone();
    let tour_open = s.tour_open;

    let animate = window.is_window_active()
        && !s.is_view_inactive()
        && !s.has_page_modal_open()
        && !super::reduced_motion()
        && !low_memory;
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

    let frame = SidebarFrame {
        palette: p.clone(),
        state: state_entity.clone(),
        position,
        is_horizontal,
        open,
        animate,
        width,
        label_alpha,
        route_progress,
        show_labels,
        compact_vertical,
        tour_open,
    };

    let render_nav_btn = |tab: NavTab| {
        let is_active =
            active_tab == tab || (tab == NavTab::Settings && active_tab.is_network_subtab());
        let label = cx.t("common", tab.id());
        let tip_label = label.clone();
        let entity = state_entity.clone();
        let default_fg = if is_active {
            p.foreground
        } else {
            p.muted_foreground
        };
        let hover_bg = p.sidebar_accent.opacity(0.60);
        let hover_fg = p.foreground;
        let icon_color = if is_active {
            p.sidebar_primary
        } else {
            p.muted_foreground
        };

        div()
            .id(("sidebar-tab", tab as usize))
            .flex()
            .items_center()
            .gap(px(10.0))
            .rounded(px(8.0))
            .when(is_horizontal, |el| el.size(px(36.0)).justify_center())
            .when(!is_horizontal, |el| {
                el.w_full()
                    .h(px(36.0))
                    .py(px(8.0))
                    .pl(px(10.0 + 5.5 * (256.0 - width) / 192.0))
            })
            .text_xs()
            .when(is_active, |el| el.bg(p.sidebar_accent).font_semibold())
            .when(!is_active, |el| {
                el.hover(move |st| st.bg(hover_bg).text_color(hover_fg))
            })
            .text_color(default_fg)
            .cursor_pointer()
            .when(!open, |el| el.tooltip(app_tooltip(tip_label)))
            .on_click(move |_, _, cx| {
                entity.update(cx, |state, cx| state.set_tab(tab, cx));
            })
            .child(lucide_icon(tab_icon_name(tab), px(16.0), icon_color))
            .when(show_labels, |el| {
                el.child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .truncate()
                        .opacity(label_alpha)
                        .child(label),
                )
            })
    };

    let workspace_items: Vec<_> = NavTab::sidebar_workspace_tabs()
        .iter()
        .copied()
        .map(render_nav_btn)
        .collect();
    let settings_btn = render_nav_btn(NavTab::Settings);
    let rail_entity = state_entity.clone();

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
            el.child(render_sidebar_toggle(&frame, window, cx))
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
                        nav.flex_row().items_center().gap(px(8.0))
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
                            g.child(render_update_indicator(&frame, ver, cx))
                        })
                        .child(settings_btn),
                ),
        )
        // Footer: VPN status dot + Rule/Global routing mode switcher
        .child(render_sidebar_footer(&frame, window, cx))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ripple_eased_respects_bounds_and_direction() {
        assert!((ripple_eased(0.0, false) - 0.0).abs() < 1e-4);
        assert!((ripple_eased(1.0, false) - 1.0).abs() < 1e-4);
        assert!(ripple_eased(0.4, false) > ripple_eased(0.1, false));

        assert!((ripple_eased(0.0, true) - 1.0).abs() < 1e-4);
        assert!((ripple_eased(1.0, true) - 0.0).abs() < 1e-4);
        assert!(ripple_eased(0.4, true) < ripple_eased(0.1, true));

        assert_eq!(ripple_eased(-2.0, false), 0.0);
        assert_eq!(ripple_eased(2.0, false), 1.0);
    }

    #[test]
    fn ripple_timings_pace_low_fps_and_pause() {
        let (busy_active, busy_pause, busy_frame) = ripple_timings(true, false);
        assert!(busy_frame >= 30);
        assert!(busy_active > 0 && busy_pause > 0);

        let (idle_active, idle_pause, idle_frame) = ripple_timings(false, false);
        assert!(idle_frame >= 33);
        assert!(idle_pause > busy_pause);
        assert!(idle_active > busy_active);

        let (_, ps_pause, ps_frame) = ripple_timings(false, true);
        assert!(ps_frame > idle_frame);
        assert!(ps_pause > idle_pause);
    }
}
