use crate::tray_popup;
use crate::window::{self, UiWindowCmd};
use qzyrium_core::VpnMode;
use qzyrium_desktop::{TrayAction, TrayController};
use qzyrium_gpui::format::format_speed_locale;
use qzyrium_gpui::i18n::ActiveI18n;
use qzyrium_gpui::{AppState, TunnelMode};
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

fn spawn_tray_state_sync(
    mut tray_ctrl: TrayController,
    state_entity: gpui::Entity<AppState>,
    cx: &mut gpui::App,
) {
    // State-diffed tray icon/radio/tooltip/submenus sync every 2s
    cx.spawn(async move |cx| {
        let mut last_proxies_ver: u64 = u64::MAX;
        let mut last_profile_sig: (usize, Option<String>, TunnelMode) =
            (usize::MAX, None, TunnelMode::Rule);
        loop {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            state_entity.update(cx, |s, cx| {
                let status = s.vpn_status_kind();
                let prof = s
                    .active_profile()
                    .map(|p| p.name.as_str())
                    .unwrap_or(qzyrium_desktop::PRODUCT_NAME);
                let locale = cx.locale().to_string();
                let hover_mode = s.settings["general"]["trayHoverMode"]
                    .as_str()
                    .unwrap_or("window");
                tray_ctrl.set_hover_window_enabled(hover_mode == "window");

                let tooltip = if s.core_status == qzyrium_gpui::CoreState::Running {
                    format!(
                        "Qzyrium - Clash (Blaze) — {}\n↓ {}  ↑ {}",
                        prof,
                        format_speed_locale(s.traffic.down, &locale),
                        format_speed_locale(s.traffic.up, &locale)
                    )
                } else {
                    format!("Qzyrium - Clash (Blaze) — {}", prof)
                };
                tray_ctrl.sync_state(
                    status,
                    s.tun_enabled,
                    s.sys_proxy_enabled,
                    s.mode.to_vpn_mode(),
                    &locale,
                    &tooltip,
                );

                let prof_sig = (
                    s.profiles_ui.items.len(),
                    s.profiles_ui.active_id.clone(),
                    s.mode,
                );
                if s.proxies_version != last_proxies_ver || prof_sig != last_profile_sig {
                    last_proxies_ver = s.proxies_version;
                    last_profile_sig = prof_sig;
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
                    tray_ctrl.sync_dynamic_submenus(&prof_items, pg_ref);
                }
            });
        }
    })
    .detach();
}

/// Wire the OS system tray controller to GPUI `AppState` and `UiWindowCmd`.
pub(crate) fn spawn_tray_bridge(
    mut tray_ctrl: TrayController,
    state_entity: gpui::Entity<AppState>,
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
    spawn_tray_state_sync(tray_ctrl, state_entity, cx);
}
