//! Dedicated OS worker thread for Linux `ksni` so synchronous D-Bus calls never block GPUI,
//! plus Linux tooltip throttling helpers.

#[cfg(target_os = "linux")]
use super::{TrayAction, TrayCore, TrayLabels};
#[cfg(target_os = "linux")]
use anyhow::{anyhow, Result};
#[cfg(target_os = "linux")]
use qzyrium_core::{VpnMode, VpnStatusKind};
#[cfg(target_os = "linux")]
use std::collections::HashMap;
#[cfg(target_os = "linux")]
use std::sync::atomic::AtomicBool;
#[cfg(target_os = "linux")]
use std::sync::{mpsc, Arc, Condvar, Mutex, RwLock};
#[cfg(target_os = "linux")]
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const LINUX_SPEED_TOOLTIP_MIN_INTERVAL: Duration = Duration::from_secs(5);

fn tooltip_header(tooltip: &str) -> &str {
    match tooltip.split_once('\n') {
        Some((head, _)) => head,
        None => tooltip,
    }
}

pub(super) fn should_push_linux_tooltip(
    last_tooltip: &str,
    next_tooltip: &str,
    non_speed_state_changed: bool,
    last_push: Option<Instant>,
    now: Instant,
) -> bool {
    if last_tooltip == next_tooltip {
        return false;
    }
    let speed_only_change = !non_speed_state_changed
        && last_tooltip.contains('\n')
        && next_tooltip.contains('\n')
        && tooltip_header(last_tooltip) == tooltip_header(next_tooltip);
    if speed_only_change {
        last_push
            .is_none_or(|t| now.saturating_duration_since(t) >= LINUX_SPEED_TOOLTIP_MIN_INTERVAL)
    } else {
        true
    }
}

#[cfg(target_os = "linux")]
pub(super) struct PendingStateSync {
    pub(super) status: VpnStatusKind,
    pub(super) tun_enabled: bool,
    pub(super) sys_proxy_enabled: bool,
    pub(super) mode: VpnMode,
    pub(super) locale: String,
    pub(super) tooltip: String,
    pub(super) labels: TrayLabels,
}

#[cfg(target_os = "linux")]
pub(super) struct PendingSubmenusSync {
    pub(super) profiles: Vec<(String, String, bool)>,
    pub(super) primary_group: Option<(String, Vec<(String, bool)>)>,
}

#[cfg(target_os = "linux")]
#[derive(Default)]
struct PendingSync {
    state: Option<PendingStateSync>,
    submenus: Option<PendingSubmenusSync>,
    shutdown: bool,
    exited: bool,
}

#[cfg(target_os = "linux")]
struct WorkerExitSignal<'a>(&'a (Mutex<PendingSync>, Condvar));

#[cfg(target_os = "linux")]
impl Drop for WorkerExitSignal<'_> {
    fn drop(&mut self) {
        let (lock, cvar) = self.0;
        let mut pending = lock.lock().unwrap_or_else(|e| e.into_inner());
        pending.exited = true;
        cvar.notify_all();
    }
}

#[cfg(target_os = "linux")]
pub(super) struct LinuxTrayWorker {
    shared: Arc<(Mutex<PendingSync>, Condvar)>,
    handle: Option<JoinHandle<()>>,
}

#[cfg(target_os = "linux")]
impl LinuxTrayWorker {
    pub(super) fn spawn(
        locale: &str,
        dynamic_actions: Arc<RwLock<HashMap<String, TrayAction>>>,
        popup_on_left_click: Arc<AtomicBool>,
    ) -> Result<(Self, HashMap<String, TrayAction>)> {
        let locale = locale.to_string();
        let shared = Arc::new((Mutex::new(PendingSync::default()), Condvar::new()));
        let shared_worker = shared.clone();
        let (init_tx, init_rx) =
            mpsc::sync_channel::<std::result::Result<HashMap<String, TrayAction>, String>>(1);

        let handle = std::thread::Builder::new()
            .name("qzyrium-tray-linux".to_string())
            .spawn(move || {
                // Declared before `core` so `core` (and its `TrayIcon`) drops first,
                // then `exited` is signaled even if an unwind occurs.
                let _exit_signal = WorkerExitSignal(&shared_worker);
                let mut core = match TrayCore::new(&locale, dynamic_actions, popup_on_left_click) {
                    Ok((core, static_actions)) => {
                        if init_tx.send(Ok(static_actions)).is_err() {
                            return;
                        }
                        core
                    }
                    Err(e) => {
                        let _ = init_tx.send(Err(e.to_string()));
                        return;
                    }
                };

                let (lock, cvar) = &*shared_worker;
                loop {
                    let (state_cmd, submenus_cmd, shutdown) = {
                        let mut pending = lock.lock().unwrap_or_else(|e| e.into_inner());
                        while pending.state.is_none()
                            && pending.submenus.is_none()
                            && !pending.shutdown
                        {
                            pending = cvar.wait(pending).unwrap_or_else(|e| e.into_inner());
                        }
                        if pending.shutdown {
                            (None, None, true)
                        } else {
                            (pending.state.take(), pending.submenus.take(), false)
                        }
                    };

                    if shutdown {
                        break;
                    }

                    if let Some(s) = state_cmd {
                        core.sync_state(
                            s.status,
                            s.tun_enabled,
                            s.sys_proxy_enabled,
                            s.mode,
                            &s.locale,
                            &s.tooltip,
                            &s.labels,
                        );
                    }

                    if let Some(sub) = submenus_cmd {
                        let pg_ref = sub
                            .primary_group
                            .as_ref()
                            .map(|(name, nodes)| (name.as_str(), nodes.as_slice()));
                        core.sync_dynamic_submenus(&sub.profiles, pg_ref);
                    }
                }
            })?;

        match init_rx.recv() {
            Ok(Ok(static_actions)) => Ok((
                Self {
                    shared,
                    handle: Some(handle),
                },
                static_actions,
            )),
            Ok(Err(msg)) => {
                let _ = handle.join();
                Err(anyhow!("{msg}"))
            }
            Err(_) => {
                let _ = handle.join();
                Err(anyhow!(
                    "Linux tray worker thread exited before initialization"
                ))
            }
        }
    }

    pub(super) fn push_state(&self, cmd: PendingStateSync) {
        let (lock, cvar) = &*self.shared;
        let mut pending = lock.lock().unwrap_or_else(|e| e.into_inner());
        if pending.shutdown {
            return;
        }
        pending.state = Some(cmd);
        drop(pending);
        cvar.notify_one();
    }

    pub(super) fn push_submenus(&self, cmd: PendingSubmenusSync) {
        let (lock, cvar) = &*self.shared;
        let mut pending = lock.lock().unwrap_or_else(|e| e.into_inner());
        if pending.shutdown {
            return;
        }
        pending.submenus = Some(cmd);
        drop(pending);
        cvar.notify_one();
    }
}

#[cfg(target_os = "linux")]
impl Drop for LinuxTrayWorker {
    fn drop(&mut self) {
        let (lock, cvar) = &*self.shared;
        let mut pending = lock.lock().unwrap_or_else(|e| e.into_inner());
        pending.shutdown = true;
        pending.state = None;
        pending.submenus = None;
        cvar.notify_all();

        let (pending, _) = cvar
            .wait_timeout_while(pending, Duration::from_millis(500), |p| !p.exited)
            .unwrap_or_else(|e| e.into_inner());
        let exited = pending.exited;
        drop(pending);

        if let (true, Some(handle)) = (exited, self.handle.take()) {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{should_push_linux_tooltip, LINUX_SPEED_TOOLTIP_MIN_INTERVAL};
    use std::time::{Duration, Instant};

    #[test]
    fn linux_tooltip_throttles_speed_only_updates_for_five_seconds() {
        let t0 = Instant::now();
        let prev = "Qzyrium - Clash (Blaze) — Main\n↓ 10 KB/s  ↑ 1 KB/s";
        let next = "Qzyrium - Clash (Blaze) — Main\n↓ 25 KB/s  ↑ 2 KB/s";

        assert!(!should_push_linux_tooltip(prev, prev, false, Some(t0), t0));
        assert!(should_push_linux_tooltip(prev, next, false, None, t0));
        assert!(!should_push_linux_tooltip(
            prev,
            next,
            false,
            Some(t0),
            t0 + Duration::from_secs(2)
        ));
        assert!(!should_push_linux_tooltip(
            prev,
            next,
            false,
            Some(t0),
            t0 + Duration::from_secs(4)
        ));
        assert!(should_push_linux_tooltip(
            prev,
            next,
            false,
            Some(t0),
            t0 + LINUX_SPEED_TOOLTIP_MIN_INTERVAL
        ));
    }

    #[test]
    fn linux_tooltip_updates_immediately_on_non_speed_or_profile_changes() {
        let t0 = Instant::now();
        let t1 = t0 + Duration::from_secs(1);
        let prev = "Qzyrium - Clash (Blaze) — Main\n↓ 10 KB/s  ↑ 1 KB/s";

        // Status, routing, mode, or locale change pushes immediately
        assert!(should_push_linux_tooltip(
            prev,
            "Qzyrium - Clash (Blaze) — Main\n↓ 25 KB/s  ↑ 2 KB/s",
            true,
            Some(t0),
            t1
        ));

        // Active profile change in tooltip header pushes immediately even without status change
        assert!(should_push_linux_tooltip(
            prev,
            "Qzyrium - Clash (Blaze) — Work\n↓ 25 KB/s  ↑ 2 KB/s",
            false,
            Some(t0),
            t1
        ));

        // Running -> Stopped (speed line removed) pushes immediately
        assert!(should_push_linux_tooltip(
            prev,
            "Qzyrium - Clash (Blaze) — Main",
            false,
            Some(t0),
            t1
        ));

        // Stopped -> Running (speed line added) pushes immediately
        assert!(should_push_linux_tooltip(
            "Qzyrium - Clash (Blaze) — Main",
            prev,
            false,
            Some(t0),
            t1
        ));
    }
}
