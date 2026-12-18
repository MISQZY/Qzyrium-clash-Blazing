//! Exact 1-to-1 port of Electron `TrayPopup.tsx` + `tray-popup-position.ts` (304×256, 10px radius).

use gpui::prelude::*;
use gpui::{div, px, Context, Entity, Render, SharedString, Window};
use gpui_component::button::Button;
use gpui_component::menu::{DropdownMenu, PopupMenuItem};
use gpui_component::{Disableable, Sizable};
use qzyrium_core::{is_vpn_actively_routed, VpnStatusKind};
use qzyrium_gpui::components::power_button::{neumorphic_power_button, PowerButtonVisual};
use qzyrium_gpui::components::{lucide_icon, reduced_motion, render_emoji_text};
use qzyrium_gpui::format::format_speed_locale;
use qzyrium_gpui::i18n::ActiveI18n;
use qzyrium_gpui::theme::{ActiveQzyriumPalette, QzyriumPalette};
use qzyrium_gpui::{AppState, CoreState, TunnelMode};
use std::sync::Arc;

pub const TRAY_POPUP_WIDTH: f32 = 304.0;
pub const TRAY_POPUP_HEIGHT: f32 = 262.0;
pub const TRAY_POPUP_RADIUS: f32 = 10.0;
const POPUP_MARGIN: f32 = 8.0;

pub type OpenMainCallback = Arc<dyn Fn(&mut gpui::App) + Send + Sync>;
pub type ClosePopupCallback = Arc<dyn Fn(&mut Window, &mut gpui::App) + Send + Sync>;

#[derive(Debug, Clone, Copy)]
pub struct LogicalRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// Ported 1-to-1 from `QzyriumVPN/src/main/utils/tray-popup-position.ts`.
pub fn compute_tray_popup_position(
    tray: LogicalRect,
    work_area: LogicalRect,
    popup_w: f32,
    popup_h: f32,
) -> (f32, f32) {
    let margin = POPUP_MARGIN;
    let clamp = |v: f32, lo: f32, hi: f32| if hi < lo { lo } else { v.clamp(lo, hi) };

    if tray.width <= 0.0 || tray.height <= 0.0 {
        return (
            work_area.x + work_area.width - popup_w - margin,
            work_area.y + work_area.height - popup_h - margin,
        );
    }

    let centered_x = (tray.x + tray.width / 2.0 - popup_w / 2.0).round();
    let centered_y = (tray.y + tray.height / 2.0 - popup_h / 2.0).round();
    let min_x = work_area.x + margin;
    let max_x = work_area.x + work_area.width - popup_w - margin;
    let min_y = work_area.y + margin;
    let max_y = work_area.y + work_area.height - popup_h - margin;

    // Taskbar at bottom
    if tray.y >= work_area.y + work_area.height {
        return (clamp(centered_x, min_x, max_x), max_y);
    }
    // Taskbar at top
    if tray.y + tray.height <= work_area.y {
        return (clamp(centered_x, min_x, max_x), min_y);
    }
    // Taskbar at left
    if tray.x + tray.width <= work_area.x {
        return (min_x, clamp(centered_y, min_y, max_y));
    }
    // Taskbar at right
    if tray.x >= work_area.x + work_area.width {
        return (max_x, clamp(centered_y, min_y, max_y));
    }

    // Icon inside overflow flyout — keep popup clear of icon so it doesn't intercept pointer
    let above = tray.y - popup_h - margin;
    let below = tray.y + tray.height + margin;
    let left = tray.x - popup_w - margin;
    let right = tray.x + tray.width + margin;
    if above >= min_y {
        return (clamp(centered_x, min_x, max_x), above);
    }
    if below <= max_y {
        return (clamp(centered_x, min_x, max_x), below);
    }
    if left >= min_x {
        return (left, clamp(centered_y, min_y, max_y));
    }
    if right <= max_x {
        return (right, clamp(centered_y, min_y, max_y));
    }
    (clamp(centered_x, min_x, max_x), clamp(above, min_y, max_y))
}

#[cfg(windows)]
pub mod win_hover {
    use super::LogicalRect;

    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    struct PointI32 {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    struct RectI32 {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[link(name = "user32")]
    extern "system" {
        fn GetCursorPos(lp_point: *mut PointI32) -> i32;
        fn GetDpiForSystem() -> u32;
        fn SystemParametersInfoW(
            ui_action: u32,
            ui_param: u32,
            pv_param: *mut core::ffi::c_void,
            f_win_ini: u32,
        ) -> i32;
        fn GetWindowRect(hwnd: isize, lp_rect: *mut RectI32) -> i32;
    }

    pub fn system_scale_factor() -> f32 {
        let dpi = unsafe { GetDpiForSystem() };
        if dpi >= 96 {
            (dpi as f32 / 96.0).max(1.0)
        } else {
            1.0
        }
    }

    pub fn cursor_pos_physical() -> Option<(f64, f64)> {
        let mut pt = PointI32::default();
        if unsafe { GetCursorPos(&mut pt) } != 0 {
            Some((pt.x as f64, pt.y as f64))
        } else {
            None
        }
    }

    pub fn primary_work_area_physical() -> Option<LogicalRect> {
        const SPI_GETWORKAREA: u32 = 0x0030;
        let mut r = RectI32::default();
        if unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut r as *mut _ as *mut _, 0) } != 0
        {
            Some(LogicalRect {
                x: r.left as f32,
                y: r.top as f32,
                width: (r.right - r.left).max(1) as f32,
                height: (r.bottom - r.top).max(1) as f32,
            })
        } else {
            None
        }
    }

    pub fn window_rect_physical(window: &gpui::Window) -> Option<(f64, f64, f64, f64)> {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let handle = HasWindowHandle::window_handle(window).ok()?;
        let RawWindowHandle::Win32(raw) = handle.as_raw() else {
            return None;
        };
        let mut r = RectI32::default();
        if unsafe { GetWindowRect(raw.hwnd.get(), &mut r) } != 0 {
            Some((
                r.left as f64,
                r.top as f64,
                (r.right - r.left) as f64,
                (r.bottom - r.top) as f64,
            ))
        } else {
            None
        }
    }

    pub fn point_in_rect(px: f64, py: f64, rx: f64, ry: f64, rw: f64, rh: f64, pad: f64) -> bool {
        rw > 0.0
            && rh > 0.0
            && px >= rx - pad
            && px <= rx + rw + pad
            && py >= ry - pad
            && py <= ry + rh + pad
    }
}

/// Compact floating tray hover window matching Electron `TrayPopup.tsx` 1-to-1.
pub struct TrayPopupView {
    state: Entity<AppState>,
    on_open_main: OpenMainCallback,
    on_close_popup: ClosePopupCallback,
}

impl TrayPopupView {
    pub fn new(
        state: Entity<AppState>,
        on_open_main: OpenMainCallback,
        on_close_popup: ClosePopupCallback,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        Self {
            state,
            on_open_main,
            on_close_popup,
        }
    }
}

impl Render for TrayPopupView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let locale = cx.locale().to_string();
        let s = self.state.read(cx);

        let running = s.core_status == CoreState::Running;
        let starting = s.core_status == CoreState::Starting;
        let busy = s.busy || starting;
        let status = s.vpn_status_kind();
        let tun = s.tun_enabled;
        let sys_proxy = s.sys_proxy_enabled;
        let mode = s.mode;
        let actively_routed = is_vpn_actively_routed(status, mode.to_vpn_mode());

        let down_rate = format_speed_locale(if running { s.traffic.down } else { 0 }, &locale);
        let up_rate = format_speed_locale(if running { s.traffic.up } else { 0 }, &locale);

        let profile_label = s
            .active_profile()
            .map(|pr| pr.name.clone())
            .unwrap_or_else(|| cx.t("dashboard", "noProfileSelected"));

        let (dot_color, status_text) = match status {
            VpnStatusKind::Starting => (p.warning, cx.t("common", "vpnStarting")),
            VpnStatusKind::Error => (p.destructive, cx.t("common", "vpnError")),
            _ if actively_routed => (p.success, cx.t("common", "vpnOn")),
            _ => (p.muted_foreground.opacity(0.65), cx.t("common", "vpnOff")),
        };

        let power_visual = if busy {
            PowerButtonVisual::Switching {
                was_running: running,
            }
        } else if s.core_status == CoreState::Error {
            PowerButtonVisual::Error
        } else if running {
            PowerButtonVisual::Running
        } else {
            PowerButtonVisual::Stopped
        };

        // Primary selectable proxy group (matching Electron getSelectableProxyGroups)
        let primary_group = s
            .proxies_ui
            .groups
            .iter()
            .find(|g| {
                g.group_type.eq_ignore_ascii_case("Selector")
                    && (mode == TunnelMode::Global || g.name != "GLOBAL")
            })
            .or_else(|| {
                s.proxies_ui
                    .groups
                    .iter()
                    .find(|g| g.group_type.eq_ignore_ascii_case("Selector"))
            })
            .map(|g| (g.name.clone(), g.now.clone(), g.all.clone()));

        let emoji_paths = s.emoji_paths.clone();

        let st_power = self.state.clone();
        let st_off = self.state.clone();
        let st_proxy = self.state.clone();
        let st_tun = self.state.clone();
        let st_rule = self.state.clone();
        let st_global = self.state.clone();
        let st_direct = self.state.clone();
        let st_restart = self.state.clone();
        let st_sel = self.state.clone();
        let open_cb = self.on_open_main.clone();
        let close_cb = self.on_close_popup.clone();

        let p_open_h = p.clone();
        let p_rst_h = p.clone();
        let p_quit_h = p.clone();

        let routing_val = if tun {
            "tun"
        } else if sys_proxy {
            "sysproxy"
        } else {
            "off"
        };

        div()
            .size_full()
            .bg(p.background)
            .text_color(p.foreground)
            .border_1()
            .border_color(p.border)
            .rounded(px(TRAY_POPUP_RADIUS))
            .px(px(8.0))
            .py(px(6.0))
            .flex()
            .flex_col()
            .gap(px(5.0))
            // 1. Header: Profile name + Status dot left, Power circle button right, divided Traffic bar below
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(5.0))
                    .flex_shrink_0()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_sm()
                                            .line_height(px(18.0))
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .child(render_emoji_text(
                                                &profile_label,
                                                &emoji_paths,
                                                13.0,
                                            )),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(5.0))
                                            .text_size(px(11.0))
                                            .line_height(px(15.0))
                                            .text_color(p.muted_foreground)
                                            .child(div().size(px(7.0)).rounded_full().bg(dot_color))
                                            .child(status_text),
                                    ),
                            )
                            .child(neumorphic_power_button(
                                "tray-popup-power",
                                34.0,
                                power_visual,
                                !reduced_motion(),
                                &p,
                                None,
                                move |_, cx| {
                                    st_power.update(cx, |s, cx| s.toggle_kernel(cx));
                                },
                            )),
                    )
                    // Divided Download / Upload speed bar (matching Electron `<dl className="grid-cols-2 divide-x">`)
                    .child(
                        div()
                            .w_full()
                            .rounded(px(6.0))
                            .border_1()
                            .border_color(p.border.opacity(0.75))
                            .bg(p.muted.opacity(0.4))
                            .flex()
                            .items_center()
                            .text_size(px(11.0))
                            .line_height(px(16.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .px(px(6.0))
                                    .py(px(3.0))
                                    .border_r_1()
                                    .border_color(p.border.opacity(0.7))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(4.0))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(3.0))
                                            .min_w(px(0.0))
                                            .text_color(p.muted_foreground)
                                            .child(lucide_icon(
                                                "arrow-down",
                                                px(11.0),
                                                p.muted_foreground,
                                            ))
                                            .child(
                                                div()
                                                    .overflow_hidden()
                                                    .whitespace_nowrap()
                                                    .child(cx.t("dashboard", "download")),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .font_weight(gpui::FontWeight::MEDIUM)
                                            .text_color(p.foreground)
                                            .child(down_rate),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .px(px(6.0))
                                    .py(px(3.0))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(4.0))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(3.0))
                                            .min_w(px(0.0))
                                            .text_color(p.muted_foreground)
                                            .child(lucide_icon(
                                                "arrow-up",
                                                px(11.0),
                                                p.muted_foreground,
                                            ))
                                            .child(
                                                div()
                                                    .overflow_hidden()
                                                    .whitespace_nowrap()
                                                    .child(cx.t("dashboard", "upload")),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .font_weight(gpui::FontWeight::MEDIUM)
                                            .text_color(p.foreground)
                                            .child(up_rate),
                                    ),
                            ),
                    ),
            )
            // 2. Controls: Routing Type, Routing Mode, Proxy Group Selector
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(5.0))
                    .flex_shrink_0()
                    .child(tray_switch(
                        &p,
                        cx.t("common", "trayRoutingType"),
                        busy,
                        [
                            (
                                "tp-r-off",
                                cx.t("common", "trayRoutingOff"),
                                routing_val == "off",
                            ),
                            (
                                "tp-r-proxy",
                                cx.t("common", "trayRoutingProxy"),
                                routing_val == "sysproxy",
                            ),
                            ("tp-r-tun", "TUN".to_string(), routing_val == "tun"),
                        ],
                        move |idx, cx| match idx {
                            0 => st_off.update(cx, |s, cx| s.set_connection_routing("off", cx)),
                            1 => st_proxy
                                .update(cx, |s, cx| s.set_connection_routing("sysproxy", cx)),
                            _ => st_tun.update(cx, |s, cx| s.set_connection_routing("tun", cx)),
                        },
                    ))
                    .child(tray_switch(
                        &p,
                        cx.t("common", "routingMode"),
                        busy,
                        [
                            (
                                "tp-m-rule",
                                cx.t("common", "rulesMode"),
                                mode == TunnelMode::Rule,
                            ),
                            (
                                "tp-m-global",
                                cx.t("common", "globalMode"),
                                mode == TunnelMode::Global,
                            ),
                            (
                                "tp-m-direct",
                                cx.t("dashboard", "direct"),
                                mode == TunnelMode::Direct,
                            ),
                        ],
                        move |idx, cx| match idx {
                            0 => st_rule.update(cx, |s, cx| s.update_mode(TunnelMode::Rule, cx)),
                            1 => {
                                st_global.update(cx, |s, cx| s.update_mode(TunnelMode::Global, cx))
                            }
                            _ => {
                                st_direct.update(cx, |s, cx| s.update_mode(TunnelMode::Direct, cx))
                            }
                        },
                    ))
                    .child({
                        let group_label = primary_group
                            .as_ref()
                            .map(|(n, _, _)| n.clone())
                            .unwrap_or_else(|| cx.t("dashboard", "proxyGroup"));
                        let trigger_label = primary_group
                            .as_ref()
                            .map(|(_, now, _)| {
                                if now.is_empty() {
                                    cx.t("dashboard", "proxyGroup")
                                } else {
                                    now.clone()
                                }
                            })
                            .unwrap_or_else(|| cx.t("dashboard", "noProxies"));
                        let pg_clone = primary_group.clone();

                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .line_height(px(14.0))
                                    .text_color(p.muted_foreground)
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .child(render_emoji_text(&group_label, &emoji_paths, 11.0)),
                            )
                            .child(
                                Button::new("tp-proxy-select")
                                    .xsmall()
                                    .w_full()
                                    .h(px(28.0))
                                    .px(px(8.0))
                                    .outline()
                                    .dropdown_caret(true)
                                    .disabled(busy || pg_clone.is_none())
                                    .label(trigger_label)
                                    .dropdown_menu(move |mut menu, _, _| {
                                        menu = menu.min_w(px(284.0)).max_h(px(180.0));
                                        if let Some((ref gname, ref now, ref all)) = pg_clone {
                                            for node in all {
                                                let g = gname.clone();
                                                let n = node.clone();
                                                let st = st_sel.clone();
                                                menu = menu.item(
                                                    PopupMenuItem::new(n.clone())
                                                        .checked(node == now)
                                                        .on_click(move |_, _, cx| {
                                                            st.update(cx, |s, cx| {
                                                                s.select_proxy(
                                                                    g.clone(),
                                                                    n.clone(),
                                                                    cx,
                                                                );
                                                            });
                                                        }),
                                                );
                                            }
                                        }
                                        menu
                                    }),
                            )
                    }),
            )
            // 3. Footer: Open App left, Restart Core & Quit icon buttons right (matching Electron `<footer>`)
            .child(
                div()
                    .mt_auto()
                    .pt(px(4.0))
                    .border_t_1()
                    .border_color(p.border.opacity(0.6))
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(
                        div()
                            .id("tp-open-app")
                            .mr_auto()
                            .h(px(26.0))
                            .px(px(8.0))
                            .rounded(px(6.0))
                            .flex()
                            .items_center()
                            .text_xs()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(p.foreground)
                            .cursor_pointer()
                            .hover(move |st| st.bg(p_open_h.muted))
                            .on_click(move |_, window, cx| {
                                close_cb(window, cx);
                                open_cb(cx);
                            })
                            .child(cx.t("common", "trayOpenApp")),
                    )
                    .child(
                        div()
                            .id("tp-restart-core")
                            .size(px(26.0))
                            .rounded(px(6.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(!busy, |el| {
                                el.cursor_pointer()
                                    .hover(move |st| st.bg(p_rst_h.muted))
                                    .on_click(move |_, _, cx| {
                                        st_restart.update(cx, |s, cx| s.restart_kernel(cx));
                                    })
                            })
                            .when(busy, |el| el.opacity(0.45))
                            .child(lucide_icon("rotate-cw", px(14.0), p.foreground)),
                    )
                    .child(
                        div()
                            .id("tp-quit-app")
                            .size(px(26.0))
                            .rounded(px(6.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(move |st| st.bg(p_quit_h.destructive.opacity(0.14)))
                            .on_click(move |_, window, cx| {
                                window.remove_window();
                                for handle in cx.windows() {
                                    let _ = handle.update(cx, |_, win, _| {
                                        win.remove_window();
                                    });
                                }
                                cx.quit();
                            })
                            .child(lucide_icon("log-out", px(14.0), p.destructive)),
                    ),
            )
    }
}

fn tray_switch(
    p: &QzyriumPalette,
    label: String,
    disabled: bool,
    options: [(&'static str, String, bool); 3],
    on_select: impl Fn(usize, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let cb = std::rc::Rc::new(on_select);
    div()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .when(disabled, |el| el.opacity(0.6))
        .child(
            div()
                .text_size(px(11.0))
                .line_height(px(14.0))
                .text_color(p.muted_foreground)
                .child(label),
        )
        .child(
            div()
                .w_full()
                .p(px(2.0))
                .rounded(px(8.0))
                .bg(p.muted)
                .flex()
                .gap(px(3.0))
                .children(
                    options
                        .into_iter()
                        .enumerate()
                        .map(|(idx, (id, text, active))| {
                            let cb_c = cb.clone();
                            let p_h = p.clone();
                            div()
                                .id(SharedString::from(id))
                                .flex_1()
                                .min_w(px(0.0))
                                .h(px(22.0))
                                .px(px(4.0))
                                .rounded(px(6.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(11.0))
                                .font_weight(if active {
                                    gpui::FontWeight::MEDIUM
                                } else {
                                    gpui::FontWeight::NORMAL
                                })
                                .bg(if active {
                                    p.background
                                } else {
                                    gpui::transparent_black()
                                })
                                .text_color(if active {
                                    p.foreground
                                } else {
                                    p.muted_foreground
                                })
                                .when(active, |el| el.shadow_sm())
                                .when(!disabled, |el| {
                                    el.cursor_pointer()
                                        .when(!active, |el| {
                                            el.hover(move |st| st.text_color(p_h.foreground))
                                        })
                                        .on_click(move |_, _, cx| {
                                            if !active {
                                                cb_c(idx, cx);
                                            }
                                        })
                                })
                                .child(div().overflow_hidden().whitespace_nowrap().child(text))
                        }),
                ),
        )
}
