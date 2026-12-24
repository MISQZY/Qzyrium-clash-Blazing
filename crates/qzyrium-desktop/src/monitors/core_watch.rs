use crate::hooks::{CoreEpoch, DesktopBridgeHooks};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tracing::{error, warn};

pub(super) fn spawn_core_exit_watcher(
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

            // Probe controller responsiveness for both local core and Windows TUN Service
            // (every ~10s local / ~25s service) so a deadlocked core is detected cleanly.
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
                            "Mihomo controller unresponsive ({controller_failures}/3)"
                        );
                        if controller_failures >= 3 {
                            let Ok(_guard) = monitor_bg.operation.try_lock() else {
                                continue;
                            };
                            if *core_epoch_rx.borrow() != Some(cur_epoch) {
                                controller_failures = 0;
                                continue;
                            }
                            error!(
                                "Mihomo controller unresponsive for 3 consecutive checks; treating core as hung"
                            );
                            controller_failures = 0;
                            poll_count = 0;
                            let _ = monitor_bg.core_epoch_tx.send(None);
                            if let Err(e) = monitor_bg.clear_proxy().await {
                                error!("Failed to restore proxy after hung core: {e}");
                            }
                            #[cfg(windows)]
                            if monitor_bg.using_service.load(Ordering::SeqCst) {
                                if let Err(e) = qzyrium_service::client::stop_core().await {
                                    warn!("Failed to stop hung TUN service core: {e}");
                                }
                                monitor_bg.using_service.store(false, Ordering::SeqCst);
                            } else if let Err(e) = monitor_bg
                                .supervisor
                                .stop_graceful(&monitor_bg.api_client)
                                .await
                            {
                                warn!("Failed to stop hung local core: {e}");
                            }
                            #[cfg(not(windows))]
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
                            let still_running =
                                qzyrium_gpui::DesktopHooks::is_core_running(&*mon_check).await;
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

