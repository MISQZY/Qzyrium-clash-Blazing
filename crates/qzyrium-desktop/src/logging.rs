use crate::hooks::CoreEpoch;
use crate::paths::get_app_data_dir;
#[cfg(windows)]
use crate::ws_client::{append_ws_token, spawn_epoch_ws_loop, WsControl};
#[cfg(windows)]
use qzyrium_core::log_format::parse_mihomo_log_message;
use qzyrium_core::{LogMessage, LogSource, MihomoApiClient};
use qzyrium_desktop::{FileLogger, MihomoSupervisor};
use std::sync::{Arc, OnceLock, RwLock};
use tracing::warn;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

static APP_TRACE_TX: OnceLock<tokio::sync::mpsc::Sender<LogMessage>> = OnceLock::new();

struct AppLogVisitor(String);

impl tracing::field::Visit for AppLogVisitor {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            self.0 = format!("{:?}", value);
        } else if self.0.is_empty() {
            self.0 = format!("{}={:?}", field.name(), value);
        } else {
            self.0.push_str(&format!(" {}={:?}", field.name(), value));
        }
    }

    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        if field.name() == "message" {
            self.0 = value.to_string();
        } else if self.0.is_empty() {
            self.0 = format!("{}={}", field.name(), value);
        } else {
            self.0.push_str(&format!(" {}={}", field.name(), value));
        }
    }
}

pub(crate) struct AppTracingLayer;

impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for AppTracingLayer {
    fn on_event(
        &self,
        event: &tracing::Event<'_>,
        _ctx: tracing_subscriber::layer::Context<'_, S>,
    ) {
        let Some(tx) = APP_TRACE_TX.get() else {
            return;
        };
        let meta = event.metadata();
        let target = meta.target();
        if !target.starts_with("qzyrium") {
            return;
        }
        let mut visitor = AppLogVisitor(String::new());
        event.record(&mut visitor);
        if visitor.0.is_empty() {
            return;
        }
        let level = match *meta.level() {
            tracing::Level::ERROR => "error",
            tracing::Level::WARN => "warning",
            tracing::Level::DEBUG | tracing::Level::TRACE => "debug",
            tracing::Level::INFO => "info",
        };
        let _ = tx.try_send(LogMessage {
            log_type: level.to_string(),
            payload: visitor.0,
            time: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
            source: LogSource::App,
            timestamp_ms: chrono::Utc::now().timestamp_millis(),
        });
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct LogRuntimeConfig {
    pub(crate) app_enabled: bool,
    pub(crate) app_max_mb: u64,
    pub(crate) app_archives: usize,
    pub(crate) app_retention_days: u64,
    pub(crate) conn_enabled: bool,
    pub(crate) conn_max_mb: u64,
    pub(crate) conn_archives: usize,
    pub(crate) conn_retention_days: u64,
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) mihomo_log_level: &'static str,
}

impl LogRuntimeConfig {
    pub(crate) fn from_settings(s: &serde_json::Value) -> Self {
        let g = &s["general"];
        let mihomo_log_level = match s["kernel"]["logLevel"]
            .as_str()
            .unwrap_or("info")
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "debug" => "debug",
            "warning" | "warn" => "warning",
            "error" => "error",
            "silent" => "silent",
            _ => "info",
        };
        Self {
            app_enabled: g["appLogEnabled"].as_bool().unwrap_or(true),
            app_max_mb: g["appLogMaxSizeMb"].as_u64().unwrap_or(10).clamp(1, 512),
            app_archives: g["appLogArchives"].as_u64().unwrap_or(20).clamp(1, 50) as usize,
            app_retention_days: g["appLogRetentionDays"]
                .as_u64()
                .unwrap_or(30)
                .clamp(1, 365),
            conn_enabled: g["connectionLogEnabled"].as_bool().unwrap_or(true),
            conn_max_mb: g["connectionLogMaxSizeMb"]
                .as_u64()
                .unwrap_or(10)
                .clamp(1, 512),
            conn_archives: g["connectionLogArchives"]
                .as_u64()
                .unwrap_or(20)
                .clamp(1, 50) as usize,
            conn_retention_days: g["connectionLogRetentionDays"]
                .as_u64()
                .unwrap_or(30)
                .clamp(1, 365),
            mihomo_log_level,
        }
    }

    pub(crate) fn record(&self, file_logger: &FileLogger, msg: &LogMessage) {
        match msg.source {
            LogSource::App => {
                if self.app_enabled {
                    file_logger.write_log_with_retention(
                        msg,
                        self.app_max_mb,
                        self.app_archives,
                        self.app_retention_days,
                    );
                }
            }
            LogSource::Mihomo => {
                if self.conn_enabled {
                    file_logger.write_log_with_retention(
                        msg,
                        self.conn_max_mb,
                        self.conn_archives,
                        self.conn_retention_days,
                    );
                }
            }
        }
    }
}

static UI_LOGS_DROPPED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

async fn record_and_forward(
    cfg: &Arc<RwLock<LogRuntimeConfig>>,
    file_logger: &FileLogger,
    tx: &tokio::sync::mpsc::Sender<LogMessage>,
    msg: LogMessage,
) -> bool {
    let snapshot = *cfg.read().unwrap_or_else(|e| e.into_inner());
    snapshot.record(file_logger, &msg);
    match tx.try_send(msg) {
        Ok(()) => true,
        Err(tokio::sync::mpsc::error::TrySendError::Full(_)) => {
            UI_LOGS_DROPPED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            true
        }
        Err(tokio::sync::mpsc::error::TrySendError::Closed(_)) => false,
    }
}

pub(crate) fn init_tracing() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    tracing_subscriber::registry()
        .with(filter)
        .with(tracing_subscriber::fmt::layer())
        .with(AppTracingLayer)
        .init();
}

pub(crate) fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let bt = std::backtrace::Backtrace::force_capture();
        let msg = format!(
            "[{}] PANIC: {}\nBacktrace:\n{}\n\n",
            chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
            info,
            bt
        );
        eprintln!("{}", msg);
        let log_dir = get_app_data_dir().join("logs").join("app");
        let _ = std::fs::create_dir_all(&log_dir);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&log_dir, std::fs::Permissions::from_mode(0o700));
        }
        let panic_log = log_dir.join("panic.log");
        let append = std::fs::metadata(&panic_log)
            .map(|m| m.len() < 1024 * 1024)
            .unwrap_or(true);
        let mut opts = std::fs::OpenOptions::new();
        opts.create(true);
        if append {
            opts.append(true);
        } else {
            opts.write(true).truncate(true);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let _ = opts
            .open(&panic_log)
            .and_then(|mut f| std::io::Write::write_all(&mut f, msg.as_bytes()));
    }));
}

fn spawn_app_trace_forwarder(
    tokio_handle: &tokio::runtime::Handle,
    mut trace_rx: tokio::sync::mpsc::Receiver<LogMessage>,
    file_logger: Arc<FileLogger>,
    log_cfg: Arc<RwLock<LogRuntimeConfig>>,
    log_tx: tokio::sync::mpsc::Sender<LogMessage>,
) {
    // Forward Rust `tracing` events into App Logs UI & logs/app/app.log (even in release builds!)
    tokio_handle.spawn(async move {
        while let Some(msg) = trace_rx.recv().await {
            if !record_and_forward(&log_cfg, &file_logger, &log_tx, msg).await {
                break;
            }
        }
    });
}

fn spawn_local_core_log_forwarder(
    tokio_handle: &tokio::runtime::Handle,
    supervisor: &Arc<MihomoSupervisor>,
    file_logger: Arc<FileLogger>,
    log_cfg: Arc<RwLock<LogRuntimeConfig>>,
    log_tx: tokio::sync::mpsc::Sender<LogMessage>,
) {
    // Forward local Mihomo process stdout/stderr into Mihomo Logs UI & logs/connections/connections.log
    let mut proc_rx = supervisor.subscribe_logs();
    tokio_handle.spawn(async move {
        loop {
            let msg = match proc_rx.recv().await {
                Ok(msg) => msg,
                Err(tokio::sync::broadcast::error::RecvError::Lagged(n)) => {
                    warn!("Skipped {n} core log messages");
                    continue;
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            };
            if !record_and_forward(&log_cfg, &file_logger, &log_tx, msg).await {
                break;
            }
        }
    });
}

#[cfg(windows)]
#[allow(clippy::too_many_arguments)]
fn spawn_service_log_forwarder(
    tokio_handle: &tokio::runtime::Handle,
    api_client: Arc<MihomoApiClient>,
    using_service: Arc<std::sync::atomic::AtomicBool>,
    core_epoch_rx: tokio::sync::watch::Receiver<Option<CoreEpoch>>,
    service_logs_active_rx: tokio::sync::watch::Receiver<bool>,
    file_logger: Arc<FileLogger>,
    log_cfg: Arc<RwLock<LogRuntimeConfig>>,
    log_tx: tokio::sync::mpsc::Sender<LogMessage>,
) {
    // Forward Qzyrium TUN Service Mihomo logs via `/logs` WebSocket (+ initial service boot buffer)
    let seeded_pid = Arc::new(std::sync::Mutex::new(None::<u32>));
    let seeded_ready = seeded_pid.clone();
    let cfg_prepare = log_cfg.clone();
    let fl_prepare = file_logger.clone();
    let tx_prepare = log_tx.clone();

    spawn_epoch_ws_loop(
        tokio_handle,
        core_epoch_rx,
        service_logs_active_rx,
        move |epoch| {
            if epoch.is_none() {
                if let Ok(mut guard) = seeded_ready.lock() {
                    *guard = None;
                }
                return false;
            }
            using_service.load(std::sync::atomic::Ordering::SeqCst)
        },
        move |current_epoch| {
            let api = api_client.clone();
            let seeded = seeded_pid.clone();
            let cfg = cfg_prepare.clone();
            let fl = fl_prepare.clone();
            let tx = tx_prepare.clone();
            async move {
                if let Some(pid) = current_epoch.service_pid {
                    let already_seeded = seeded.lock().ok().is_some_and(|g| *g == Some(pid));
                    if !already_seeded {
                        if let Ok(lines) = qzyrium_service::client::get_logs().await {
                            if let Ok(mut guard) = seeded.lock() {
                                *guard = Some(pid);
                            }
                            for line in lines {
                                let Some(msg) = parse_mihomo_log_message(&line) else {
                                    continue;
                                };
                                if !record_and_forward(&cfg, &fl, &tx, msg).await {
                                    return None;
                                }
                            }
                        }
                    }
                }
                let log_level = cfg
                    .read()
                    .unwrap_or_else(|e| e.into_inner())
                    .mihomo_log_level;
                let mut url = format!("{}/logs?level={}", api.ws_url(), log_level);
                append_ws_token(&mut url, api.secret().as_deref(), true);
                Some(url)
            }
        },
        move |text| {
            let cfg = log_cfg.clone();
            let fl = file_logger.clone();
            let tx = log_tx.clone();
            async move {
                if let Some(msg) = parse_mihomo_log_message(&text) {
                    if !record_and_forward(&cfg, &fl, &tx, msg).await {
                        return WsControl::Stop;
                    }
                }
                WsControl::Continue
            }
        },
    );
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn spawn_log_pipelines(
    tokio_handle: &tokio::runtime::Handle,
    supervisor: &Arc<MihomoSupervisor>,
    api_client: &Arc<MihomoApiClient>,
    using_service: &Arc<std::sync::atomic::AtomicBool>,
    core_epoch_rx: tokio::sync::watch::Receiver<Option<CoreEpoch>>,
    service_logs_active_rx: tokio::sync::watch::Receiver<bool>,
    file_logger: &Arc<FileLogger>,
    log_cfg: &Arc<RwLock<LogRuntimeConfig>>,
    log_tx: &tokio::sync::mpsc::Sender<LogMessage>,
) {
    let (trace_tx, trace_rx) = tokio::sync::mpsc::channel::<LogMessage>(512);
    let _ = APP_TRACE_TX.set(trace_tx);

    spawn_app_trace_forwarder(
        tokio_handle,
        trace_rx,
        file_logger.clone(),
        log_cfg.clone(),
        log_tx.clone(),
    );
    spawn_local_core_log_forwarder(
        tokio_handle,
        supervisor,
        file_logger.clone(),
        log_cfg.clone(),
        log_tx.clone(),
    );
    #[cfg(windows)]
    spawn_service_log_forwarder(
        tokio_handle,
        api_client.clone(),
        using_service.clone(),
        core_epoch_rx,
        service_logs_active_rx,
        file_logger.clone(),
        log_cfg.clone(),
        log_tx.clone(),
    );
    #[cfg(not(windows))]
    let _ = (
        api_client,
        using_service,
        core_epoch_rx,
        service_logs_active_rx,
    );
}
