use qzyrium_core::{LogMessage, LogSource};
use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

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
        let max_bytes = max_size_mb.max(1) * 1024 * 1024;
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
                prune_archives(&self.dir, self.prefix, max_archives.max(1), retention_days);
            } else {
                // Avoid per-line close/reopen thrashing when a viewer locks the active log on Windows
                self.next_rotation_retry = Some(Instant::now() + Duration::from_secs(30));
            }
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
            let line = format!(
                "[{}] [{}] {}\n",
                msg.time,
                msg.log_type.to_uppercase(),
                msg.payload
            );
            if w.write_all(line.as_bytes()).is_ok() {
                self.bytes_written += line.len() as u64;
                self.lines_since_flush += 1;
                if self.lines_since_flush >= 16 || msg.log_type == "error" {
                    let _ = w.flush();
                    self.lines_since_flush = 0;
                }
            }
        }
    }
}

pub struct FileLogger {
    app: Mutex<StreamWriter>,
    conn: Mutex<StreamWriter>,
}

impl FileLogger {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            app: Mutex::new(StreamWriter::new(
                data_dir.join("logs").join("app"),
                "app.log",
                "app",
            )),
            conn: Mutex::new(StreamWriter::new(
                data_dir.join("logs").join("connections"),
                "connections.log",
                "connections",
            )),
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
        let target = match msg.source {
            LogSource::App => &self.app,
            LogSource::Mihomo => &self.conn,
        };
        if let Ok(mut guard) = target.lock() {
            guard.write_entry(msg, max_size_mb, max_archives, retention_days);
        }
    }

    pub fn flush(&self) {
        if let Ok(mut guard) = self.app.lock() {
            guard.flush();
        }
        if let Ok(mut guard) = self.conn.lock() {
            guard.flush();
        }
    }
}

impl Drop for FileLogger {
    fn drop(&mut self) {
        self.flush();
    }
}

fn prune_archives(dir: &Path, prefix: &str, keep: usize, retention_days: u64) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let archive_prefix = format!("{prefix}.");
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
            if !name.starts_with(&archive_prefix) || !name.ends_with(".log") {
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
