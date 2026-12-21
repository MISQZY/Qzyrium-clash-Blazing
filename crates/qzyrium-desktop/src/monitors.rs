use crate::hooks::{CoreEpoch, DesktopBridgeHooks};
#[cfg(windows)]
use crate::win_sys;
use crate::window::UiWindowCmd;
use crate::ws_client::{append_ws_token, spawn_epoch_ws_loop, WsControl};
use qzyrium_core::{LogMessage, MihomoApiClient, TrafficSample};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tracing::{error, warn};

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
            state_entity.update(cx, |s, cx| {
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

fn spawn_log_batch_consumer(
    state_entity: gpui::Entity<qzyrium_gpui::AppState>,
    mut log_rx: tokio::sync::mpsc::Receiver<LogMessage>,
    cx: &mut gpui::App,
) {
    // Batched logs stream consumer (drains bursts every 150ms; only notifies on visible Logs tab)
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
            state_entity.update(cx, |s, cx| s.push_log_batch(batch, cx));
        }
    })
    .detach();
}

fn spawn_core_exit_watcher(
    state_entity: gpui::Entity<qzyrium_gpui::AppState>,
    tokio_handle: tokio::runtime::Handle,
    monitor: Arc<DesktopBridgeHooks>,
    mut core_epoch_rx: tokio::sync::watch::Receiver<Option<CoreEpoch>>,
    cx: &mut gpui::App,
) {
    // Parks on `core_epoch_rx.changed()` with 0 wakeups while stopped.
    // While running, polls local supervisor every 2s (checking controller responsiveness
    // every 5 polls = ~10s, treating 3 consecutive failures as hung/dead) and Windows
    // TUN Service every 5s.
    let (exit_tx, mut exit_rx) = tokio::sync::mpsc::unbounded_channel::<()>();
    let monitor_bg = monitor.clone();
    let tokio_bg = tokio_handle.clone();
    tokio_handle.spawn(async move {
        let mut last_epoch_seq: Option<u64> = None;
        let mut poll_count = 0u32;
        let mut controller_failures = 0u32;

        loop {
            let cur_epoch = loop {
                if let Some(epoch) = *core_epoch_rx.borrow_and_update() {
                    if last_epoch_seq != Some(epoch.seq) {
                        last_epoch_seq = Some(epoch.seq);
                        poll_count = 0;
                        controller_failures = 0;
                    }
                    break epoch;
                }
                last_epoch_seq = None;
                poll_count = 0;
                controller_failures = 0;
                if core_epoch_rx.changed().await.is_err() {
                    return;
                }
            };

            #[cfg(windows)]
            let using_service = monitor_bg.using_service.load(Ordering::SeqCst);
            #[cfg(not(windows))]
            let using_service = false;

            let poll_interval = if using_service {
                Duration::from_secs(5)
            } else {
                Duration::from_secs(2)
            };

            tokio::select! {
                res = core_epoch_rx.changed() => {
                    if res.is_err() {
                        return;
                    }
                    continue;
                }
                _ = tokio::time::sleep(poll_interval) => {}
            }

            if *core_epoch_rx.borrow() != Some(cur_epoch) {
                continue;
            }
            {
                let Ok(_guard) = monitor_bg.operation.try_lock() else {
                    continue;
                };
                if *core_epoch_rx.borrow() != Some(cur_epoch) {
                    continue;
                }
                if !monitor_bg.is_any_core_running().await {
                    if let Err(e) = monitor_bg.clear_proxy().await {
                        error!("Failed to restore proxy after core exited: {e}");
                    }
                    if exit_tx.send(()).is_err() {
                        return;
                    }
                    continue;
                }
            }

            if !using_service {
                poll_count = poll_count.wrapping_add(1);
                if poll_count.is_multiple_of(5) {
                    let probe = tokio::time::timeout(
                        Duration::from_secs(2),
                        monitor_bg.api_client.get_version(),
                    )
                    .await;
                    if *core_epoch_rx.borrow() != Some(cur_epoch) {
                        poll_count = 0;
                        controller_failures = 0;
                        continue;
                    }
                    if monitor_bg.operation.try_lock().is_err() {
                        // Operation started while probing; ignore transient failure.
                        continue;
                    }
                    match probe {
                        Ok(Ok(_)) => {
                            controller_failures = 0;
                        }
                        _ => {
                            controller_failures = controller_failures.saturating_add(1);
                            warn!(
                                "Local Mihomo controller unresponsive ({controller_failures}/3)"
                            );
                            if controller_failures >= 3 {
                                let Ok(_guard) = monitor_bg.operation.try_lock() else {
                                    continue;
                                };
                                if *core_epoch_rx.borrow() != Some(cur_epoch) {
                                    controller_failures = 0;
                                    continue;
                                }
                                #[cfg(windows)]
                                if monitor_bg.using_service.load(Ordering::SeqCst) {
                                    controller_failures = 0;
                                    continue;
                                }
                                error!(
                                    "Local Mihomo controller unresponsive for 3 consecutive checks; treating core as hung"
                                );
                                controller_failures = 0;
                                poll_count = 0;
                                let _ = monitor_bg.core_epoch_tx.send(None);
                                if let Err(e) = monitor_bg.clear_proxy().await {
                                    error!("Failed to restore proxy after hung core: {e}");
                                }
                                if let Err(e) = monitor_bg
                                    .supervisor
                                    .stop_graceful(&monitor_bg.api_client)
                                    .await
                                {
                                    warn!("Failed to stop hung local core: {e}");
                                }
                                if exit_tx.send(()).is_err() {
                                    return;
                                }
                            }
                        }
                    }
                }
            }
        }
    });

    let pending_exit = Arc::new(AtomicBool::new(false));
    cx.spawn(async move |cx| {
        while exit_rx.recv().await.is_some() {
            pending_exit.store(true, Ordering::SeqCst);
            let mut deferred = false;
            loop {
                if !pending_exit.load(Ordering::SeqCst) {
                    break;
                }
                let action = state_entity.update(cx, |s, cx| {
                    if s.core_status != qzyrium_gpui::CoreState::Running {
                        pending_exit.store(false, Ordering::SeqCst);
                        return 0u8; // nothing to do
                    }
                    if s.busy {
                        return 1u8; // retry when no longer busy
                    }
                    if !deferred {
                        pending_exit.store(false, Ordering::SeqCst);
                        s.core_exited(cx);
                        return 0u8;
                    }
                    2u8 // deferred exit: re-verify core is still down before notifying
                });
                match action {
                    0 => break,
                    1 => {
                        deferred = true;
                        cx.background_executor()
                            .timer(Duration::from_millis(150))
                            .await;
                    }
                    _ => {
                        let (res_tx, res_rx) = tokio::sync::oneshot::channel();
                        let mon_check = monitor.clone();
                        tokio_bg.spawn(async move {
                            let still_running = mon_check.is_any_core_running().await;
                            let _ = res_tx.send(still_running);
                        });
                        let still_running = res_rx.await.unwrap_or(false);
                        pending_exit.store(false, Ordering::SeqCst);
                        if !still_running {
                            state_entity.update(cx, |s, cx| {
                                if !s.busy && s.core_status == qzyrium_gpui::CoreState::Running {
                                    s.core_exited(cx);
                                }
                            });
                        }
                        break;
                    }
                }
            }
        }
    })
    .detach();
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SessionWatcherMode {
    /// Visible Dashboard with active session: 1 Hz timer for live Session Duration (+ sleep check).
    DashboardTick1Hz,
    /// Hidden / non-Dashboard tab while running with `reconnectAfterSleep`: 10s sleep-jump poll.
    SleepPoll10s,
    /// Stopped or `!reconnectAfterSleep` without visible Dashboard session: parked (0 wakeups).
    Parked,
}

fn compute_session_watcher_mode(s: &qzyrium_gpui::AppState) -> SessionWatcherMode {
    if !s.view_suspended
        && s.active_tab == qzyrium_gpui::NavTab::Dashboard
        && s.session_started_at.is_some()
    {
        SessionWatcherMode::DashboardTick1Hz
    } else if s.core_status == qzyrium_gpui::CoreState::Running
        && s.settings["general"]["reconnectAfterSleep"]
            .as_bool()
            .unwrap_or(false)
    {
        SessionWatcherMode::SleepPoll10s
    } else {
        SessionWatcherMode::Parked
    }
}

fn spawn_session_and_sleep_watcher(
    state_entity: gpui::Entity<qzyrium_gpui::AppState>,
    tokio_handle: tokio::runtime::Handle,
    cx: &mut gpui::App,
) {
    let initial_mode = compute_session_watcher_mode(state_entity.read(cx));
    let (mode_tx, mut mode_rx) = tokio::sync::watch::channel(initial_mode);
    let (event_tx, mut event_rx) = tokio::sync::mpsc::channel::<(bool, bool)>(4);

    let mode_tx_obs = mode_tx;
    cx.observe(&state_entity, move |entity, cx| {
        let next = compute_session_watcher_mode(entity.read(cx));
        mode_tx_obs.send_if_modified(|cur| {
            if *cur != next {
                *cur = next;
                true
            } else {
                false
            }
        });
    })
    .detach();

    tokio_handle.spawn(async move {
        #[cfg(windows)]
        let (mut last_total_ms, mut last_awake_ms) = win_sys::sleep_clock_pair();
        #[cfg(not(windows))]
        let (mut last_wall, mut last_mono) = (std::time::SystemTime::now(), Instant::now());
        let mut was_parked = *mode_rx.borrow() == SessionWatcherMode::Parked;

        loop {
            let mode = *mode_rx.borrow_and_update();
            if mode == SessionWatcherMode::Parked {
                was_parked = true;
                if mode_rx.changed().await.is_err() {
                    return;
                }
                continue;
            }
            if was_parked {
                was_parked = false;
                #[cfg(windows)]
                {
                    let (t, a) = win_sys::sleep_clock_pair();
                    last_total_ms = t;
                    last_awake_ms = a;
                }
                #[cfg(not(windows))]
                {
                    last_wall = std::time::SystemTime::now();
                    last_mono = Instant::now();
                }
            }

            let interval = match mode {
                SessionWatcherMode::DashboardTick1Hz => Duration::from_secs(1),
                SessionWatcherMode::SleepPoll10s => Duration::from_secs(10),
                SessionWatcherMode::Parked => continue,
            };

            tokio::select! {
                res = mode_rx.changed() => {
                    if res.is_err() {
                        return;
                    }
                    continue;
                }
                _ = tokio::time::sleep(interval) => {}
            }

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
                    .unwrap_or(interval);
                let mono_dt = last_mono.elapsed();
                last_wall = now_wall;
                last_mono = Instant::now();
                wall_dt > mono_dt + Duration::from_secs(15)
            };

            let notify_dashboard = mode == SessionWatcherMode::DashboardTick1Hz;
            if (notify_dashboard || woke_from_sleep)
                && event_tx
                    .send((notify_dashboard, woke_from_sleep))
                    .await
                    .is_err()
            {
                return;
            }
        }
    });

    cx.spawn(async move |cx| {
        while let Some((notify_dashboard, woke_from_sleep)) = event_rx.recv().await {
            let resume_delay = state_entity.update(cx, |s, cx| {
                if notify_dashboard
                    && !s.view_suspended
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
                let st_rec = state_entity.clone();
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

fn compute_profile_auto_update_secs(s: &qzyrium_gpui::AppState) -> Option<u64> {
    if !s.settings["general"]["autoUpdateProfiles"]
        .as_bool()
        .unwrap_or(false)
    {
        return None;
    }
    let interval_mins = s.settings["general"]["profileUpdateInterval"]
        .as_u64()
        .unwrap_or(60)
        .clamp(5, 10080);
    Some(interval_mins * 60)
}

fn compute_profile_schedule_key(s: &qzyrium_gpui::AppState) -> (bool, Option<u32>, Vec<(String, Option<u32>, Option<u32>, Option<bool>, i64)>) {
    let loaded = s.initial_profiles_loaded;
    let global_mins = compute_profile_auto_update_secs(s).map(|secs| (secs / 60) as u32);
    let profiles = s
        .profiles_ui
        .items
        .iter()
        .filter(|p| p.profile_type == "remote")
        .map(|p| {
            (
                p.id.clone(),
                p.update_interval,
                p.server_interval,
                p.auto_update,
                p.updated_at,
            )
        })
        .collect();
    (loaded, global_mins, profiles)
}

fn spawn_profile_auto_updater(
    state_entity: gpui::Entity<qzyrium_gpui::AppState>,
    tokio_handle: tokio::runtime::Handle,
    cx: &mut gpui::App,
) {
    // Startup & periodic remote profile updates (`updateProfilesOnStart` + `autoUpdateProfiles`).
    // Waits until initial profiles are loaded before checking startup staleness, parks with 0 wakeups
    // when `autoUpdateProfiles` is disabled or no eligible remote profiles exist, and wakes at the
    // soonest profile's effective due time (respecting a 60s retry gap on failures).
    let initial_key = compute_profile_schedule_key(state_entity.read(cx));
    let (sched_tx, mut sched_rx) = tokio::sync::watch::channel(initial_key);
    let (due_tx, mut due_rx) = tokio::sync::mpsc::channel::<()>(1);
    let (startup_done_tx, startup_done_rx) = tokio::sync::oneshot::channel::<Instant>();
    let (loaded_tx, mut loaded_rx) = tokio::sync::watch::channel(state_entity.read(cx).initial_profiles_loaded);
    let state_for_poll = state_entity.clone();

    cx.observe(&state_entity, move |entity, cx| {
        let s = entity.read(cx);
        let next = compute_profile_schedule_key(s);
        let loaded = s.initial_profiles_loaded;
        sched_tx.send_if_modified(|cur| {
            if *cur != next {
                *cur = next;
                true
            } else {
                false
            }
        });
        loaded_tx.send_if_modified(|cur| {
            if *cur != loaded {
                *cur = loaded;
                true
            } else {
                false
            }
        });
    })
    .detach();

    tokio_handle.spawn(async move {
        const MIN_RETRY_GAP: Duration = Duration::from_secs(60);
        let mut last_attempt = startup_done_rx.await.unwrap_or_else(|_| Instant::now());
        loop {
            let (_loaded, global_mins_opt, _profiles) = sched_rx.borrow_and_update().clone();
            let Some(global_mins) = global_mins_opt else {
                if sched_rx.changed().await.is_err() {
                    return;
                }
                continue;
            };
            let now_unix = chrono::Utc::now().timestamp();
            let snapshot_delay = _profiles
                .iter()
                .filter(|(_, _, _, auto_upd, _)| *auto_upd != Some(false))
                .map(|(_, user_int, srv_int, _, updated_at)| {
                    let eff_mins = user_int
                        .filter(|&m| m > 0)
                        .or_else(|| srv_int.filter(|&m| m > 0))
                        .unwrap_or(global_mins);
                    let updated_secs = if *updated_at > 10_000_000_000 {
                        *updated_at / 1000
                    } else {
                        *updated_at
                    };
                    if updated_secs <= 0 {
                        0u64
                    } else {
                        let elapsed = now_unix.saturating_sub(updated_secs);
                        (i64::from(eff_mins) * 60).saturating_sub(elapsed).max(0) as u64
                    }
                })
                .min();
            let Some(delay_secs) = snapshot_delay else {
                if sched_rx.changed().await.is_err() {
                    return;
                }
                continue;
            };
            let mut wait = Duration::from_secs(delay_secs);
            let since_attempt = last_attempt.elapsed();
            if since_attempt < MIN_RETRY_GAP {
                wait = wait.max(MIN_RETRY_GAP.saturating_sub(since_attempt));
            }
            if wait.is_zero() {
                last_attempt = Instant::now();
                if due_tx.send(()).await.is_err() {
                    return;
                }
                continue;
            }
            let capped_wait = wait.min(Duration::from_secs(300));
            tokio::select! {
                res = sched_rx.changed() => {
                    if res.is_err() {
                        return;
                    }
                }
                _ = tokio::time::sleep(capped_wait) => {
                    if wait <= Duration::from_secs(300) {
                        last_attempt = Instant::now();
                        if due_tx.send(()).await.is_err() {
                            return;
                        }
                    }
                }
            }
        }
    });

    cx.spawn(async move |cx| {
        // Wait until initial profiles have actually loaded before running startup staleness check.
        while !*loaded_rx.borrow_and_update() {
            if loaded_rx.changed().await.is_err() {
                return;
            }
        }
        cx.background_executor().timer(Duration::from_secs(2)).await;
        let run_startup = state_for_poll.read_with(cx, |s, _| {
            s.settings["general"]["updateProfilesOnStart"]
                .as_bool()
                .unwrap_or(false)
        });
        if run_startup {
            state_for_poll.update(cx, |s, cx| s.update_startup_stale_profiles(cx));
        }
        let _ = startup_done_tx.send(Instant::now());

        while due_rx.recv().await.is_some() {
            state_for_poll.update(cx, |s, cx| {
                if compute_profile_auto_update_secs(s).is_some() {
                    s.update_stale_auto_profiles(cx);
                }
            });
        }
    })
    .detach();
}

fn compute_connections_poll_ms(s: &qzyrium_gpui::AppState) -> Option<u64> {
    if s.core_status != qzyrium_gpui::CoreState::Running || s.view_suspended {
        return None;
    }
    let base_ms = s.settings["general"]["connectionInterval"]
        .as_u64()
        .unwrap_or(2000)
        .clamp(500, 15000);
    match s.active_tab {
        qzyrium_gpui::NavTab::Connections if !s.connections_ui.paused => Some(base_ms),
        qzyrium_gpui::NavTab::Rules if s.split_tunnel_open => Some(base_ms),
        qzyrium_gpui::NavTab::Dashboard => Some(base_ms.saturating_mul(2)),
        _ => None,
    }
}

fn spawn_connections_poller(
    state_entity: gpui::Entity<qzyrium_gpui::AppState>,
    tokio_handle: tokio::runtime::Handle,
    cx: &mut gpui::App,
) {
    // Adaptive connections polling: parks with 0 wakeups when stopped, hidden, paused, or
    // on non-polling tabs, and wakes the UI thread only once per tick when active.
    let initial_ms = compute_connections_poll_ms(state_entity.read(cx));
    let (interval_tx, mut interval_rx) = tokio::sync::watch::channel(initial_ms);
    let (poll_tx, mut poll_rx) = tokio::sync::mpsc::channel::<()>(1);

    cx.observe(&state_entity, move |entity, cx| {
        let next = compute_connections_poll_ms(entity.read(cx));
        interval_tx.send_if_modified(|cur| {
            if *cur != next {
                *cur = next;
                true
            } else {
                false
            }
        });
    })
    .detach();

    tokio_handle.spawn(async move {
        loop {
            let Some(ms) = *interval_rx.borrow_and_update() else {
                if interval_rx.changed().await.is_err() {
                    return;
                }
                continue;
            };
            tokio::select! {
                res = interval_rx.changed() => {
                    if res.is_err() {
                        return;
                    }
                }
                _ = tokio::time::sleep(Duration::from_millis(ms)) => {
                    if interval_rx.borrow().is_some() {
                        let _ = poll_tx.try_send(());
                    }
                }
            }
        }
    });

    cx.spawn(async move |cx| {
        while poll_rx.recv().await.is_some() {
            state_entity.update(cx, |s, cx| {
                if compute_connections_poll_ms(s).is_some() {
                    s.fetch_connections(cx);
                }
            });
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

fn compute_auto_release_secs(
    s: &qzyrium_gpui::AppState,
    main_window_alive: &AtomicBool,
) -> Option<u64> {
    let enabled = s.settings["general"]["autoReleaseWindow"]
        .as_bool()
        .unwrap_or(true);
    if s.view_suspended && enabled && main_window_alive.load(Ordering::SeqCst) {
        let mins = s.settings["general"]["autoReleaseWindowMinutes"]
            .as_u64()
            .unwrap_or(5)
            .clamp(1, 240);
        Some(mins * 60)
    } else {
        None
    }
}

fn spawn_window_auto_release(
    state_entity: gpui::Entity<qzyrium_gpui::AppState>,
    tokio_handle: tokio::runtime::Handle,
    ui_cmd_tx: tokio::sync::mpsc::UnboundedSender<UiWindowCmd>,
    main_window_alive: Arc<AtomicBool>,
    cx: &mut gpui::App,
) {
    // Auto-release window & detach GPU after N minutes hidden in tray (`autoReleaseWindow`).
    // Parks with 0 wakeups whenever window is visible, feature is disabled, or already headless.
    let initial_secs = compute_auto_release_secs(state_entity.read(cx), &main_window_alive);
    let (secs_tx, mut secs_rx) = tokio::sync::watch::channel(initial_secs);
    let alive_obs = main_window_alive.clone();

    cx.observe(&state_entity, move |entity, cx| {
        let next = compute_auto_release_secs(entity.read(cx), &alive_obs);
        secs_tx.send_if_modified(|cur| {
            if *cur != next {
                *cur = next;
                true
            } else {
                false
            }
        });
    })
    .detach();

    tokio_handle.spawn(async move {
        let mut hidden_since: Option<Instant> = None;
        loop {
            let Some(target_secs) = *secs_rx.borrow_and_update() else {
                hidden_since = None;
                if secs_rx.changed().await.is_err() {
                    return;
                }
                continue;
            };
            if !main_window_alive.load(Ordering::SeqCst) {
                hidden_since = None;
                if secs_rx.changed().await.is_err() {
                    return;
                }
                continue;
            }
            let start = *hidden_since.get_or_insert_with(Instant::now);
            let target = Duration::from_secs(target_secs);
            let elapsed = start.elapsed();
            if elapsed >= target {
                if main_window_alive.load(Ordering::SeqCst) {
                    let _ = ui_cmd_tx.send(UiWindowCmd::EnterHeadless);
                }
                hidden_since = None;
                // Wait for the next suspend cycle (restore -> suspend) before re-arming.
                if secs_rx.changed().await.is_err() {
                    return;
                }
                continue;
            }
            let remaining = target.saturating_sub(elapsed);
            tokio::select! {
                res = secs_rx.changed() => {
                    if res.is_err() {
                        return;
                    }
                }
                _ = tokio::time::sleep(remaining) => {}
            }
        }
    });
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
