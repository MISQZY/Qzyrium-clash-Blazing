#[cfg(windows)]
use crate::win_sys;
use crate::window::UiWindowCmd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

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


pub(super) fn spawn_session_and_sleep_watcher(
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


pub(super) fn spawn_window_auto_release(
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
