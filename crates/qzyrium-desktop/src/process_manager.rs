use anyhow::{bail, Context, Result};
use qzyrium_core::process::{hidden_tokio_command, run_mihomo_config_test};
use qzyrium_core::{KernelFailure, KernelFailureKind, LogMessage, LogSource, MihomoApiClient};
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
    // Never fall back to current working directory when running with elevated privileges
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
    let pairs: &[(&str, &str)] = if cfg!(windows) {
        &[
            ("files/country.mmdb", "Country.mmdb"),
            ("files/geoip.dat", "geoip.dat"),
            ("files/geosite.dat", "geosite.dat"),
        ]
    } else {
        &[
            ("files/country.mmdb", "Country.mmdb"),
            ("files/country.mmdb", "country.mmdb"),
            ("files/geoip.dat", "geoip.dat"),
            ("files/geosite.dat", "geosite.dat"),
        ]
    };
    for (src_name, dst_name) in pairs {
        let dst = run_dir.join(dst_name);
        let Some(src) = resolve_resource_file(src_name) else {
            continue;
        };
        let needs_copy = match (std::fs::metadata(&src), std::fs::metadata(&dst)) {
            (_, Err(_)) => true,
            (Ok(sm), Ok(dm)) => {
                dm.len() == 0
                    || sm
                        .modified()
                        .ok()
                        .zip(dm.modified().ok())
                        .is_some_and(|(s_mt, d_mt)| s_mt > d_mt)
            }
            _ => false,
        };
        if needs_copy {
            if dst_name.eq_ignore_ascii_case("Country.mmdb") {
                qzyrium_core::geo::LocalGeoIp::clear_cache();
            }
            let copy_res = std::fs::read(&src)
                .map_err(anyhow::Error::from)
                .and_then(|bytes| qzyrium_core::atomic::write_atomic(&dst, &bytes, false));
            if let Err(e) = copy_res {
                warn!("Failed to install {:?} -> {:?}: {}", src, dst, e);
            } else {
                info!("Installed/refreshed geo resource {:?}", dst_name);
            }
        }
    }
}

pub fn classify_kernel_failure(stderr_text: &str) -> KernelFailure {
    let lower = stderr_text.to_ascii_lowercase();
    if lower.contains("access is denied")
        || lower.contains("отказано в доступе")
        || lower.contains("operation not permitted")
        || lower.contains("eacces")
        || lower.contains("eperm")
        || lower.contains("requires elevation")
        || (lower.contains("tun") && (lower.contains("privilege") || lower.contains("permission")))
    {
        return KernelFailure {
            kind: KernelFailureKind::TunElevationRequired,
            message: "TUN mode requires Administrator privileges".into(),
            details: Some(stderr_text.trim().to_string()),
        };
    }
    if lower.contains("wintun") || (lower.contains("tun") && lower.contains("error")) {
        return KernelFailure {
            kind: KernelFailureKind::TunDriverError,
            message: "Failed to initialize TUN network interface".into(),
            details: Some(stderr_text.trim().to_string()),
        };
    }
    if lower.contains("bind:")
        || lower.contains("address already in use")
        || lower.contains("eaddrinuse")
        || lower.contains("10048")
        || lower.contains("only one usage of each socket")
        || lower.contains("разрешается только одно использование")
    {
        return KernelFailure {
            kind: KernelFailureKind::PortInUse,
            message: "Configured port is already in use by another application".into(),
            details: Some(stderr_text.trim().to_string()),
        };
    }
    if lower.contains("unmarshal") || lower.contains("configuration") || lower.contains("invalid") {
        return KernelFailure {
            kind: KernelFailureKind::InvalidConfig,
            message: "Mihomo configuration validation failed".into(),
            details: Some(stderr_text.trim().to_string()),
        };
    }
    KernelFailure {
        kind: KernelFailureKind::ProcessExited,
        message: "Mihomo core failed to start".into(),
        details: if stderr_text.trim().is_empty() {
            None
        } else {
            Some(stderr_text.trim().to_string())
        },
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
        let bin = if cfg!(windows) {
            "sidecar/mihomo.exe"
        } else {
            "sidecar/mihomo"
        };
        let binary_path =
            resolve_resource_file(bin).unwrap_or_else(|| PathBuf::from("resources").join(bin));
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
                let text = String::from_utf8_lossy(&out.stdout);
                text.lines().next().unwrap_or("unknown").trim().to_string()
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
            let combined = format!(
                "{}\n{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            let fail = classify_kernel_failure(&combined);
            bail!("{}: {}", fail.message, fail.details.unwrap_or_default());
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
        let mut cmd = hidden_tokio_command(&bin);
        cmd.kill_on_drop(true);
        cmd.arg("-d").arg(work_dir).arg("-f").arg(config_path);
        if let Some(cp) = controller_port {
            cmd.arg("-ext-ctl").arg(format!("127.0.0.1:{}", cp));
        }
        let low_mem = self
            .low_memory_mode
            .load(std::sync::atomic::Ordering::Relaxed);
        let mem_limit = std::env::var("QZYRIUM_MIHOMO_MEMLIMIT").unwrap_or_else(|_| {
            if low_mem {
                "32MiB".to_string()
            } else {
                "48MiB".to_string()
            }
        });
        cmd.env("GOGC", if low_mem { "20" } else { "35" });
        cmd.env("GOMEMLIMIT", mem_limit);
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

        let mut child = cmd
            .spawn()
            .with_context(|| format!("Failed to spawn {:?}", bin))?;
        #[cfg(windows)]
        if let Err(error) = crate::process_job::protect_core(&child) {
            tracing::warn!("Job Object assignment failed ({error}); killing child");
            let _ = child.kill().await;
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
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let (parsed_level, payload) =
                qzyrium_core::log_format::parse_mihomo_log_line(trimmed);
            if payload.is_empty() {
                continue;
            }
            let level = parsed_level
                .map(str::to_string)
                .unwrap_or_else(|| detect_log_level(trimmed));
            if always_record_stderr || level == "error" {
                if let Ok(mut buf) = err_buf.lock() {
                    if buf.len() >= 16 {
                        buf.remove(0);
                    }
                    buf.push(payload.clone());
                }
            }
            let _ = tx.send(LogMessage {
                log_type: level,
                payload,
                time: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
                source: LogSource::Mihomo,
                timestamp_ms: chrono::Utc::now().timestamp_millis(),
            });
        }
    });
}

pub fn detect_log_level(line: &str) -> String {
    let lower = line.to_ascii_lowercase();
    if lower.contains("level=error")
        || lower.contains("level=fatal")
        || lower.starts_with("erro[")
        || lower.starts_with("fata[")
        || lower.contains(" [error] ")
        || lower.contains(" fatal ")
    {
        "error".to_string()
    } else if lower.contains("level=warning")
        || lower.contains("level=warn")
        || lower.starts_with("warn[")
        || lower.contains(" [warn] ")
        || lower.contains(" [warning] ")
    {
        "warning".to_string()
    } else if lower.contains("level=debug") || lower.starts_with("debu[") {
        "debug".to_string()
    } else {
        "info".to_string()
    }
}
