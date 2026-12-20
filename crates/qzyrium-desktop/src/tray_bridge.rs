use crate::tray_popup;
use crate::window::{self, UiWindowCmd};
use qzyrium_core::{VpnMode, VpnStatusKind};
use qzyrium_desktop::{TrayAction, TrayController};
use qzyrium_gpui::format::format_speed_locale;
use qzyrium_gpui::i18n::ActiveI18n;
use qzyrium_gpui::{AppState, CoreState, TunnelMode};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

fn spawn_tray_event_handler(
    mut tray_rx: tokio::sync::mpsc::UnboundedReceiver<TrayAction>,
    state_entity: gpui::Entity<AppState>,
    shutdown_flag: Arc<AtomicBool>,
    ui_cmd_tx: tokio::sync::mpsc::UnboundedSender<UiWindowCmd>,
    cx: &mut gpui::App,
) {
    // Instant tray hover/click/menu handler matching Electron TrayService.ts 1-to-1
    cx.spawn(async move |cx| {
        while let Some(action) = tray_rx.recv().await {
            match action {
                TrayAction::HidePopup => {
                    let _ = ui_cmd_tx.send(UiWindowCmd::HidePopup);
                }
                TrayAction::Open => {
                    let _ = ui_cmd_tx.send(UiWindowCmd::OpenMain(None));
                }
                TrayAction::HoverEnter {
                    x,
                    y,
                    width,
                    height,
                } => {
                    let _ = ui_cmd_tx.send(UiWindowCmd::HoverEnter {
                        x,
                        y,
                        width,
                        height,
                    });
                }
                TrayAction::ToggleVpn => {
                    state_entity.update(cx, |s, cx| s.toggle_kernel(cx));
                }
                TrayAction::RestartCore => {
                    state_entity.update(cx, |s, cx| s.restart_kernel(cx));
                }
                TrayAction::EnterCoreOnly => {
                    let _ = ui_cmd_tx.send(UiWindowCmd::EnterHeadless);
                }
                TrayAction::SetRoutingOff => {
                    state_entity.update(cx, |s, cx| s.set_connection_routing("off", cx));
                }
                TrayAction::SetRoutingProxy => {
                    state_entity.update(cx, |s, cx| s.set_connection_routing("sysproxy", cx));
                }
                TrayAction::SetRoutingTun => {
                    state_entity.update(cx, |s, cx| s.set_connection_routing("tun", cx));
                }
                TrayAction::SetMode(m) => {
                    let tm = match m {
                        VpnMode::Global => TunnelMode::Global,
                        VpnMode::Direct => TunnelMode::Direct,
                        VpnMode::Rule => TunnelMode::Rule,
                    };
                    state_entity.update(cx, |s, cx| s.update_mode(tm, cx));
                }
                TrayAction::SelectProfile(id) => {
                    state_entity.update(cx, |s, cx| s.activate_profile(id, cx));
                }
                TrayAction::SelectProxy(group, node) => {
                    state_entity.update(cx, |s, cx| s.select_proxy(group, node, cx));
                }
                TrayAction::Quit => {
                    cx.update(|cx| window::quit_all_windows(None, &shutdown_flag, cx));
                    return;
                }
            }
        }
    })
    .detach();
}

#[derive(PartialEq, Eq)]
struct TrayCoreSig {
    status: VpnStatusKind,
    running: bool,
    tun: bool,
    sys_proxy: bool,
    mode: TunnelMode,
    locale: String,
    prof_name: String,
    hover_setting: bool,
}

struct TraySyncState {
    tray_ctrl: TrayController,
    last_core_sig: Option<TrayCoreSig>,
    last_proxies_ver: u64,
    last_profile_sig: (usize, Option<String>, TunnelMode, String),
}

impl TraySyncState {
    fn sync(
        &mut self,
        s: &AppState,
        locale: &str,
        force_tooltip: bool,
        tooltip_active_tx: &tokio::sync::watch::Sender<bool>,
    ) {
        let status = s.vpn_status_kind();
        let running = s.core_status == CoreState::Running;
        let prof_name = s
            .active_profile()
            .map(|p| p.name.as_str())
            .unwrap_or(qzyrium_desktop::PRODUCT_NAME);
        let hover_setting = s.settings["general"]["trayHoverMode"]
            .as_str()
            .unwrap_or("window")
            == "window";
        let hover_window_enabled = cfg!(windows) && hover_setting;

        // Only run the 5s speed-tooltip timer when core is running AND native tooltip is used.
        let need_speed_timer = running && !hover_window_enabled;
        tooltip_active_tx.send_if_modified(|cur| {
            if *cur != need_speed_timer {
                *cur = need_speed_timer;
                true
            } else {
                false
            }
        });

        let core_changed = match &self.last_core_sig {
            Some(prev) => {
                prev.status != status
                    || prev.running != running
                    || prev.tun != s.tun_enabled
                    || prev.sys_proxy != s.sys_proxy_enabled
                    || prev.mode != s.mode
                    || prev.locale != locale
                    || prev.prof_name != prof_name
                    || prev.hover_setting != hover_setting
            }
            None => true,
        };

        if core_changed || (force_tooltip && need_speed_timer) {
            if core_changed {
                self.tray_ctrl.set_hover_window_enabled(hover_setting);
                self.last_core_sig = Some(TrayCoreSig {
                    status,
                    running,
                    tun: s.tun_enabled,
                    sys_proxy: s.sys_proxy_enabled,
                    mode: s.mode,
                    locale: locale.to_string(),
                    prof_name: prof_name.to_string(),
                    hover_setting,
                });
            }
            let tooltip = if running {
                format!(
                    "Qzyrium - Clash (Blaze) — {}\n↓ {}  ↑ {}",
                    prof_name,
                    format_speed_locale(s.traffic.down, locale),
                    format_speed_locale(s.traffic.up, locale)
                )
            } else {
                format!("Qzyrium - Clash (Blaze) — {}", prof_name)
            };
            self.tray_ctrl.sync_state(
                status,
                s.tun_enabled,
                s.sys_proxy_enabled,
                s.mode.to_vpn_mode(),
                locale,
                &tooltip,
            );
        }

        let prof_sig_changed = self.last_proxies_ver != s.proxies_version
            || self.last_profile_sig.0 != s.profiles_ui.items.len()
            || self.last_profile_sig.1 != s.profiles_ui.active_id
            || self.last_profile_sig.2 != s.mode
            || self.last_profile_sig.3 != prof_name;
        if prof_sig_changed {
            self.last_proxies_ver = s.proxies_version;
            self.last_profile_sig = (
                s.profiles_ui.items.len(),
                s.profiles_ui.active_id.clone(),
                s.mode,
                prof_name.to_string(),
            );
            let prof_items: Vec<(String, String, bool)> = s
                .profiles_ui
                .items
                .iter()
                .map(|p| {
                    (
                        p.id.clone(),
                        p.name.clone(),
                        s.profiles_ui.active_id.as_deref() == Some(p.id.as_str()),
                    )
                })
                .collect();
            let primary_group =
                tray_popup::primary_selector_group(&s.proxies_ui.groups, s.mode).map(|g| {
                    let nodes: Vec<(String, bool)> =
                        g.all.iter().map(|n| (n.clone(), n == &g.now)).collect();
                    (g.name.clone(), nodes)
                });
            let pg_ref = primary_group
                .as_ref()
                .map(|(name, nodes)| (name.as_str(), nodes.as_slice()));
            self.tray_ctrl.sync_dynamic_submenus(&prof_items, pg_ref);
        }
    }
}

fn spawn_tray_state_sync(
    tray_ctrl: TrayController,
    state_entity: gpui::Entity<AppState>,
    tokio_handle: &tokio::runtime::Handle,
    cx: &mut gpui::App,
) {
    // Reactive icon/radio/mode/profile/proxy-submenu sync driven by `cx.observe` (0 idle wakeups
    // when stopped or in Windows hover-window mode), plus a 5s speed-tooltip timer ONLY when
    // `core_status == Running && !hover_window_enabled`.
    let (tooltip_active_tx, mut tooltip_active_rx) = tokio::sync::watch::channel(false);
    let (tooltip_tick_tx, mut tooltip_tick_rx) = tokio::sync::mpsc::channel::<()>(1);

    let sync_state = Rc::new(RefCell::new(TraySyncState {
        tray_ctrl,
        last_core_sig: None,
        last_proxies_ver: u64::MAX,
        last_profile_sig: (usize::MAX, None, TunnelMode::Rule, String::new()),
    }));

    // Initial synchronous sync
    {
        let locale = cx.locale().to_string();
        let s = state_entity.read(cx);
        sync_state
            .borrow_mut()
            .sync(s, &locale, false, &tooltip_active_tx);
    }

    // Reactive observer on AppState changes
    {
        let sync_obs = sync_state.clone();
        let tx_obs = tooltip_active_tx.clone();
        cx.observe(&state_entity, move |entity, cx| {
            let locale = cx.locale().to_string();
            let s = entity.read(cx);
            sync_obs.borrow_mut().sync(s, &locale, false, &tx_obs);
        })
        .detach();
    }

    // 5s speed-tooltip timer (parked on `tooltip_active_rx.changed()` whenever inactive)
    tokio_handle.spawn(async move {
        loop {
            loop {
                if *tooltip_active_rx.borrow_and_update() {
                    break;
                }
                if tooltip_active_rx.changed().await.is_err() {
                    return;
                }
            }
            tokio::select! {
                res = tooltip_active_rx.changed() => {
                    if res.is_err() {
                        return;
                    }
                }
                _ = tokio::time::sleep(Duration::from_secs(5)) => {
                    if *tooltip_active_rx.borrow() {
                        let _ = tooltip_tick_tx.try_send(());
                    }
                }
            }
        }
    });

    cx.spawn(async move |cx| {
        while tooltip_tick_rx.recv().await.is_some() {
            cx.update(|cx| {
                let locale = cx.locale().to_string();
                let s = state_entity.read(cx);
                sync_state
                    .borrow_mut()
                    .sync(s, &locale, true, &tooltip_active_tx);
            });
        }
    })
    .detach();
}

/// Wire the OS system tray controller to GPUI `AppState` and `UiWindowCmd`.
pub(crate) fn spawn_tray_bridge(
    mut tray_ctrl: TrayController,
    state_entity: gpui::Entity<AppState>,
    tokio_handle: &tokio::runtime::Handle,
    shutdown_flag: Arc<AtomicBool>,
    ui_cmd_tx: tokio::sync::mpsc::UnboundedSender<UiWindowCmd>,
    cx: &mut gpui::App,
) {
    let init_hover_mode = state_entity.read(cx).settings["general"]["trayHoverMode"]
        .as_str()
        .unwrap_or("window")
        .to_string();
    tray_ctrl.set_hover_window_enabled(init_hover_mode == "window");

    let tray_rx = tray_ctrl.start_event_channel();
    spawn_tray_event_handler(tray_rx, state_entity.clone(), shutdown_flag, ui_cmd_tx, cx);
    spawn_tray_state_sync(tray_ctrl, state_entity, tokio_handle, cx);
}
