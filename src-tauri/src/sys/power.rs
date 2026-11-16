use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use tauri::{AppHandle, Manager};
use tokio::sync::Mutex;
use tracing::{error, info, warn};

pub struct PowerManager {
    desired_running: AtomicBool,
    connected_before_sleep: AtomicBool,
    suspended: AtomicBool,
    restart_attempts: AtomicU32,
    recovery_sequence: AtomicU32,
    resume_task: Mutex<Option<tauri::async_runtime::JoinHandle<()>>>,
    restart_task: Mutex<Option<tauri::async_runtime::JoinHandle<()>>>,
}

impl PowerManager {
    pub fn new() -> Self {
        Self {
            desired_running: AtomicBool::new(false),
            connected_before_sleep: AtomicBool::new(false),
            suspended: AtomicBool::new(false),
            restart_attempts: AtomicU32::new(0),
            recovery_sequence: AtomicU32::new(0),
            resume_task: Mutex::new(None),
            restart_task: Mutex::new(None),
        }
    }

    pub fn set_desired_running(&self, running: bool) {
        self.desired_running.store(running, Ordering::SeqCst);
        if running {
            self.restart_attempts.store(0, Ordering::SeqCst);
        }
    }

    pub fn is_desired_running(&self) -> bool {
        self.desired_running.load(Ordering::SeqCst)
    }

    pub async fn on_suspend(&self, is_running: bool) {
        self.suspended.store(true, Ordering::SeqCst);
        let was_connected = self.is_desired_running() && is_running;
        self.connected_before_sleep.store(was_connected, Ordering::SeqCst);
        self.cancel_recovery().await;
        info!("Power suspend event recorded (connected_before_sleep: {was_connected})");
    }

    pub async fn on_resume(&self, app: AppHandle) {
        self.suspended.store(false, Ordering::SeqCst);
        self.cancel_recovery().await;

        let state = match app.try_state::<crate::commands::AppState>() {
            Some(s) => s,
            None => return,
        };

        let settings = state.settings_service.get_value().await;
        let general = settings.get("general");
        let reconnect_enabled = general
            .and_then(|g| g.get("reconnectAfterSleep"))
            .and_then(|v| v.as_bool())
            .unwrap_or(true);

        let delay_seconds = general
            .and_then(|g| g.get("resumeDelaySeconds"))
            .and_then(|v| v.as_u64())
            .unwrap_or(5);

        let was_connected = self.connected_before_sleep.swap(false, Ordering::SeqCst);

        if !reconnect_enabled || !was_connected || !self.is_desired_running() {
            return;
        }

        info!("Power resume event: scheduling reconnect after {delay_seconds}s delay");
        let _seq = self.recovery_sequence.fetch_add(1, Ordering::SeqCst) + 1;

        let handle = tauri::async_runtime::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(delay_seconds)).await;
            if let Some(state) = app.try_state::<crate::commands::AppState>() {
                let current_settings = state.settings_service.get_value().await;
                let enabled = current_settings
                    .pointer("/general/reconnectAfterSleep")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true);

                if !enabled {
                    return;
                }

                info!("Recovering core connection after wake-up");
                let is_running = state.process_mgr.get_state().await == crate::core::CoreState::Running;
                if is_running {
                    let client = state.api_client.lock().await.clone();
                    match client.get_version().await {
                        Ok(_) => {
                            info!("Core API responsive after wake-up");
                            return;
                        }
                        Err(e) => {
                            warn!("Core unresponsive after wake-up ({e}), restarting");
                        }
                    }
                }

                let _ = crate::tray::stop_core_internal(&state).await;
                tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                if let Err(e) = crate::tray::start_core_internal(&app, &state).await {
                    error!("Connection recovery after wake-up failed: {e}");
                }
            }
        });

        *self.resume_task.lock().await = Some(handle);
    }

    pub async fn on_unexpected_stop(&self, app: AppHandle) {
        if !self.is_desired_running() || self.suspended.load(Ordering::SeqCst) {
            return;
        }

        let state = match app.try_state::<crate::commands::AppState>() {
            Some(s) => s,
            None => return,
        };

        let settings = state.settings_service.get_value().await;
        let general = settings.get("general");
        let auto_restart = general
            .and_then(|g| g.get("autoRestartCore"))
            .and_then(|v| v.as_bool())
            .unwrap_or(true);

        if !auto_restart {
            return;
        }

        let max_attempts = general
            .and_then(|g| g.get("coreRestartMaxAttempts"))
            .and_then(|v| v.as_u64())
            .unwrap_or(3) as u32;

        let delay_seconds = general
            .and_then(|g| g.get("coreRestartDelaySeconds"))
            .and_then(|v| v.as_u64())
            .unwrap_or(5);

        let current_attempts = self.restart_attempts.fetch_add(1, Ordering::SeqCst);
        if current_attempts >= max_attempts {
            warn!("Automatic core restart attempt limit reached ({max_attempts})");
            return;
        }

        info!("Scheduling automatic core restart (attempt {}/{max_attempts}) in {delay_seconds}s", current_attempts + 1);

        let handle = tauri::async_runtime::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(delay_seconds)).await;
            if let Some(state) = app.try_state::<crate::commands::AppState>() {
                if state.process_mgr.get_state().await != crate::core::CoreState::Running {
                    let _ = crate::tray::stop_core_internal(&state).await;
                    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                    if let Err(e) = crate::tray::start_core_internal(&app, &state).await {
                        error!("Automatic core restart failed: {e}");
                    }
                }
            }
        });

        *self.restart_task.lock().await = Some(handle);
    }

    async fn cancel_recovery(&self) {
        self.recovery_sequence.fetch_add(1, Ordering::SeqCst);
        if let Some(task) = self.resume_task.lock().await.take() {
            task.abort();
        }
        if let Some(task) = self.restart_task.lock().await.take() {
            task.abort();
        }
    }
}
