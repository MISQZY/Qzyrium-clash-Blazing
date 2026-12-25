use anyhow::{bail, Context, Result};
use qzyrium_core::geo::{sync_geo_file, GEO_FILES};
pub use qzyrium_core::log_format::detect_log_level;
use qzyrium_core::log_format::parse_mihomo_log_message;
use qzyrium_core::process::{
    build_mihomo_command, format_mihomo_test_error, hidden_tokio_command, run_mihomo_config_test,
    SIDECAR_REL_PATH,
};
pub use qzyrium_core::process::classify_kernel_failure;
use qzyrium_core::{LogMessage, MihomoApiClient};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};
use tokio::process::Child;
use tokio::sync::{broadcast, watch, Mutex};
use tracing::{info, warn};

pub fn resolve_resource_file(subpath: &str) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("resources").join(subpath));
            candidates.push(dir.join(subpath));
            if let Some(parent) = dir.parent() {
                candidates.push(parent.join("resources").join(subpath));
                if let Some(gp) = parent.parent() {
                    candidates.push(gp.join("resources").join(subpath));
                }
            }
        }
    }
    // Only allow current working directory fallback in dev/test builds (never in release builds
    // or when elevated) so an untrusted CWD cannot supply bundled binaries.
    #[cfg(debug_assertions)]
    if !crate::elevation::is_elevated() {
        if let Ok(cwd) = std::env::current_dir() {
            candidates.push(cwd.join("resources").join(subpath));
            candidates.push(cwd.join("extra").join(subpath));
            candidates.push(cwd.join("..").join("resources").join(subpath));
        }
    }
    candidates.into_iter().find(|p| p.exists())
}

/// Ensure required GeoIP/GeoSite databases are copied into `run_dir` before Mihomo starts,
/// refreshing existing copies when bundled resources are newer (e.g., after an app upgrade).
pub fn install_geo_resources(run_dir: &Path) {
    let _ = std::fs::create_dir_all(run_dir);
    for &file in GEO_FILES {
        let Some(src) = resolve_resource_file(&format!("files/{file}")) else {
            continue;
        };
        let dst_names: &[&str] = if file == "country.mmdb" {
            if cfg!(windows) {
                &["Country.mmdb"]
            } else {
                &["Country.mmdb", "country.mmdb"]
            }
        } else {
            &[file]
        };
        for &dst_name in dst_names {
            let dst = run_dir.join(dst_name);
            match sync_geo_file(&src, &dst) {
                Ok(true) => info!("Installed/refreshed geo resource {:?}", dst_name),
                Ok(false) => {}
                Err(e) => warn!("Failed to install {:?} -> {:?}: {}", src, dst, e),
            }
        }
    }
}

pub struct MihomoSupervisor {
    child: Arc<Mutex<Option<Child>>>,
    lifecycle_lock: Arc<Mutex<()>>,
    binary_path: Arc<Mutex<PathBuf>>,
    log_tx: broadcast::Sender<LogMessage>,
    running_tx: watch::Sender<bool>,
    recent_stderr: Arc<std::sync::Mutex<Vec<String>>>,
    low_memory_mode: std::sync::atomic::AtomicBool,
}

impl Default for MihomoSupervisor {
    fn default() -> Self {
        Self::new()
    }
}

impl MihomoSupervisor {
    pub fn new() -> Self {
        let subpath = SIDECAR_REL_PATH
            .strip_prefix("resources/")
            .unwrap_or(SIDECAR_REL_PATH);
        let binary_path =
            resolve_resource_file(subpath).unwrap_or_else(|| PathBuf::from(SIDECAR_REL_PATH));
        Self::with_binary(binary_path)
    }

    pub fn with_binary(binary_path: PathBuf) -> Self {
        let (log_tx, _) = broadcast::channel(512);
        let (running_tx, _) = watch::channel(false);
        Self {
            child: Arc::new(Mutex::new(None)),
            lifecycle_lock: Arc::new(Mutex::new(())),
            binary_path: Arc::new(Mutex::new(binary_path)),
            log_tx,
            running_tx,
            recent_stderr: Arc::new(std::sync::Mutex::new(Vec::new())),
            low_memory_mode: std::sync::atomic::AtomicBool::new(false),
        }
    }

    pub fn set_low_memory_mode(&self, enabled: bool) {
        self.low_memory_mode
            .store(enabled, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn low_memory_mode(&self) -> bool {
        self.low_memory_mode
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    pub fn subscribe_running(&self) -> watch::Receiver<bool> {
        self.running_tx.subscribe()
    }

    pub fn recent_stderr_summary(&self) -> String {
        self.recent_stderr
            .lock()
            .map(|buf| buf.join("\n"))
            .unwrap_or_default()
    }

    pub fn subscribe_logs(&self) -> broadcast::Receiver<LogMessage> {
        self.log_tx.subscribe()
    }

    pub async fn binary_path(&self) -> PathBuf {
        self.binary_path.lock().await.clone()
    }

    pub async fn set_binary_path(&self, path: PathBuf) {
        *self.binary_path.lock().await = path;
    }

    /// Query installed Mihomo binary version via `mihomo -v`.
    pub async fn get_binary_version(&self) -> String {
        let bin = self.binary_path().await;
        if !bin.exists() {
            return "not installed".to_string();
        }
        let mut cmd = hidden_tokio_command(&bin);
        cmd.kill_on_drop(true)
            .arg("-v")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let Ok(child) = cmd.spawn() else {
            return "unknown".to_string();
        };
        #[cfg(windows)]
        let _ = crate::process_job::protect_core(&child);
        match tokio::time::timeout(Duration::from_secs(8), child.wait_with_output()).await {
            Ok(Ok(out)) if out.status.success() => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                let stderr = String::from_utf8_lossy(&out.stderr);
                stdout
                    .lines()
                    .chain(stderr.lines())
                    .map(str::trim)
                    .find(|l| !l.is_empty())
                    .unwrap_or("unknown")
                    .to_string()
            }
            _ => "unknown".to_string(),
        }
    }

    /// Run `mihomo -t -d <work_dir> -f <config_path>` to validate configuration before starting.
    pub async fn validate_config(&self, work_dir: &Path, config_path: &Path) -> Result<()> {
        let bin = self.binary_path().await;
        if !bin.exists() {
            bail!("Mihomo binary not found at {:?}", bin);
        }
        let wd = work_dir.to_path_buf();
        let _ = tokio::task::spawn_blocking(move || install_geo_resources(&wd)).await;
        let out = run_mihomo_config_test(&bin, work_dir, config_path, Duration::from_secs(20))
            .await?;
        if !out.status.success() {
            let detail = format_mihomo_test_error(&out);
            let fail = classify_kernel_failure(&detail);
            bail!("{}: {}", fail.message, fail.details.unwrap_or(detail));
        }
        Ok(())
    }

    pub async fn restart(&self, work_dir: &Path, config_path: &Path) -> Result<u32> {
        self.stop().await?;
        self.start(work_dir, config_path).await
    }

    pub async fn start(&self, work_dir: &Path, config_path: &Path) -> Result<u32> {
        self.start_with_controller(work_dir, config_path, None)
            .await
    }

    pub async fn start_with_controller(
        &self,
        work_dir: &Path,
        config_path: &Path,
        controller_port: Option<u16>,
    ) -> Result<u32> {
        let _guard = self.lifecycle_lock.lock().await;
        self.stop_inner(None).await?;

        let bin = self.binary_path().await;
        if !bin.exists() {
            bail!("Mihomo binary not found at {:?}", bin);
        }

        let wd = work_dir.to_path_buf();
        let _ = tokio::task::spawn_blocking(move || install_geo_resources(&wd)).await;
        if let Ok(mut buf) = self.recent_stderr.lock() {
            buf.clear();
        }

        info!(
            "Starting Mihomo core: {:?} with config {:?}",
            bin, config_path
        );
        let low_mem = self
            .low_memory_mode
            .load(std::sync::atomic::Ordering::Relaxed);
        let mut cmd = build_mihomo_command(&bin, work_dir, config_path, controller_port, low_mem);
        if !crate::elevation::is_elevated() {
            if let Ok(mem_limit) = std::env::var("QZYRIUM_MIHOMO_MEMLIMIT") {
                let trimmed = mem_limit.trim();
                let valid = trimmed
                    .strip_suffix("GiB")
                    .or_else(|| trimmed.strip_suffix("MiB"))
                    .or_else(|| trimmed.strip_suffix("KiB"))
                    .or_else(|| trimmed.strip_suffix('B'))
                    .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
                if valid {
                    cmd.env("GOMEMLIMIT", trimmed);
                } else {
                    tracing::warn!(mem_limit = %trimmed, "Ignoring invalid QZYRIUM_MIHOMO_MEMLIMIT");
                }
            }
        }

        let mut child = cmd
            .spawn()
            .with_context(|| format!("Failed to spawn {:?}", bin))?;
        #[cfg(windows)]
        if let Err(error) = crate::process_job::protect_core(&child) {
            tracing::warn!("Job Object assignment failed ({error}); killing child");
            let _ = child.kill().await;
            let _ = tokio::time::timeout(Duration::from_secs(3), child.wait()).await;
            return Err(anyhow::anyhow!("{error}"));
        }
        let pid = child.id().unwrap_or(0);
        info!("Mihomo core spawned with PID: {}", pid);

        // Drain stdout & stderr asynchronously so OS pipe buffers NEVER fill and deadlock Mihomo!
        // Tag Mihomo stdout/stderr as LogSource::Mihomo (not LogSource::App).
        if let Some(stdout) = child.stdout.take() {
            spawn_mihomo_pipe_reader(
                stdout,
                self.log_tx.clone(),
                self.recent_stderr.clone(),
                false,
            );
        }
        if let Some(stderr) = child.stderr.take() {
            spawn_mihomo_pipe_reader(
                stderr,
                self.log_tx.clone(),
                self.recent_stderr.clone(),
                true,
            );
        }

        *self.child.lock().await = Some(child);
        let _ = self.running_tx.send(true);
        Ok(pid)
    }

    /// Wait until Mihomo REST controller responds to `/version` and `/proxies` (up to `timeout`).
    pub async fn wait_controller_ready(
        &self,
        api: &MihomoApiClient,
        timeout: Duration,
    ) -> Result<String> {
        let res = api
            .wait_ready(timeout, || match self.child.try_lock() {
                Ok(mut lock) => match lock.as_mut() {
                    Some(child) => matches!(child.try_wait(), Ok(None)),
                    None => false,
                },
                Err(_) => true,
            })
            .await;
        match res {
            Ok(ver) => Ok(ver),
            Err(err) => {
                if !self.is_running().await {
                    // Allow async stdout/stderr reader tasks a brief moment to flush final lines
                    tokio::time::sleep(Duration::from_millis(120)).await;
                    let stderr = self.recent_stderr_summary();
                    if stderr.is_empty() {
                        bail!("Mihomo process exited unexpectedly during startup");
                    }
                    let fail = classify_kernel_failure(&stderr);
                    bail!("{}: {}", fail.message, fail.details.unwrap_or_default());
                }
                Err(err)
            }
        }
    }

    pub async fn stop(&self) -> Result<()> {
        let _guard = self.lifecycle_lock.lock().await;
        self.stop_inner(None).await
    }

    pub async fn stop_graceful(&self, api: &MihomoApiClient) -> Result<()> {
        let _guard = self.lifecycle_lock.lock().await;
        self.stop_inner(Some(api)).await
    }

    async fn stop_inner(&self, api: Option<&MihomoApiClient>) -> Result<()> {
        let is_alive = {
            let mut lock = self.child.lock().await;
            match lock.as_mut() {
                Some(child) => {
                    if child.try_wait()?.is_some() {
                        *lock = None;
                        false
                    } else {
                        true
                    }
                }
                None => false,
            }
        };

        if !is_alive {
            let _ = self.running_tx.send(false);
            return Ok(());
        }

        // Perform HTTP graceful shutdown OUTSIDE `self.child` mutex so `is_running()` never stalls!
        // Give Windows enough time to tear down Wintun, restore IP routes, and release DNS settings
        // so hard termination never leaves stale routes or adapters behind.
        if let Some(client) = api {
            client.graceful_teardown_tun().await;
        }

        let mut lock = self.child.lock().await;
        if let Some(child) = lock.as_mut() {
            if child.try_wait()?.is_none() {
                #[cfg(unix)]
                if let Some(pid) = child.id() {
                    unsafe {
                        libc::kill(pid as libc::pid_t, libc::SIGTERM);
                    }
                    let _ = tokio::time::timeout(Duration::from_millis(800), child.wait()).await;
                }
                if child.try_wait()?.is_none() {
                    child.kill().await?;
                    let _ = tokio::time::timeout(Duration::from_secs(3), child.wait()).await;
                }
            }
            *lock = None;
            info!("Mihomo core process stopped");
        }
        let _ = self.running_tx.send(false);
        Ok(())
    }

    pub async fn is_running(&self) -> bool {
        let mut lock = self.child.lock().await;
        let running = if let Some(ref mut child) = *lock {
            matches!(child.try_wait(), Ok(None))
        } else {
            false
        };
        if !running && *self.running_tx.borrow() {
            let _ = self.running_tx.send(false);
        }
        running
    }
}

fn spawn_mihomo_pipe_reader<R: AsyncRead + Unpin + Send + 'static>(
    reader: R,
    tx: broadcast::Sender<LogMessage>,
    err_buf: Arc<std::sync::Mutex<Vec<String>>>,
    always_record_stderr: bool,
) {
    tokio::spawn(async move {
        let mut lines = BufReader::new(reader).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let Some(msg) = parse_mihomo_log_message(&line) else {
                continue;
            };
            if always_record_stderr || msg.log_type == "error" {
                if let Ok(mut buf) = err_buf.lock() {
                    if buf.len() >= 16 {
                        buf.remove(0);
                    }
                    const MAX_STDERR_LINE_BYTES: usize = 4096;
                    let mut entry = msg.payload.clone();
                    if entry.len() > MAX_STDERR_LINE_BYTES {
                        let mut end = MAX_STDERR_LINE_BYTES;
                        while end > 0 && !entry.is_char_boundary(end) {
                            end -= 1;
                        }
                        entry.truncate(end);
                        entry.push_str("...[truncated]");
                    }
                    buf.push(entry);
                }
            }
            let _ = tx.send(msg);
        }
    });
}
