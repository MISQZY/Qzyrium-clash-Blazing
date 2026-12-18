use crate::paths::get_app_data_dir;
use qzyrium_core::{LogMessage, LogSource};
use qzyrium_desktop::{FileLogger, MihomoSupervisor};
use std::sync::{Arc, OnceLock, RwLock};
use tracing::warn;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

static APP_TRACE_TX: OnceLock<tokio::sync::mpsc::UnboundedSender<LogMessage>> = OnceLock::new();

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
        let _ = tx.send(LogMessage {
            log_type: level.to_string(),
            payload: visitor.0,
            time: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
            source: LogSource::App,
            timestamp_ms: chrono::Utc::now().timestamp_millis(),
        });
    }
}

#[derive(Clone, Copy)]
pub(crate) struct LogRuntimeConfig {
    pub(crate) app_enabled: bool,
    pub(crate) app_max_mb: u64,
    pub(crate) app_archives: usize,
    pub(crate) app_retention_days: u64,
    pub(crate) conn_enabled: bool,
    pub(crate) conn_max_mb: u64,
    pub(crate) conn_archives: usize,
    pub(crate) conn_retention_days: u64,
}

impl LogRuntimeConfig {
    pub(crate) fn from_settings(s: &serde_json::Value) -> Self {
        let g = &s["general"];
        Self {
            app_enabled: g["appLogEnabled"].as_bool().unwrap_or(true),
            app_max_mb: g["appLogMaxSizeMb"].as_u64().unwrap_or(10),
            app_archives: g["appLogArchives"].as_u64().unwrap_or(20) as usize,
            app_retention_days: g["appLogRetentionDays"].as_u64().unwrap_or(30),
            conn_enabled: g["connectionLogEnabled"].as_bool().unwrap_or(true),
            conn_max_mb: g["connectionLogMaxSizeMb"].as_u64().unwrap_or(10),
            conn_archives: g["connectionLogArchives"].as_u64().unwrap_or(20) as usize,
            conn_retention_days: g["connectionLogRetentionDays"].as_u64().unwrap_or(30),
        }
    }
}

pub(crate) fn init_tracing() {
    tracing_subscriber::registry()
        .with(tracing_subscriber::EnvFilter::new("info"))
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
        let _ = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_dir.join("panic.log"))
            .and_then(|mut f| std::io::Write::write_all(&mut f, msg.as_bytes()));
    }));
}

pub(crate) fn spawn_log_pipelines(
    tokio_handle: &tokio::runtime::Handle,
    supervisor: &Arc<MihomoSupervisor>,
    file_logger: &Arc<FileLogger>,
    log_cfg: &Arc<RwLock<LogRuntimeConfig>>,
    log_tx: &tokio::sync::mpsc::Sender<LogMessage>,
) {
    let (trace_tx, mut trace_rx) = tokio::sync::mpsc::unbounded_channel::<LogMessage>();
    let _ = APP_TRACE_TX.set(trace_tx);

    // Forward Rust `tracing` events into App Logs UI & logs/app/app.log (even in release builds!)
    {
        let tx = log_tx.clone();
        let fl = file_logger.clone();
        let cfg = log_cfg.clone();
        tokio_handle.spawn(async move {
            while let Some(msg) = trace_rx.recv().await {
                let c = *cfg.read().unwrap_or_else(|e| e.into_inner());
                if c.app_enabled {
                    fl.write_log_with_retention(
                        &msg,
                        c.app_max_mb,
                        c.app_archives,
                        c.app_retention_days,
                    );
                }
                if tx.send(msg).await.is_err() {
                    break;
                }
            }
        });
    }

    // Forward Mihomo process stdout/stderr into Mihomo Logs UI & logs/connections/connections.log
    // (single authoritative Mihomo log pipeline; respects kernel.logLevel with zero WS duplication!)
    {
        let mut proc_rx = supervisor.subscribe_logs();
        let tx = log_tx.clone();
        let fl = file_logger.clone();
        let cfg = log_cfg.clone();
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
                let c = *cfg.read().unwrap_or_else(|e| e.into_inner());
                if c.conn_enabled {
                    fl.write_log_with_retention(
                        &msg,
                        c.conn_max_mb,
                        c.conn_archives,
                        c.conn_retention_days,
                    );
                }
                if tx.send(msg).await.is_err() {
                    break;
                }
            }
        });
    }
}
