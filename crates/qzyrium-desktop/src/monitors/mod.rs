mod core_watch;
mod polling;
mod session;

use crate::hooks::{CoreEpoch, DesktopBridgeHooks};
use crate::window::UiWindowCmd;
use crate::ws_client::{append_ws_token, spawn_epoch_ws_loop, WsControl};
use core_watch::spawn_core_exit_watcher;
use polling::{spawn_connections_poller, spawn_profile_auto_updater};
use qzyrium_core::{LogMessage, MihomoApiClient, TrafficSample};
use session::{spawn_session_and_sleep_watcher, spawn_window_auto_release};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

/// Returns whether the `/traffic` WebSocket should stay open:
/// needed while the main window is visible, while the tray hover popup is visible,
/// or while native tray tooltip speed updates are active (`!hover_window_enabled && has_tray`).
pub(crate) fn compute_traffic_needed(
    s: &qzyrium_gpui::AppState,
    popup_visible: bool,
    has_tray: bool,
) -> bool {
    let hover_window_enabled = cfg!(windows)
        && s.settings["general"]["trayHoverMode"]
            .as_str()
            .unwrap_or("window")
            == "window";
    !s.view_suspended || popup_visible || (!hover_window_enabled && has_tray)
}

/// Event-driven `/traffic` WebSocket stream for BOTH local Mihomo and Qzyrium TUN Service
/// (zero idle polling; closes cleanly when hidden in tray without tooltip need, and
/// immediately reconnects on restore, popup hover, or core secret/port/mode rotation).
pub(crate) fn spawn_traffic_ws(
    tokio_handle: &tokio::runtime::Handle,
    api_client: &Arc<MihomoApiClient>,
    core_epoch_rx: tokio::sync::watch::Receiver<Option<CoreEpoch>>,
    traffic_active_rx: tokio::sync::watch::Receiver<bool>,
    traffic_tx: tokio::sync::mpsc::Sender<TrafficSample>,
) {
    let api = api_client.clone();
    spawn_epoch_ws_loop(
        tokio_handle,
        core_epoch_rx,
        traffic_active_rx,
        |epoch| epoch.is_some(),
        move |_epoch| {
            let api = api.clone();
            async move {
                let mut url = format!("{}/traffic", api.ws_url());
                append_ws_token(&mut url, api.secret().as_deref(), false);
                Some(url)
            }
        },
        move |text| {
            let tx = traffic_tx.clone();
            async move {
                if let Ok(sample) = serde_json::from_str::<TrafficSample>(&text) {
                    if tx.send(sample).await.is_err() {
                        return WsControl::Stop;
                    }
                }
                WsControl::Continue
            }
        },
    );
}

fn spawn_traffic_consumer(
    state_entity: gpui::Entity<qzyrium_gpui::AppState>,
    mut traffic_rx: tokio::sync::mpsc::Receiver<TrafficSample>,
    cx: &mut gpui::App,
) {
    // Ignores samples while core is stopped so external Mihomo traffic never leaks into Dashboard
    cx.spawn(async move |cx| {
        while let Some(sample) = traffic_rx.recv().await {
            state_entity.update(cx, |s, cx| s.push_traffic_sample(sample, cx));
        }
    })
    .detach();
}

fn spawn_log_batch_consumer(
    state_entity: gpui::Entity<qzyrium_gpui::AppState>,
    mut log_rx: tokio::sync::mpsc::Receiver<LogMessage>,
    cx: &mut gpui::App,
) {
    // Batched logs stream consumer (drains bursts every 150ms, keeping the newest 512 tail items
    // so slow UI never builds an unbounded backlog; only notifies on visible Logs tab).
    const MAX_UI_BATCH: usize = 512;
    cx.spawn(async move |cx| {
        while let Some(first) = log_rx.recv().await {
            let mut batch = std::collections::VecDeque::with_capacity(64);
            batch.push_back(first);
            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
            while let Ok(more) = log_rx.try_recv() {
                if batch.len() >= MAX_UI_BATCH {
                    batch.pop_front();
                }
                batch.push_back(more);
            }
            let items: Vec<LogMessage> = batch.into_iter().collect();
            state_entity.update(cx, |s, cx| s.push_log_batch(items, cx));
        }
    })
    .detach();
}


fn spawn_core_only_forwarder(
    mut core_only_rx: tokio::sync::mpsc::UnboundedReceiver<()>,
    ui_cmd_tx: tokio::sync::mpsc::UnboundedSender<UiWindowCmd>,
    cx: &mut gpui::App,
) {
    // Handle programmatic "Enter Core-Only Mode" triggered from Settings UI
    cx.spawn(async move |_cx| {
        while core_only_rx.recv().await.is_some() {
            let _ = ui_cmd_tx.send(UiWindowCmd::EnterHeadless);
        }
    })
    .detach();
}


#[allow(clippy::too_many_arguments)]
pub(crate) fn spawn_ui_monitors(
    state_entity: &gpui::Entity<qzyrium_gpui::AppState>,
    tokio_handle: &tokio::runtime::Handle,
    monitor: Arc<DesktopBridgeHooks>,
    core_epoch_rx: tokio::sync::watch::Receiver<Option<CoreEpoch>>,
    traffic_rx: tokio::sync::mpsc::Receiver<TrafficSample>,
    log_rx: tokio::sync::mpsc::Receiver<LogMessage>,
    core_only_rx: tokio::sync::mpsc::UnboundedReceiver<()>,
    ui_cmd_tx: &tokio::sync::mpsc::UnboundedSender<UiWindowCmd>,
    main_window_alive: &Arc<AtomicBool>,
    cx: &mut gpui::App,
) {
    spawn_traffic_consumer(state_entity.clone(), traffic_rx, cx);
    spawn_log_batch_consumer(state_entity.clone(), log_rx, cx);
    spawn_core_exit_watcher(
        state_entity.clone(),
        tokio_handle.clone(),
        monitor,
        core_epoch_rx,
        cx,
    );
    spawn_session_and_sleep_watcher(state_entity.clone(), tokio_handle.clone(), cx);
    spawn_profile_auto_updater(state_entity.clone(), tokio_handle.clone(), cx);
    spawn_connections_poller(state_entity.clone(), tokio_handle.clone(), cx);
    spawn_core_only_forwarder(core_only_rx, ui_cmd_tx.clone(), cx);
    spawn_window_auto_release(
        state_entity.clone(),
        tokio_handle.clone(),
        ui_cmd_tx.clone(),
        main_window_alive.clone(),
        cx,
    );
}
