//! Compact floating tray hover window with single-row header, sidebar-matched
//! VPN status pill, routing/mode switches, proxy selector, and icon-only footer.

mod position;
mod sections;

#[cfg(windows)]
pub use position::{classify_hover_zone, win_hover, HoverZoneHit};
pub use position::{compute_tray_popup_position, LogicalRect, PhysicalRect};

use gpui::prelude::*;
use gpui::{div, px, Context, Entity, Render, Window};
use qzyrium_core::VpnStatusKind;
use qzyrium_gpui::components::power_button::PowerButtonVisual;
use qzyrium_gpui::components::sidebar::render_vpn_status_dot;
use qzyrium_gpui::components::{reduced_motion, render_emoji_text};
use qzyrium_gpui::format::format_speed_locale;
use qzyrium_gpui::i18n::ActiveI18n;
use qzyrium_gpui::theme::ActiveQzyriumPalette;
use qzyrium_gpui::{AppState, CoreState, TunnelMode};
use std::sync::Arc;

pub const TRAY_POPUP_WIDTH: f32 = 248.0;
pub const TRAY_POPUP_HEIGHT: f32 = 272.0;
pub const TRAY_POPUP_RADIUS: f32 = 10.0;

pub type OpenMainCallback = Arc<dyn Fn(&mut gpui::App) + Send + Sync>;
pub type ClosePopupCallback = Arc<dyn Fn(&mut Window, &mut gpui::App) + Send + Sync>;

/// Resolve the primary selectable proxy group (preferring visible `Selector` > `Fallback` > `URLTest`
/// in Rule/Direct mode, or `GLOBAL` in Global mode).
pub(crate) fn primary_selector_group(
    groups: &[qzyrium_core::ProxyGroup],
    mode: TunnelMode,
) -> Option<&qzyrium_core::ProxyGroup> {
    qzyrium_core::resolve_primary_proxy_group(groups, mode)
        .filter(|g| qzyrium_core::is_manually_selectable_group(&g.group_type))
        .or_else(|| {
            groups
                .iter()
                .find(|g| !g.hidden && qzyrium_core::is_manually_selectable_group(&g.group_type))
        })
        .or_else(|| {
            groups
                .iter()
                .find(|g| qzyrium_core::is_manually_selectable_group(&g.group_type))
        })
}

/// Build `(selected_id, [(id, name), ...])` for the compact header profile switcher.
/// Returns `None` when there are fewer than two profiles.
pub(super) fn profile_switcher_items(
    items: &[qzyrium_core::ProfileItem],
    active_id: Option<&str>,
) -> Option<(String, Vec<(String, String)>)> {
    if items.len() <= 1 {
        return None;
    }
    let selected_id = active_id
        .filter(|id| items.iter().any(|item| item.id == *id))
        .unwrap_or("")
        .to_string();
    let pairs = items
        .iter()
        .map(|item| (item.id.clone(), item.name.clone()))
        .collect();
    Some((selected_id, pairs))
}

/// Map `VpnStatusKind` to the exact `(namespace, key)` used in the app sidebar footer.
pub(super) fn status_i18n_key(status: VpnStatusKind) -> (&'static str, &'static str) {
    match status {
        VpnStatusKind::Starting => ("common", "vpnStarting"),
        VpnStatusKind::Error => ("common", "vpnError"),
        VpnStatusKind::Tun => ("common", "tunMode"),
        VpnStatusKind::SysProxy => ("common", "systemProxy"),
        VpnStatusKind::CoreOnly => ("dashboard", "coreRunningState"),
        VpnStatusKind::Disconnected => ("common", "disconnected"),
    }
}

#[derive(Clone, PartialEq, Eq)]
struct PopupStateSig {
    core_status: CoreState,
    busy: bool,
    tun_enabled: bool,
    sys_proxy_enabled: bool,
    mode: TunnelMode,
    proxies_version: u64,
    settings_version: (u64, u64),
    localization_gen: u64,
    active_profile_id: Option<String>,
    active_profile_name: Option<String>,
    profiles_len: usize,
    traffic: (u64, u64),
    selected_delay: Option<u32>,
}

impl PopupStateSig {
    fn from_state(s: &AppState) -> Self {
        let running = s.core_status == CoreState::Running;
        let selected_delay = if running {
            primary_selector_group(&s.proxies_ui.groups, s.mode)
                .and_then(|g| s.proxies_ui.nodes.get(&g.now))
                .and_then(|node| node.delay)
                .filter(|&ms| ms > 0)
        } else {
            None
        };
        Self {
            core_status: s.core_status,
            busy: s.busy,
            tun_enabled: s.tun_enabled,
            sys_proxy_enabled: s.sys_proxy_enabled,
            mode: s.mode,
            proxies_version: s.proxies_version,
            settings_version: s.settings_version(),
            localization_gen: s.localization_gen,
            active_profile_id: s.profiles_ui.active_id.clone(),
            active_profile_name: s.active_profile().map(|pr| pr.name.clone()),
            profiles_len: s.profiles_ui.items.len(),
            traffic: if running {
                (s.traffic.down, s.traffic.up)
            } else {
                (0, 0)
            },
            selected_delay,
        }
    }
}

/// Compact floating tray hover window.
pub struct TrayPopupView {
    pub(super) state: Entity<AppState>,
    pub(super) shutting_down: Arc<std::sync::atomic::AtomicBool>,
    pub(super) on_open_main: OpenMainCallback,
    pub(super) on_close_popup: ClosePopupCallback,
    last_sig: PopupStateSig,
    was_active: bool,
}

impl TrayPopupView {
    pub fn new(
        state: Entity<AppState>,
        shutting_down: Arc<std::sync::atomic::AtomicBool>,
        on_open_main: OpenMainCallback,
        on_close_popup: ClosePopupCallback,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let last_sig = PopupStateSig::from_state(state.read(cx));
        cx.observe(&state, |this, _, cx| {
            this.refresh_if_changed(cx);
        })
        .detach();
        cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.was_active = true;
            } else if this.was_active {
                this.was_active = false;
                (this.on_close_popup)(window, cx);
            }
        })
        .detach();
        Self {
            state,
            shutting_down,
            on_open_main,
            on_close_popup,
            last_sig,
            was_active: false,
        }
    }

    pub fn refresh_if_changed(&mut self, cx: &mut Context<Self>) {
        let next = PopupStateSig::from_state(self.state.read(cx));
        if self.last_sig != next {
            self.last_sig = next;
            cx.notify();
        }
    }
}

impl Render for TrayPopupView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
        let low_memory = s.settings["general"]["lowMemoryMode"]
            .as_bool()
            .unwrap_or(false);

        let down_rate = format_speed_locale(if running { s.traffic.down } else { 0 }, &locale);
        let up_rate = format_speed_locale(if running { s.traffic.up } else { 0 }, &locale);

        let profile_label = s
            .active_profile()
            .map(|pr| pr.name.clone())
            .unwrap_or_else(|| cx.t("dashboard", "noProfileSelected"));
        let profile_switcher =
            profile_switcher_items(&s.profiles_ui.items, s.profiles_ui.active_id.as_deref());

        let (dot_color, has_halo) = match status {
            VpnStatusKind::Tun => (p.success, true),
            VpnStatusKind::SysProxy => (p.info, true),
            VpnStatusKind::CoreOnly => (p.warning, true),
            VpnStatusKind::Starting => (p.warning, true),
            VpnStatusKind::Error => (p.destructive, false),
            VpnStatusKind::Disconnected => (p.muted_foreground, false),
        };
        let (status_ns, status_key) = status_i18n_key(status);
        let status_text = cx.t(status_ns, status_key);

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
        let selected_delay = if running {
            primary_group
                .as_ref()
                .and_then(|(_, now, _)| s.proxies_ui.nodes.get(now))
                .and_then(|node| node.delay)
                .filter(|&ms| ms > 0)
        } else {
            None
        };
        let group_label = primary_group
            .as_ref()
            .map(|(n, _, _)| n.clone())
            .unwrap_or_else(|| cx.t("dashboard", "proxyGroup"));
        // Render emoji spans directly while borrowing `&s.emoji_paths` (zero HashMap clones per frame!)
        let profile_title_el =
            render_emoji_text(&profile_label, &s.emoji_paths, 13.0).into_any_element();
        let group_label_el =
            render_emoji_text(&group_label, &s.emoji_paths, 11.0).into_any_element();

        let animate = !reduced_motion() && !low_memory;
        let stopping = busy && !matches!(status, VpnStatusKind::Starting);
        // Hidden warm popups replace their root with `EmptyView` (dropping the dot entity),
        // while visible hover popups use `SWP_NOACTIVATE` so `is_window_active()` can be false.
        let animate_ripple = animate && (has_halo || busy);
        let status_dot_el = render_vpn_status_dot(
            dot_color,
            has_halo,
            animate_ripple,
            busy,
            stopping,
            window,
            cx,
        )
        .into_any_element();

        let routing_val = if tun {
            "tun"
        } else if sys_proxy {
            "sysproxy"
        } else {
            "off"
        };

        div()
            .size_full()
            .overflow_hidden()
            .bg(p.background)
            .text_color(p.foreground)
            .border_1()
            .border_color(qzyrium_gpui::components::card_border_color(&p))
            .rounded(px(TRAY_POPUP_RADIUS))
            .px(px(9.0))
            .py(px(8.0))
            .flex()
            .flex_col()
            .gap(px(7.0))
            .child(self.render_header(
                &p,
                sections::HeaderViewProps {
                    profile_title_el,
                    profile_switcher,
                    busy,
                    status_dot_el,
                    status_text,
                    power_visual,
                    animate,
                },
                cx,
            ))
            .child(self.render_controls(
                &p,
                busy,
                routing_val,
                mode,
                group_label_el,
                primary_group,
                selected_delay,
                cx,
            ))
            .child(self.render_footer(&p, busy, running, down_rate, up_rate, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::{profile_switcher_items, status_i18n_key};
    use qzyrium_core::{ProfileItem, VpnStatusKind};

    #[test]
    fn status_i18n_key_matches_sidebar_keys() {
        assert_eq!(
            status_i18n_key(VpnStatusKind::Starting),
            ("common", "vpnStarting")
        );
        assert_eq!(
            status_i18n_key(VpnStatusKind::Error),
            ("common", "vpnError")
        );
        assert_eq!(status_i18n_key(VpnStatusKind::Tun), ("common", "tunMode"));
        assert_eq!(
            status_i18n_key(VpnStatusKind::SysProxy),
            ("common", "systemProxy")
        );
        assert_eq!(
            status_i18n_key(VpnStatusKind::CoreOnly),
            ("dashboard", "coreRunningState")
        );
        assert_eq!(
            status_i18n_key(VpnStatusKind::Disconnected),
            ("common", "disconnected")
        );
    }

    fn make_profile(id: &str, name: &str) -> ProfileItem {
        ProfileItem {
            id: id.to_string(),
            name: name.to_string(),
            profile_type: "remote".to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn profile_switcher_returns_none_for_zero_or_one_profile() {
        assert_eq!(profile_switcher_items(&[], None), None);
        assert_eq!(profile_switcher_items(&[], Some("p1")), None);
        assert_eq!(
            profile_switcher_items(&[make_profile("p1", "Primary")], Some("p1")),
            None
        );
    }

    #[test]
    fn profile_switcher_uses_valid_active_id_for_multiple_profiles() {
        let items = vec![
            make_profile("p1", "Alpha"),
            make_profile("p2", "Beta"),
            make_profile("p3", "Gamma"),
        ];
        assert_eq!(
            profile_switcher_items(&items, Some("p2")),
            Some((
                "p2".to_string(),
                vec![
                    ("p1".to_string(), "Alpha".to_string()),
                    ("p2".to_string(), "Beta".to_string()),
                    ("p3".to_string(), "Gamma".to_string()),
                ],
            ))
        );
    }

    #[test]
    fn profile_switcher_leaves_selection_empty_when_active_missing_or_stale() {
        let items = vec![make_profile("p1", "Alpha"), make_profile("p2", "Beta")];
        let expected = Some((
            String::new(),
            vec![
                ("p1".to_string(), "Alpha".to_string()),
                ("p2".to_string(), "Beta".to_string()),
            ],
        ));
        assert_eq!(profile_switcher_items(&items, None), expected);
        assert_eq!(profile_switcher_items(&items, Some("deleted-id")), expected);
    }
}
