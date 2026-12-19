use crate::hooks::CoreEpoch;
use crate::hooks::DesktopBridgeHooks;
#[cfg(windows)]
use crate::win_sys;
use crate::window::UiWindowCmd;
use qzyrium_core::{LogMessage, MihomoApiClient, TrafficSample};
use std::sync::Arc;
use std::time::Duration;
use tracing::error;

/// Event-driven `/traffic` WebSocket stream for BOTH local Mihomo and Qzyrium TUN Service
/// (zero idle polling; immediately reconnects when secret/port rotates or mode switches).
pub(crate) fn spawn_traffic_ws(
    tokio_handle: &tokio::runtime::Handle,
    api_client: &Arc<MihomoApiClient>,
    mut core_epoch_rx: tokio::sync::watch::Receiver<Option<CoreEpoch>>,
    traffic_tx: tokio::sync::mpsc::Sender<TrafficSample>,
) {
    let api = api_client.clone();
    tokio_handle.spawn(async move {
        let mut backoff = Duration::from_secs(1);
        loop {
            while core_epoch_rx.borrow().is_none() {
                if core_epoch_rx.changed().await.is_err() {
                    return;
                }
            }
            // Mark current epoch as seen so subsequent changes wake `changed()` inside select!
            let _ = *core_epoch_rx.borrow_and_update();
            let mut url = format!("{}/traffic", api.ws_url());
            if let Some(sec) = api.secret() {
                if !sec.is_empty() {
                    url.push_str(&format!("?token={}", urlencoding::encode(&sec)));
                }
            }
            let mut epoch_changed = false;
            let connect_res = tokio::select! {
                changed = core_epoch_rx.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    epoch_changed = true;
                    None
                }
                res = tokio::time::timeout(Duration::from_secs(5), tokio_tungstenite::connect_async(&url)) => {
                    res.ok().and_then(|r| r.ok())
                }
            };
            if let Some((mut ws, _)) = connect_res {
                use futures_util::{SinkExt, StreamExt};
                use tokio_tungstenite::tungstenite::Message;
                backoff = Duration::from_secs(1);
                loop {
                    tokio::select! {
                        changed = core_epoch_rx.changed() => {
                            if changed.is_err() {
                                return;
                            }
                            epoch_changed = true;
                            break;
                        }
                        frame = ws.next() => {
                            match frame {
                                Some(Ok(Message::Text(text))) => {
                                    if let Ok(sample) = serde_json::from_str::<TrafficSample>(&text) {
                                        if traffic_tx.send(sample).await.is_err() {
                                            return;
                                        }
                                    }
                                }
                                Some(Ok(Message::Ping(payload))) => {
                                    let _ = ws.send(Message::Pong(payload)).await;
                                }
                                Some(Ok(Message::Pong(_) | Message::Binary(_) | Message::Frame(_))) => {}
                                Some(Ok(Message::Close(_)) | Err(_)) | None => break,
                            }
                        }
                    }
                }
            }
            if epoch_changed {
                backoff = Duration::from_secs(1);
                continue;
            }
            tokio::select! {
                changed = core_epoch_rx.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    backoff = Duration::from_secs(1);
                }
                _ = tokio::time::sleep(backoff) => {
                    backoff = (backoff * 2).min(Duration::from_secs(6));
                }
            }
        }
    });
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn spawn_ui_monitors(
    state_entity: &gpui::Entity<qzyrium_gpui::AppState>,
    tokio_handle: &tokio::runtime::Handle,
    monitor: Arc<DesktopBridgeHooks>,
    mut traffic_rx: tokio::sync::mpsc::Receiver<TrafficSample>,
    mut log_rx: tokio::sync::mpsc::Receiver<LogMessage>,
    mut core_only_rx: tokio::sync::mpsc::UnboundedReceiver<()>,
    ui_cmd_tx: &tokio::sync::mpsc::UnboundedSender<UiWindowCmd>,
    main_window_alive: &Arc<std::sync::atomic::AtomicBool>,
    cx: &mut gpui::App,
) {
    // Traffic stream consumer — ignores samples while core is stopped so external Mihomo traffic never leaks into Dashboard
    {
        let st_t = state_entity.clone();
        cx.spawn(async move |cx| {
            while let Some(sample) = traffic_rx.recv().await {
                st_t.update(cx, |s, cx| {
                    if s.core_status != qzyrium_gpui::CoreState::Running {
                        return;
                    }
                    s.session_upload += sample.up;
                    s.session_download += sample.down;
                    s.traffic = sample;
                    if !s.view_suspended && s.active_tab == qzyrium_gpui::NavTab::Dashboard {
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    // Batched logs stream consumer (drains bursts every 150ms; only notifies on Logs tab)
    {
        let st_l = state_entity.clone();
        cx.spawn(async move |cx| {
            while let Some(first) = log_rx.recv().await {
                let mut batch = Vec::with_capacity(64);
                batch.push(first);
                cx.background_executor()
                    .timer(Duration::from_millis(150))
                    .await;
                while let Ok(more) = log_rx.try_recv() {
                    batch.push(more);
                    if batch.len() >= 256 {
                        break;
                    }
                }
                st_l.update(cx, |s, cx| s.push_log_batch(batch, cx));
            }
        })
        .detach();
    }

    // Observe the owned process on every tab, independently of API polling.
    // Never interpret a deliberate restart during update/reload as a crash.
    {
        let state = state_entity.clone();
        let rt = tokio_handle.clone();
        cx.spawn(async move |cx| loop {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            let watching = state.update(cx, |s, _| {
                !s.busy && s.core_status == qzyrium_gpui::CoreState::Running
            });
            if !watching {
                continue;
            }
            let hooks = monitor.clone();
            let exited = rt
                .spawn(async move {
                    let Ok(_guard) = hooks.operation.try_lock() else {
                        return false;
                    };
                    if hooks.is_any_core_running().await {
                        return false;
                    }
                    if let Err(e) = hooks.clear_proxy().await {
                        error!("Failed to restore proxy after core exited: {e}");
                    }
                    true
                })
                .await
                .unwrap_or(false);
            if exited {
                state.update(cx, |s, cx| {
                    if !s.busy {
                        s.core_exited(cx);
                    }
                });
            }
        })
        .detach();
    }

    // 1-second timer for live Session Duration + OS sleep/resume detection (`reconnectAfterSleep`)
    {
        let st_tick = state_entity.clone();
        cx.spawn(async move |cx| {
            #[cfg(windows)]
            let (mut last_total_ms, mut last_awake_ms) = win_sys::sleep_clock_pair();
            #[cfg(not(windows))]
            let (mut last_wall, mut last_mono) =
                (std::time::SystemTime::now(), std::time::Instant::now());
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                #[cfg(windows)]
                let woke_from_sleep = {
                    let (now_total, now_awake) = win_sys::sleep_clock_pair();
                    let d_total = now_total.saturating_sub(last_total_ms);
                    let d_awake = now_awake.saturating_sub(last_awake_ms);
                    last_total_ms = now_total;
                    last_awake_ms = now_awake;
                    d_total > d_awake.saturating_add(15_000)
                };
                #[cfg(not(windows))]
                let woke_from_sleep = {
                    let now_wall = std::time::SystemTime::now();
                    let wall_dt = now_wall
                        .duration_since(last_wall)
                        .unwrap_or(Duration::from_secs(1));
                    let mono_dt = last_mono.elapsed();
                    last_wall = now_wall;
                    last_mono = std::time::Instant::now();
                    wall_dt > mono_dt + Duration::from_secs(15)
                };
                let resume_delay = st_tick.update(cx, |s, cx| {
                    if !s.view_suspended
                        && s.session_started_at.is_some()
                        && s.active_tab == qzyrium_gpui::NavTab::Dashboard
                    {
                        cx.notify();
                    }
                    if woke_from_sleep
                        && s.core_status == qzyrium_gpui::CoreState::Running
                        && !s.busy
                        && s.settings["general"]["reconnectAfterSleep"]
                            .as_bool()
                            .unwrap_or(false)
                    {
                        Some(
                            s.settings["general"]["resumeDelaySeconds"]
                                .as_u64()
                                .unwrap_or(5)
                                .clamp(0, 30),
                        )
                    } else {
                        None
                    }
                });

                if let Some(delay_secs) = resume_delay {
                    let st_rec = st_tick.clone();
                    cx.spawn(async move |cx| {
                        if delay_secs > 0 {
                            cx.background_executor()
                                .timer(Duration::from_secs(delay_secs))
                                .await;
                        }
                        st_rec.update(cx, |s, cx| {
                            if s.core_status == qzyrium_gpui::CoreState::Running && !s.busy {
                                s.restart_kernel(cx);
                            }
                        });
                    })
                    .detach();
                }
            }
        })
        .detach();
    }

    // Startup & periodic remote profile updates (`updateProfilesOnStart` + `autoUpdateProfiles`)
    {
        let st_prof_upd = state_entity.clone();
        cx.spawn(async move |cx| {
            cx.background_executor().timer(Duration::from_secs(3)).await;
            let mut last_auto = std::time::Instant::now();
            let should_startup = st_prof_upd.update(cx, |s, _| {
                if !s.settings["general"]["updateProfilesOnStart"]
                    .as_bool()
                    .unwrap_or(false)
                {
                    return false;
                }
                let max_age_secs = s.settings["general"]["profileStartupMaxAgeHours"]
                    .as_u64()
                    .unwrap_or(24)
                    .saturating_mul(3600) as i64;
                let now_unix = chrono::Utc::now().timestamp();
                s.profiles_ui.items.iter().any(|p| {
                    let updated_secs = if p.updated_at > 10_000_000_000 {
                        p.updated_at / 1000
                    } else {
                        p.updated_at
                    };
                    p.url.as_deref().is_some_and(|u| !u.is_empty())
                        && (updated_secs <= 0 || now_unix - updated_secs >= max_age_secs)
                })
            });
            if should_startup {
                st_prof_upd.update(cx, |s, cx| s.update_all_profiles(cx));
                last_auto = std::time::Instant::now();
            }

            loop {
                cx.background_executor()
                    .timer(Duration::from_secs(60))
                    .await;
                let due = st_prof_upd.update(cx, |s, _| {
                    if !s.settings["general"]["autoUpdateProfiles"]
                        .as_bool()
                        .unwrap_or(false)
                    {
                        return false;
                    }
                    let interval_mins = s.settings["general"]["profileUpdateInterval"]
                        .as_u64()
                        .unwrap_or(60)
                        .clamp(5, 10080);
                    last_auto.elapsed() >= Duration::from_secs(interval_mins * 60)
                });
                if due {
                    last_auto = std::time::Instant::now();
                    st_prof_upd.update(cx, |s, cx| s.update_all_profiles(cx));
                }
            }
        })
        .detach();
    }

    // Adaptive connections polling (respects connectionInterval, pauses when hidden, active on Connections/Dashboard/SplitTunneling)
    {
        let st_c = state_entity.clone();
        cx.spawn(async move |cx| {
            let mut tick = 0u64;
            loop {
                let interval_ms = st_c.update(cx, |s, _| {
                    s.settings["general"]["connectionInterval"]
                        .as_u64()
                        .unwrap_or(2000)
                        .clamp(500, 15000)
                });
                cx.background_executor()
                    .timer(Duration::from_millis(interval_ms))
                    .await;
                tick += 1;
                st_c.update(cx, |s, cx| {
                    if s.core_status != qzyrium_gpui::CoreState::Running || s.view_suspended {
                        return;
                    }
                    let should_poll = match s.active_tab {
                        qzyrium_gpui::NavTab::Connections => true,
                        qzyrium_gpui::NavTab::Rules => s.split_tunnel_open,
                        qzyrium_gpui::NavTab::Dashboard => tick.is_multiple_of(2),
                        _ => false,
                    };
                    if should_poll {
                        s.fetch_connections(cx);
                    }
                });
            }
        })
        .detach();
    }

    // Handle programmatic "Enter Core-Only Mode" triggered from Settings UI
    {
        let cmd_co = ui_cmd_tx.clone();
        cx.spawn(async move |_cx| {
            while core_only_rx.recv().await.is_some() {
                let _ = cmd_co.send(UiWindowCmd::EnterHeadless);
            }
        })
        .detach();
    }

    // Auto-release window & detach GPU after N minutes hidden in tray (`autoReleaseWindow`)
    {
        let st_ar = state_entity.clone();
        let cmd_ar = ui_cmd_tx.clone();
        let main_alive_ar = main_window_alive.clone();
        cx.spawn(async move |cx| {
            let mut hidden_since: Option<std::time::Instant> = None;
            loop {
                cx.background_executor()
                    .timer(Duration::from_secs(15))
                    .await;
                let (suspended, enabled, mins) = st_ar.update(cx, |s, _| {
                    (
                        s.view_suspended,
                        s.settings["general"]["autoReleaseWindow"]
                            .as_bool()
                            .unwrap_or(true),
                        s.settings["general"]["autoReleaseWindowMinutes"]
                            .as_u64()
                            .unwrap_or(5)
                            .clamp(1, 240),
                    )
                });
                if suspended && enabled && main_alive_ar.load(std::sync::atomic::Ordering::SeqCst) {
                    let start = *hidden_since.get_or_insert_with(std::time::Instant::now);
                    if start.elapsed() >= Duration::from_secs(mins * 60) {
                        let _ = cmd_ar.send(UiWindowCmd::EnterHeadless);
                        hidden_since = None;
                    }
                } else {
                    hidden_since = None;
                }
            }
        })
        .detach();
    }
}
