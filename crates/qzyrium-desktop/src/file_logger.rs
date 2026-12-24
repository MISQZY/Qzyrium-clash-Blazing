use qzyrium_core::{LogMessage, LogSource};
use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, SyncSender};
use std::sync::Mutex;
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

fn level_upper(level: &str) -> &'static str {
    match level {
        "error" | "ERROR" => "ERROR",
        "warning" | "warn" | "WARNING" | "WARN" => "WARNING",
        "info" | "INFO" => "INFO",
        "debug" | "DEBUG" => "DEBUG",
        "trace" | "TRACE" => "TRACE",
        "silent" | "SILENT" => "SILENT",
        _ => "",
    }
}

struct StreamWriter {
    dir: PathBuf,
    filename: &'static str,
    prefix: &'static str,
    writer: Option<BufWriter<File>>,
    bytes_written: u64,
    lines_since_flush: u32,
    rotation_seq: u32,
    next_rotation_retry: Option<Instant>,
}

impl StreamWriter {
    fn new(dir: PathBuf, filename: &'static str, prefix: &'static str) -> Self {
        let _ = fs::create_dir_all(&dir);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&dir, fs::Permissions::from_mode(0o700));
        }
        let bytes_written = fs::metadata(dir.join(filename))
            .map(|m| m.len())
            .unwrap_or(0);
        Self {
            dir,
            filename,
            prefix,
            writer: None,
            bytes_written,
            lines_since_flush: 0,
            rotation_seq: 0,
            next_rotation_retry: None,
        }
    }

    fn flush(&mut self) {
        if let Some(ref mut w) = self.writer {
            let _ = w.flush();
            self.lines_since_flush = 0;
        }
    }

    fn write_entry(
        &mut self,
        msg: &LogMessage,
        max_size_mb: u64,
        max_archives: usize,
        retention_days: u64,
    ) {
        let clamped_mb = max_size_mb.clamp(1, 512);
        let max_bytes = clamped_mb.saturating_mul(1024 * 1024);
        let can_try_rotate = self
            .next_rotation_retry
            .is_none_or(|until| Instant::now() >= until);
        if self.bytes_written >= max_bytes && can_try_rotate {
            if let Some(mut w) = self.writer.take() {
                let _ = w.flush();
            }
            let path = self.dir.join(self.filename);
            let ts = chrono::Local::now().format("%Y%m%d-%H%M%S-%3f");
            self.rotation_seq = self.rotation_seq.wrapping_add(1);
            let archived = self.dir.join(format!(
                "{}.{}-{}.log",
                self.prefix, ts, self.rotation_seq
            ));
            if fs::rename(&path, archived).is_ok() {
                self.bytes_written = 0;
                self.next_rotation_retry = None;
                prune_archives(
                    &self.dir,
                    self.prefix,
                    max_archives.clamp(1, 50),
                    retention_days.clamp(1, 365),
                );
            } else {
                // Avoid per-line close/reopen thrashing when a viewer locks the active log on Windows
                self.next_rotation_retry = Some(Instant::now() + Duration::from_secs(30));
            }
        }
        // Hard ceiling when rotation is blocked (e.g., file locked on Windows): skip non-error lines above 2x max size.
        if self.bytes_written >= max_bytes.saturating_mul(2) && msg.log_type != "error" {
            return;
        }

        if self.writer.is_none() {
            let path = self.dir.join(self.filename);
            let mut opts = OpenOptions::new();
            opts.create(true).append(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opts.mode(0o600);
            }
            if let Ok(file) = opts.open(&path) {
                self.writer = Some(BufWriter::with_capacity(16 * 1024, file));
            }
        }

        if let Some(ref mut w) = self.writer {
            let static_lvl = level_upper(&msg.log_type);
            let mut counted = CountingWriter { inner: w, bytes: 0 };
            let write_res = if !static_lvl.is_empty() {
                writeln!(counted, "[{}] [{}] {}", msg.time, static_lvl, msg.payload)
            } else {
                writeln!(
                    counted,
                    "[{}] [{}] {}",
                    msg.time,
                    msg.log_type.to_uppercase(),
                    msg.payload
                )
            };
            if write_res.is_ok() {
                self.bytes_written += counted.bytes;
                self.lines_since_flush += 1;
                if self.lines_since_flush >= 16 || msg.log_type == "error" {
                    let _ = w.flush();
                    self.lines_since_flush = 0;
                }
            }
        }
    }
}

struct CountingWriter<'a, W> {
    inner: &'a mut W,
    bytes: u64,
}

impl<W: Write> Write for CountingWriter<'_, W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let n = self.inner.write(buf)?;
        self.bytes += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

enum LoggerCmd {
    Write {
        msg: LogMessage,
        max_size_mb: u64,
        max_archives: usize,
        retention_days: u64,
    },
    Flush(mpsc::Sender<()>),
    Shutdown,
}

pub struct FileLogger {
    tx: Option<SyncSender<LoggerCmd>>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl FileLogger {
    pub fn new(data_dir: &Path) -> Self {
        let app_dir = data_dir.join("logs").join("app");
        let conn_dir = data_dir.join("logs").join("connections");
        let (tx, rx) = mpsc::sync_channel::<LoggerCmd>(1024);
        let worker = std::thread::Builder::new()
            .name("qzyrium-file-logger".to_string())
            .spawn(move || {
                let mut app = StreamWriter::new(app_dir, "app.log", "app");
                let mut conn = StreamWriter::new(conn_dir, "connections.log", "connections");
                while let Ok(cmd) = rx.recv() {
                    match cmd {
                        LoggerCmd::Write {
                            msg,
                            max_size_mb,
                            max_archives,
                            retention_days,
                        } => {
                            let target = match msg.source {
                                LogSource::App => &mut app,
                                LogSource::Mihomo => &mut conn,
                            };
                            target.write_entry(&msg, max_size_mb, max_archives, retention_days);
                        }
                        LoggerCmd::Flush(ack) => {
                            app.flush();
                            conn.flush();
                            let _ = ack.send(());
                        }
                        LoggerCmd::Shutdown => break,
                    }
                }
                app.flush();
                conn.flush();
            })
            .ok();
        Self {
            tx: Some(tx),
            worker: Mutex::new(worker),
        }
    }

    pub fn write_log(&self, msg: &LogMessage, max_size_mb: u64, max_archives: usize) {
        self.write_log_with_retention(msg, max_size_mb, max_archives, 30);
    }

    pub fn write_log_with_retention(
        &self,
        msg: &LogMessage,
        max_size_mb: u64,
        max_archives: usize,
        retention_days: u64,
    ) {
        // Non-blocking try_send so async Tokio tasks never stall on disk I/O or log rotation.
        if let Some(tx) = &self.tx {
            let _ = tx.try_send(LoggerCmd::Write {
                msg: msg.clone(),
                max_size_mb,
                max_archives,
                retention_days,
            });
        }
    }

    pub fn flush(&self) {
        let Some(tx) = &self.tx else {
            return;
        };
        let (ack_tx, ack_rx) = mpsc::channel();
        let mut cmd = LoggerCmd::Flush(ack_tx);
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            match tx.try_send(cmd) {
                Ok(()) => {
                    let remaining = deadline.saturating_duration_since(Instant::now());
                    if !remaining.is_zero() {
                        let _ = ack_rx.recv_timeout(remaining);
                    }
                    break;
                }
                Err(mpsc::TrySendError::Full(returned)) => {
                    if Instant::now() >= deadline {
                        break;
                    }
                    cmd = returned;
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(mpsc::TrySendError::Disconnected(_)) => break,
            }
        }
    }
}

impl Drop for FileLogger {
    fn drop(&mut self) {
        // Drop the sender before joining so the worker always exits via `Err(Disconnected)`
        // even if the 1024-item channel was full when `try_send(Shutdown)` failed.
        if let Some(tx) = self.tx.take() {
            let _ = tx.try_send(LoggerCmd::Shutdown);
            drop(tx);
        }
        if let Ok(mut guard) = self.worker.lock() {
            if let Some(handle) = guard.take() {
                let _ = handle.join();
            }
        }
    }
}

fn prune_archives(dir: &Path, prefix: &str, keep: usize, retention_days: u64) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let archive_prefix = format!("{prefix}.");
    let active_name = format!("{prefix}.log");
    let cutoff = if retention_days > 0 {
        SystemTime::now().checked_sub(Duration::from_secs(retention_days.saturating_mul(86_400)))
    } else {
        None
    };
    let mut files: Vec<(PathBuf, SystemTime)> = entries
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let name = p.file_name()?.to_str()?;
            // Only prune rotated archives matching `<prefix>.*.log`; never touch `panic.log` or active logs
            if name == active_name || !name.starts_with(&archive_prefix) || !name.ends_with(".log") {
                return None;
            }
            let modified = e.metadata().ok()?.modified().ok()?;
            Some((p, modified))
        })
        .collect();
    files.sort_by_key(|item| std::cmp::Reverse(item.1));
    for (idx, (path, modified)) in files.into_iter().enumerate() {
        let expired = cutoff.is_some_and(|c| modified < c);
        if idx >= keep || expired {
            let _ = fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_msg(source: LogSource, level: &str, payload: &str) -> LogMessage {
        LogMessage {
            log_type: level.to_string(),
            payload: payload.to_string(),
            time: "2026-12-21 00:00:00".to_string(),
            source,
            timestamp_ms: 0,
        }
    }

    #[test]
    fn writes_and_flushes_app_and_mihomo_streams() {
        let dir = tempfile::tempdir().unwrap();
        let logger = FileLogger::new(dir.path());
        logger.write_log(&sample_msg(LogSource::App, "info", "app hello"), 1, 3);
        logger.write_log(&sample_msg(LogSource::Mihomo, "warning", "core warn"), 1, 3);
        logger.flush();

        let app_log = fs::read_to_string(dir.path().join("logs/app/app.log")).unwrap();
        let conn_log =
            fs::read_to_string(dir.path().join("logs/connections/connections.log")).unwrap();
        assert!(app_log.contains("[INFO] app hello"));
        assert!(conn_log.contains("[WARNING] core warn"));

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(dir.path().join("logs/app/app.log"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600);
        }
    }

    #[test]
    fn prune_archives_respects_keep_count_and_preserves_panic_log() {
        let dir = tempfile::tempdir().unwrap();
        let app_dir = dir.path().join("app");
        fs::create_dir_all(&app_dir).unwrap();
        fs::write(app_dir.join("panic.log"), b"keep me").unwrap();
        fs::write(app_dir.join("app.log"), b"active").unwrap();
        for i in 1..=5 {
            let p = app_dir.join(format!("app.20261221-00000{i}-1.log"));
            fs::write(&p, b"old").unwrap();
            let t = SystemTime::now() - Duration::from_secs((10 - i) * 60);
            fs::OpenOptions::new()
                .write(true)
                .open(&p)
                .unwrap()
                .set_modified(t)
                .unwrap();
        }
        prune_archives(&app_dir, "app", 2, 30);
        assert!(app_dir.join("panic.log").is_file());
        assert!(app_dir.join("app.log").is_file());
        let remaining_archives = fs::read_dir(&app_dir)
            .unwrap()
            .flatten()
            .filter(|e| {
                e.file_name()
                    .to_str()
                    .is_some_and(|n| n.starts_with("app.2026"))
            })
            .count();
        assert_eq!(remaining_archives, 2);
    }

    #[test]
    fn drop_does_not_deadlock_when_channel_is_full() {
        let dir = tempfile::tempdir().unwrap();
        let logger = FileLogger::new(dir.path());
        let msg = LogMessage {
            log_type: "info".into(),
            payload: "burst entry".into(),
            time: "12:00:00".into(),
            timestamp_ms: 0,
            source: LogSource::App,
        };
        for _ in 0..5000 {
            logger.write_log(&msg, 1, 1);
        }
        let (done_tx, done_rx) = mpsc::channel();
        std::thread::spawn(move || {
            drop(logger);
            let _ = done_tx.send(());
        });
        assert!(
            done_rx.recv_timeout(Duration::from_secs(5)).is_ok(),
            "FileLogger::drop hung with full channel"
        );
    }
}
