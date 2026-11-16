use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::{broadcast, Mutex};
use tracing::{error, info, warn};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CoreState {
    Stopped,
    Starting,
    Running,
    Stopping,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KernelFailure {
    pub reason: String,
    pub message: String,
    pub exit_code: Option<i32>,
    pub occurred_at: String,
}

pub struct MihomoProcessManager {
    lifecycle: Mutex<()>,
    state: Arc<Mutex<CoreState>>,
    stop_tx: Arc<Mutex<Option<tokio::sync::oneshot::Sender<()>>>>,
    explicit_stop: Arc<AtomicBool>,
    failure: Arc<Mutex<Option<KernelFailure>>>,
    session_started_at: Arc<Mutex<Option<i64>>>,
    state_tx: broadcast::Sender<CoreState>,
    log_tx: broadcast::Sender<String>,
    failure_tx: broadcast::Sender<KernelFailure>,
}

impl MihomoProcessManager {
    pub fn new() -> Self {
        let (state_tx, _) = broadcast::channel(32);
        let (log_tx, _) = broadcast::channel(128);
        let (failure_tx, _) = broadcast::channel(16);

        Self {
            lifecycle: Mutex::new(()),
            state: Arc::new(Mutex::new(CoreState::Stopped)),
            stop_tx: Arc::new(Mutex::new(None)),
            explicit_stop: Arc::new(AtomicBool::new(false)),
            failure: Arc::new(Mutex::new(None)),
            session_started_at: Arc::new(Mutex::new(None)),
            state_tx,
            log_tx,
            failure_tx,
        }
    }

    pub async fn get_state(&self) -> CoreState {
        *self.state.lock().await
    }

    pub async fn get_failure(&self) -> Option<KernelFailure> {
        self.failure.lock().await.clone()
    }

    pub async fn get_session_started_at(&self) -> Option<i64> {
        *self.session_started_at.lock().await
    }

    pub fn subscribe_state(&self) -> broadcast::Receiver<CoreState> {
        self.state_tx.subscribe()
    }

    pub fn subscribe_logs(&self) -> broadcast::Receiver<String> {
        self.log_tx.subscribe()
    }

    pub fn subscribe_failures(&self) -> broadcast::Receiver<KernelFailure> {
        self.failure_tx.subscribe()
    }

    async fn set_state(&self, new_state: CoreState) {
        let mut state = self.state.lock().await;
        if *state != new_state {
            *state = new_state;
            info!("Mihomo process state changed to: {:?}", new_state);
            let _ = self.state_tx.send(new_state);
        }
    }

    pub async fn start(&self, binary_path: PathBuf, config_path: PathBuf, data_dir: PathBuf) -> Result<(), String> {
        let _lifecycle = self.lifecycle.lock().await;
        let current_state = self.get_state().await;
        if current_state == CoreState::Running || current_state == CoreState::Starting {
            return Ok(());
        }
        if current_state == CoreState::Stopping {
            return Err("Previous Mihomo process has not finished stopping".into());
        }

        #[cfg(windows)]
        crate::sys::process_job::ensure_child_job()?;

        self.set_state(CoreState::Starting).await;
        self.explicit_stop.store(false, Ordering::SeqCst);
        *self.failure.lock().await = None;

        if !binary_path.exists() {
            let msg = format!("Mihomo binary not found at {:?}", binary_path);
            error!("{}", msg);
            let fail = KernelFailure {
                reason: "missing-core".to_string(),
                message: msg.clone(),
                exit_code: None,
                occurred_at: chrono::Utc::now().to_rfc3339(),
            };
            *self.failure.lock().await = Some(fail.clone());
            let _ = self.failure_tx.send(fail);
            self.set_state(CoreState::Stopped).await;
            return Err(msg);
        }

        let mut cmd = Command::new(&binary_path);
        cmd.arg("-d")
            .arg(&data_dir)
            .arg("-f")
            .arg(&config_path)
            .kill_on_drop(true)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        #[cfg(windows)]
        {
            // CREATE_NO_WINDOW flag for background process
            const CREATE_NO_WINDOW: u32 = 0x08000000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                let msg = format!("Failed to spawn Mihomo process: {}", e);
                error!("{}", msg);
                let fail = KernelFailure {
                    reason: "permission".to_string(),
                    message: msg.clone(),
                    exit_code: None,
                    occurred_at: chrono::Utc::now().to_rfc3339(),
                };
                *self.failure.lock().await = Some(fail.clone());
                let _ = self.failure_tx.send(fail);
                self.set_state(CoreState::Stopped).await;
                return Err(msg);
            }
        };

        let (stop_sender, stop_receiver) = tokio::sync::oneshot::channel::<()>();
        *self.stop_tx.lock().await = Some(stop_sender);

        let stdout = child.stdout.take();
        let stderr = child.stderr.take();

        *self.session_started_at.lock().await = Some(chrono::Utc::now().timestamp_millis());
        self.set_state(CoreState::Running).await;

        let log_tx_out = self.log_tx.clone();
        if let Some(stdout) = stdout {
            tauri::async_runtime::spawn(async move {
                let mut reader = BufReader::new(stdout).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    let _ = log_tx_out.send(line);
                }
            });
        }

        let log_tx_err = self.log_tx.clone();
        if let Some(stderr) = stderr {
            tauri::async_runtime::spawn(async move {
                let mut reader = BufReader::new(stderr).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    let _ = log_tx_err.send(line);
                }
            });
        }

        // Supervisor monitor loop using tokio::select! to prevent mutex deadlocks
        let state_arc = self.state.clone();
        let state_tx_arc = self.state_tx.clone();
        let explicit_stop_arc = self.explicit_stop.clone();
        let failure_arc = self.failure.clone();
        let failure_tx_arc = self.failure_tx.clone();
        let started_at_arc = self.session_started_at.clone();

        tauri::async_runtime::spawn(async move {
            let mut child = child;
            let status_opt = tokio::select! {
                status = child.wait() => {
                    status.ok()
                }
                _ = stop_receiver => {
                    let _ = child.kill().await;
                    child.wait().await.ok()
                }
            };

            *started_at_arc.lock().await = None;
            let was_explicit = explicit_stop_arc.load(Ordering::SeqCst);

            if !was_explicit {
                let exit_code = status_opt.and_then(|s| s.code());
                warn!("Mihomo process terminated unexpectedly with exit code: {:?}", exit_code);
                let fail = KernelFailure {
                    reason: "crash".to_string(),
                    message: format!("Core exited with code {:?}", exit_code),
                    exit_code,
                    occurred_at: chrono::Utc::now().to_rfc3339(),
                };
                *failure_arc.lock().await = Some(fail.clone());
                let _ = failure_tx_arc.send(fail);
            }
            // Publish Stopped only after all session bookkeeping is complete.
            *state_arc.lock().await = CoreState::Stopped;
            let _ = state_tx_arc.send(CoreState::Stopped);
        });

        Ok(())
    }

    pub async fn stop(&self) -> Result<(), String> {
        let _lifecycle = self.lifecycle.lock().await;
        let current_state = self.get_state().await;
        if current_state == CoreState::Stopped {
            return Ok(());
        }

        self.set_state(CoreState::Stopping).await;
        self.explicit_stop.store(true, Ordering::SeqCst);

        let stop_sender = self.stop_tx.lock().await.take();
        if let Some(sender) = stop_sender {
            info!("Signaling Mihomo process supervisor to terminate child");
            let _ = sender.send(());
        }

        // Wait up to 3 seconds for state to change to Stopped
        let mut rx = self.state_tx.subscribe();
        if *self.state.lock().await != CoreState::Stopped {
            tokio::time::timeout(std::time::Duration::from_secs(3), async {
                loop {
                    match rx.recv().await {
                        Ok(CoreState::Stopped) => return Ok(()),
                        Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {},
                        Err(broadcast::error::RecvError::Closed) => return Err("Core state channel closed".to_string()),
                    }
                }
            }).await.map_err(|_| "Timed out waiting for Mihomo to stop".to_string())??;
        }
        Ok(())
    }
}
