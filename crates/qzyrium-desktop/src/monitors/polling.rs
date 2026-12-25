use std::time::{Duration, Instant};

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

type ProfileScheduleEntry = (String, Option<u32>, Option<u32>, Option<bool>, i64);
type ProfileScheduleKey = (bool, Option<u32>, Vec<ProfileScheduleEntry>);

fn compute_profile_schedule_key(s: &qzyrium_gpui::AppState) -> ProfileScheduleKey {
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

pub(super) fn spawn_profile_auto_updater(
    state_entity: gpui::Entity<qzyrium_gpui::AppState>,
    tokio_handle: tokio::runtime::Handle,
    cx: &mut gpui::App,
) {
    // Startup & periodic remote profile updates (`updateProfilesOnStart` + `autoUpdateProfiles`).
    // Waits until initial profiles are loaded before checking startup staleness, parks with 0 wakeups
    // when `autoUpdateProfiles` is disabled or no eligible remote profiles exist, and wakes at the
    // soonest profile's effective due time (respecting a 60s retry gap on failures).
    let (initial_key, mut last_sched_ver) = {
        let s = state_entity.read(cx);
        (
            compute_profile_schedule_key(s),
            (
                s.settings_version(),
                s.profiles_version,
                s.initial_profiles_loaded,
            ),
        )
    };
    let (sched_tx, mut sched_rx) = tokio::sync::watch::channel(initial_key);
    let (due_tx, mut due_rx) = tokio::sync::mpsc::channel::<()>(1);
    let (startup_done_tx, startup_done_rx) = tokio::sync::oneshot::channel::<Instant>();
    let (loaded_tx, mut loaded_rx) = tokio::sync::watch::channel(last_sched_ver.2);
    let state_for_poll = state_entity.clone();

    cx.observe(&state_entity, move |entity, cx| {
        let s = entity.read(cx);
        let ver = (
            s.settings_version(),
            s.profiles_version,
            s.initial_profiles_loaded,
        );
        if ver == last_sched_ver {
            return;
        }
        last_sched_ver = ver;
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
    if s.core_status != qzyrium_gpui::CoreState::Running || s.is_view_inactive() {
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

pub(super) fn spawn_connections_poller(
    state_entity: gpui::Entity<qzyrium_gpui::AppState>,
    tokio_handle: tokio::runtime::Handle,
    cx: &mut gpui::App,
) {
    // Adaptive connections polling: parks with 0 wakeups when stopped, hidden, paused, or
    // on non-polling tabs, and wakes the UI thread only once per tick when active.
    let (initial_ms, mut last_poll_key) = {
        let s = state_entity.read(cx);
        (
            compute_connections_poll_ms(s),
            (
                s.core_status,
                s.is_view_inactive(),
                s.active_tab,
                s.connections_ui.paused,
                s.split_tunnel_open,
                s.settings_version(),
            ),
        )
    };
    let (interval_tx, mut interval_rx) = tokio::sync::watch::channel(initial_ms);
    let (poll_tx, mut poll_rx) = tokio::sync::mpsc::channel::<()>(1);

    cx.observe(&state_entity, move |entity, cx| {
        let s = entity.read(cx);
        let key = (
            s.core_status,
            s.is_view_inactive(),
            s.active_tab,
            s.connections_ui.paused,
            s.split_tunnel_open,
            s.settings_version(),
        );
        if key == last_poll_key {
            return;
        }
        last_poll_key = key;
        let next = compute_connections_poll_ms(s);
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
