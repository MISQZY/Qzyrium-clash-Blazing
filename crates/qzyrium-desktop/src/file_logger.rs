use qzyrium_core::{LogMessage, LogSource};
use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

struct StreamWriter {
    dir: PathBuf,
    filename: &'static str,
    writer: Option<BufWriter<File>>,
    bytes_written: u64,
    lines_since_flush: u32,
}

impl StreamWriter {
    fn new(dir: PathBuf, filename: &'static str) -> Self {
        let _ = fs::create_dir_all(&dir);
        let bytes_written = fs::metadata(dir.join(filename))
            .map(|m| m.len())
            .unwrap_or(0);
        Self {
            dir,
            filename,
            writer: None,
            bytes_written,
            lines_since_flush: 0,
        }
    }

    fn write_entry(&mut self, msg: &LogMessage, max_size_mb: u64, max_archives: usize) {
        let max_bytes = max_size_mb.max(1) * 1024 * 1024;
        if self.bytes_written >= max_bytes {
            if let Some(mut w) = self.writer.take() {
                let _ = w.flush();
            }
            let path = self.dir.join(self.filename);
            let ts = chrono::Local::now().format("%Y%m%d-%H%M%S");
            let archived = self.dir.join(format!(
                "{}.{}.log",
                self.filename.trim_end_matches(".log"),
                ts
            ));
            let _ = fs::rename(&path, archived);
            prune_archives(&self.dir, max_archives.max(1));
            self.bytes_written = 0;
        }

        if self.writer.is_none() {
            let path = self.dir.join(self.filename);
            if let Ok(file) = OpenOptions::new().create(true).append(true).open(&path) {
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
            )),
            conn: Mutex::new(StreamWriter::new(
                data_dir.join("logs").join("connections"),
                "connections.log",
            )),
        }
    }

    pub fn write_log(&self, msg: &LogMessage, max_size_mb: u64, max_archives: usize) {
        let target = match msg.source {
            LogSource::App => &self.app,
            LogSource::Mihomo => &self.conn,
        };
        if let Ok(mut guard) = target.lock() {
            guard.write_entry(msg, max_size_mb, max_archives);
        }
    }
}

fn prune_archives(dir: &Path, keep: usize) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(PathBuf, std::time::SystemTime)> = entries
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let name = p.file_name()?.to_str()?;
            if name == "app.log" || name == "connections.log" {
                return None;
            }
            let modified = e.metadata().ok()?.modified().ok()?;
            Some((p, modified))
        })
        .collect();
    files.sort_by_key(|item| std::cmp::Reverse(item.1));
    for (old, _) in files.into_iter().skip(keep) {
        let _ = fs::remove_file(old);
    }
}
