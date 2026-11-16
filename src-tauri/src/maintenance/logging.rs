use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime};
use chrono::Utc;

pub struct LogFile {
    pub dir: PathBuf,
    pub source: &'static str,
    pub enabled: bool,
    pub max_bytes: u64,
    pub max_archives: usize,
    pub max_age_ms: u64,
    current_file: Option<File>,
    current_size: u64,
}

impl LogFile {
    pub fn new(dir: PathBuf, source: &'static str) -> Self {
        Self {
            dir,
            source,
            enabled: true,
            max_bytes: 10 * 1024 * 1024,
            max_archives: 20,
            max_age_ms: 30 * 86400 * 1000,
            current_file: None,
            current_size: 0,
        }
    }

    pub fn configure(&mut self, enabled: bool, size_mb: u64, archives: usize, days: u64) {
        self.enabled = enabled;
        self.max_bytes = size_mb.max(1) * 1024 * 1024;
        self.max_archives = archives;
        self.max_age_ms = days.max(1) * 86400 * 1000;
        self.prune();
    }

    pub fn init(&mut self) {
        if let Err(e) = fs::create_dir_all(&self.dir) {
            eprintln!("[LogFile] Cannot create dir {:?}: {}", self.dir, e);
            return;
        }
        let latest = self.dir.join("latest.log");
        if latest.exists() {
            if let Ok(meta) = latest.metadata() {
                if meta.len() > 0 {
                    self.archive(&latest);
                }
            }
        }
        self.open_latest();
        self.prune();
    }

    fn open_latest(&mut self) {
        let latest = self.dir.join("latest.log");
        match OpenOptions::new().create(true).append(true).open(&latest) {
            Ok(file) => {
                self.current_size = file.metadata().map(|m| m.len()).unwrap_or(0);
                self.current_file = Some(file);
            }
            Err(e) => {
                eprintln!("[LogFile] Cannot open {:?}: {}", latest, e);
                self.current_file = None;
            }
        }
    }

    fn archive(&mut self, file: &Path) {
        let stamp = Utc::now().format("%Y-%m-%dT%H-%M-%S-%3fZ").to_string();
        let mut dest = self.dir.join(format!("{stamp}.log"));
        let mut suffix = 0;
        while dest.exists() {
            suffix += 1;
            dest = self.dir.join(format!("{stamp}-{suffix}.log"));
        }
        let _ = fs::rename(file, dest);
    }

    pub fn prune(&self) {
        let Ok(entries) = fs::read_dir(&self.dir) else { return; };
        let mut archives: Vec<(PathBuf, SystemTime)> = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                if name.ends_with(".log") && name != "latest.log" {
                    let mtime = entry.metadata().and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
                    archives.push((path, mtime));
                }
            }
        }
        // Sort newest first
        archives.sort_by_key(|a| std::cmp::Reverse(a.1));

        let cutoff = SystemTime::now().checked_sub(Duration::from_millis(self.max_age_ms)).unwrap_or(SystemTime::UNIX_EPOCH);
        for (i, (path, mtime)) in archives.into_iter().enumerate() {
            if i >= self.max_archives || mtime < cutoff {
                let _ = fs::remove_file(path);
            }
        }
    }

    pub fn write_entry(&mut self, level: &str, message: &str) {
        if !self.enabled {
            return;
        }
        if self.current_file.is_none() {
            self.init();
        }
        let now = Utc::now().format("%Y-%m-%dT%H:%M:%S.%3fZ");
        let line = format!("[{now}] [{level}] [{}] {message}\n", self.source);
        let bytes = line.as_bytes();

        if self.current_size + bytes.len() as u64 > self.max_bytes {
            self.current_file = None;
            let latest = self.dir.join("latest.log");
            if latest.exists() {
                self.archive(&latest);
            }
            self.open_latest();
            self.prune();
        }

        if let Some(ref mut file) = self.current_file {
            if file.write_all(bytes).is_ok() {
                let _ = file.flush();
                self.current_size += bytes.len() as u64;
            }
        }
    }
}

pub struct AppLogging {
    pub app_log: Arc<Mutex<LogFile>>,
    pub connection_log: Arc<Mutex<LogFile>>,
}

impl AppLogging {
    pub fn new(logs_dir: PathBuf) -> Self {
        let app_log = Arc::new(Mutex::new(LogFile::new(logs_dir.join("app"), "app")));
        let connection_log = Arc::new(Mutex::new(LogFile::new(logs_dir.join("connections"), "mihomo")));
        Self {
            app_log,
            connection_log,
        }
    }

    pub fn init(&self) {
        if let Ok(mut app) = self.app_log.lock() {
            app.init();
        }
        if let Ok(mut conn) = self.connection_log.lock() {
            conn.init();
        }
    }

    pub fn configure(&self, general: &serde_json::Value) {
        if let Ok(mut app) = self.app_log.lock() {
            let enabled = general["appLogEnabled"].as_bool().unwrap_or(true);
            let size = general["appLogMaxSizeMb"].as_u64().unwrap_or(10);
            let archives = general["appLogArchives"].as_u64().unwrap_or(20) as usize;
            let days = general["appLogRetentionDays"].as_u64().unwrap_or(30);
            app.configure(enabled, size, archives, days);
        }
        if let Ok(mut conn) = self.connection_log.lock() {
            let enabled = general["connectionLogEnabled"].as_bool().unwrap_or(true);
            let size = general["connectionLogMaxSizeMb"].as_u64().unwrap_or(10);
            let archives = general["connectionLogArchives"].as_u64().unwrap_or(20) as usize;
            let days = general["connectionLogRetentionDays"].as_u64().unwrap_or(30);
            conn.configure(enabled, size, archives, days);
        }
    }

    pub fn log_app(&self, level: &str, message: &str) {
        if let Ok(mut app) = self.app_log.lock() {
            app.write_entry(level, message);
        }
    }

    pub fn log_connection(&self, level: &str, message: &str) {
        if let Ok(mut conn) = self.connection_log.lock() {
            conn.write_entry(level, message);
        }
    }
}

static GLOBAL_LOGGING: OnceLock<Arc<AppLogging>> = OnceLock::new();

pub fn set_global_logging(logging: Arc<AppLogging>) {
    let _ = GLOBAL_LOGGING.set(logging);
}

pub fn get_global_logging() -> Option<Arc<AppLogging>> {
    GLOBAL_LOGGING.get().cloned()
}

pub struct TracingFileLayer;

impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for TracingFileLayer {
    fn on_event(&self, event: &tracing::Event<'_>, _ctx: tracing_subscriber::layer::Context<'_, S>) {
        if let Some(logging) = GLOBAL_LOGGING.get() {
            let meta = event.metadata();
            let level = match *meta.level() {
                tracing::Level::ERROR => "ERROR",
                tracing::Level::WARN => "WARNING",
                tracing::Level::INFO => "INFO",
                tracing::Level::DEBUG => "DEBUG",
                tracing::Level::TRACE => "DEBUG",
            };
            struct MessageVisitor(String);
            impl tracing::field::Visit for MessageVisitor {
                fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                    if field.name() == "message" {
                        self.0 = format!("{value:?}");
                    } else {
                        if !self.0.is_empty() { self.0.push(' '); }
                        self.0.push_str(&format!("{}={:?}", field.name(), value));
                    }
                }
                fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
                    if field.name() == "message" {
                        self.0 = value.to_string();
                    } else {
                        if !self.0.is_empty() { self.0.push(' '); }
                        self.0.push_str(&format!("{}={}", field.name(), value));
                    }
                }
            }
            let mut visitor = MessageVisitor(String::new());
            event.record(&mut visitor);
            logging.log_app(level, &visitor.0);
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn test_logging_lifecycle_and_rotation() {
        let temp = tempdir().unwrap();
        let logs_dir = temp.path().join("logs");
        let logging = AppLogging::new(logs_dir.clone());
        logging.init();

        logging.log_app("INFO", "Application boot sequence initialized");
        logging.log_app("WARNING", "Potential degraded network detected");
        logging.log_connection("INFO", "Outbound TCP connection established to 1.1.1.1:443");

        let app_latest = logs_dir.join("app").join("latest.log");
        assert!(app_latest.exists());
        let app_text = fs::read_to_string(&app_latest).unwrap();
        assert!(app_text.contains("[INFO] [app] Application boot sequence initialized"));
        assert!(app_text.contains("[WARNING] [app] Potential degraded network detected"));

        let conn_latest = logs_dir.join("connections").join("latest.log");
        assert!(conn_latest.exists());
        let conn_text = fs::read_to_string(&conn_latest).unwrap();
        assert!(conn_text.contains("[INFO] [mihomo] Outbound TCP connection established to 1.1.1.1:443"));

        // Simulate application restart archiving previous latest.log
        let second_session = AppLogging::new(logs_dir.clone());
        second_session.init();
        second_session.log_app("INFO", "Second session started");

        let app_entries: Vec<_> = fs::read_dir(logs_dir.join("app")).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).collect();
        assert_eq!(app_entries.len(), 2, "Expected latest.log and one archived log");
        assert!(app_entries.iter().any(|name| name == "latest.log"));
        assert!(app_entries.iter().any(|name| name != "latest.log" && name.ends_with(".log")));
    }

    #[test]
    fn test_logging_prune_and_disabled_state() {
        let temp = tempdir().unwrap();
        let logs_dir = temp.path().join("logs");
        let mut file = LogFile::new(logs_dir.join("app"), "app");
        file.max_bytes = 200; // Force immediate rotation
        file.max_archives = 2;
        file.init();

        for i in 0..10 {
            file.write_entry("INFO", &format!("Log message payload {}", i));
        }

        let entries: Vec<_> = fs::read_dir(logs_dir.join("app")).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).collect();
        let archive_count = entries.iter().filter(|name| name.as_str() != "latest.log").count();
        assert!(archive_count <= 2, "Archives should be pruned down to max_archives");

        // Test disabled
        file.configure(false, 10, 20, 30);
        let before_size = fs::metadata(logs_dir.join("app").join("latest.log")).unwrap().len();
        file.write_entry("ERROR", "Should not be written");
        let after_size = fs::metadata(logs_dir.join("app").join("latest.log")).unwrap().len();
        assert_eq!(before_size, after_size);
    }
}
