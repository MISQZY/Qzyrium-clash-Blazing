//! Exact 1-to-1 port of Electron `TrayPopup.tsx` + `tray-popup-position.ts` (304×256, 10px radius).

mod position;
mod sections;

pub use position::{compute_tray_popup_position, LogicalRect};
#[cfg(windows)]
pub use position::win_hover;

use gpui::prelude::*;
use gpui::{div, px, Context, Entity, Render, Window};
use qzyrium_core::{is_vpn_actively_routed, VpnStatusKind};
use qzyrium_gpui::components::power_button::PowerButtonVisual;
use qzyrium_gpui::components::render_emoji_text;
use qzyrium_gpui::format::format_speed_locale;
use qzyrium_gpui::i18n::ActiveI18n;
use qzyrium_gpui::theme::ActiveQzyriumPalette;
use qzyrium_gpui::{AppState, CoreState, TunnelMode};
use std::sync::Arc;

pub const TRAY_POPUP_WIDTH: f32 = 304.0;
pub const TRAY_POPUP_HEIGHT: f32 = 262.0;
pub const TRAY_POPUP_RADIUS: f32 = 10.0;

pub type OpenMainCallback = Arc<dyn Fn(&mut gpui::App) + Send + Sync>;
pub type ClosePopupCallback = Arc<dyn Fn(&mut Window, &mut gpui::App) + Send + Sync>;

/// Resolve the primary selectable proxy group (respecting the `GLOBAL` filter when not in Global mode).
pub(crate) fn primary_selector_group(
    groups: &[qzyrium_core::ProxyGroup],
    mode: TunnelMode,
) -> Option<&qzyrium_core::ProxyGroup> {
    groups
        .iter()
        .find(|g| {
            g.group_type.eq_ignore_ascii_case("Selector")
                && (mode == TunnelMode::Global || g.name != "GLOBAL")
        })
        .or_else(|| {
            groups
                .iter()
                .find(|g| g.group_type.eq_ignore_ascii_case("Selector"))
        })
}

/// Compact floating tray hover window matching Electron `TrayPopup.tsx` 1-to-1.
pub struct TrayPopupView {
    pub(super) state: Entity<AppState>,
    pub(super) shutting_down: Arc<std::sync::atomic::AtomicBool>,
    pub(super) on_open_main: OpenMainCallback,
    pub(super) on_close_popup: ClosePopupCallback,
}

impl TrayPopupView {
    pub fn new(
        state: Entity<AppState>,
        shutting_down: Arc<std::sync::atomic::AtomicBool>,
        on_open_main: OpenMainCallback,
        on_close_popup: ClosePopupCallback,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        Self {
            state,
            shutting_down,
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
        let primary_group = primary_selector_group(&s.proxies_ui.groups, mode)
            .map(|g| (g.name.clone(), g.now.clone(), g.all.clone()));
        let group_label = primary_group
            .as_ref()
            .map(|(n, _, _)| n.clone())
            .unwrap_or_else(|| cx.t("dashboard", "proxyGroup"));
        // Render emoji spans directly while borrowing `&s.emoji_paths` (zero HashMap clones per frame!)
        let profile_title_el =
            render_emoji_text(&profile_label, &s.emoji_paths, 13.0).into_any_element();
        let group_label_el =
            render_emoji_text(&group_label, &s.emoji_paths, 11.0).into_any_element();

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
            .child(self.render_header(
                &p,
                profile_title_el,
                dot_color,
                status_text,
                power_visual,
                down_rate,
                up_rate,
                cx,
            ))
            .child(self.render_controls(
                &p,
                busy,
                routing_val,
                mode,
                group_label_el,
                primary_group,
                cx,
            ))
            .child(self.render_footer(&p, busy, cx))
    }
}
