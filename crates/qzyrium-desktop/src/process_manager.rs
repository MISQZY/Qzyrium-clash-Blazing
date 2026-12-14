use anyhow::{bail, Context, Result};
use qzyrium_core::{KernelFailure, KernelFailureKind, LogMessage, LogSource, MihomoApiClient};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::{broadcast, Mutex};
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
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("resources").join(subpath));
        candidates.push(cwd.join("extra").join(subpath));
        candidates.push(cwd.join("..").join("resources").join(subpath));
    }
    candidates.into_iter().find(|p| p.exists())
}

/// Ensure required GeoIP/GeoSite databases are copied into `run_dir` before Mihomo starts.
pub fn install_geo_resources(run_dir: &Path) {
    let _ = std::fs::create_dir_all(run_dir);
    for (src_name, dst_name) in [
        ("files/country.mmdb", "Country.mmdb"),
        ("files/country.mmdb", "country.mmdb"),
        ("files/geoip.dat", "geoip.dat"),
        ("files/geosite.dat", "geosite.dat"),
    ] {
        let dst = run_dir.join(dst_name);
        if !dst.exists() {
            if let Some(src) = resolve_resource_file(src_name) {
                if let Err(e) = std::fs::copy(&src, &dst) {
                    warn!("Failed to copy {:?} -> {:?}: {}", src, dst, e);
                } else {
                    info!("Installed geo resource {:?}", dst_name);
                }
            }
        }
    }
}

pub fn classify_kernel_failure(stderr_text: &str) -> KernelFailure {
    let lower = stderr_text.to_ascii_lowercase();
    if lower.contains("access is denied")
        || lower.contains("operation not permitted")
        || lower.contains("requires elevation")
        || (lower.contains("tun") && (lower.contains("privilege") || lower.contains("permission")))
    {
        return KernelFailure {
            kind: KernelFailureKind::TunElevationRequired,
            message: "TUN mode requires Administrator privileges".into(),
            details: Some(stderr_text.trim().to_string()),
        };
    }
    if lower.contains("wintun") || lower.contains("tun") && lower.contains("error") {
        return KernelFailure {
            kind: KernelFailureKind::TunDriverError,
            message: "Failed to initialize TUN network interface".into(),
            details: Some(stderr_text.trim().to_string()),
        };
    }
    if lower.contains("bind:")
        || lower.contains("address already in use")
        || lower.contains("only one usage of each socket")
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
        Self {
            child: Arc::new(Mutex::new(None)),
            lifecycle_lock: Arc::new(Mutex::new(())),
            binary_path: Arc::new(Mutex::new(binary_path)),
            log_tx,
        }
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
        let mut cmd = Command::new(&bin);
        cmd.kill_on_drop(true);
        cmd.arg("-v").stdout(Stdio::piped()).stderr(Stdio::piped());
        #[cfg(windows)]
        {
            const CREATE_NO_WINDOW: u32 = 0x08000000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        match tokio::time::timeout(Duration::from_secs(8), cmd.output()).await {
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
        install_geo_resources(work_dir);
        let mut cmd = Command::new(&bin);
        cmd.kill_on_drop(true);
        cmd.arg("-t")
            .arg("-d")
            .arg(work_dir)
            .arg("-f")
            .arg(config_path)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            const CREATE_NO_WINDOW: u32 = 0x08000000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let out = tokio::time::timeout(Duration::from_secs(20), cmd.output())
            .await
            .context("Timed out validating config")?
            .context("Failed to run mihomo -t")?;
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

        install_geo_resources(work_dir);

        info!(
            "Starting Mihomo core: {:?} with config {:?}",
            bin, config_path
        );
        let mut cmd = Command::new(&bin);
        cmd.kill_on_drop(true);
        cmd.arg("-d").arg(work_dir).arg("-f").arg(config_path);
        if let Some(cp) = controller_port {
            cmd.arg("-ext-ctl").arg(format!("127.0.0.1:{}", cp));
        }
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

        #[cfg(windows)]
        {
            const CREATE_NO_WINDOW: u32 = 0x08000000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let mut child = cmd
            .spawn()
            .with_context(|| format!("Failed to spawn {:?}", bin))?;
        let pid = child.id().unwrap_or(0);
        info!("Mihomo core spawned with PID: {}", pid);

        // Drain stdout & stderr asynchronously so OS pipe buffers NEVER fill and deadlock Mihomo!
        if let Some(stdout) = child.stdout.take() {
            let tx = self.log_tx.clone();
            tokio::spawn(async move {
                let mut reader = BufReader::new(stdout).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    let level = detect_log_level(trimmed);
                    let _ = tx.send(LogMessage {
                        log_type: level,
                        payload: trimmed.to_string(),
                        time: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
                        source: LogSource::App,
                        timestamp_ms: chrono::Utc::now().timestamp_millis(),
                    });
                }
            });
        }

        if let Some(stderr) = child.stderr.take() {
            let tx = self.log_tx.clone();
            tokio::spawn(async move {
                let mut reader = BufReader::new(stderr).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    let level = detect_log_level(trimmed);
                    let _ = tx.send(LogMessage {
                        log_type: level,
                        payload: trimmed.to_string(),
                        time: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
                        source: LogSource::App,
                        timestamp_ms: chrono::Utc::now().timestamp_millis(),
                    });
                }
            });
        }

        *self.child.lock().await = Some(child);
        Ok(pid)
    }

    /// Wait until Mihomo REST controller responds to `/version` (up to `timeout`).
    pub async fn wait_controller_ready(
        &self,
        api: &MihomoApiClient,
        timeout: Duration,
    ) -> Result<String> {
        let deadline = tokio::time::Instant::now() + timeout;
        loop {
            if !self.is_running().await {
                bail!("Mihomo process exited unexpectedly during startup");
            }
            if let Ok(ver) = api.get_version().await {
                return Ok(ver);
            }
            if tokio::time::Instant::now() >= deadline {
                bail!("Timed out waiting for Mihomo controller API");
            }
            tokio::time::sleep(Duration::from_millis(120)).await;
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
        let mut lock = self.child.lock().await;
        if let Some(child) = lock.as_mut() {
            if child.try_wait()?.is_some() {
                *lock = None;
                return Ok(());
            }
            if let Some(client) = api {
                // Gracefully tear down TUN interface and close connections before killing
                let _ = tokio::time::timeout(
                    Duration::from_millis(600),
                    client.patch_configs(serde_json::json!({ "tun": { "enable": false } })),
                )
                .await;
                let _ = tokio::time::timeout(
                    Duration::from_millis(400),
                    client.close_all_connections(),
                )
                .await;
            }
            if child.try_wait()?.is_none() {
                child.kill().await?;
            }
            *lock = None;
            info!("Mihomo core process stopped");
        }
        Ok(())
    }

    pub async fn is_running(&self) -> bool {
        let mut lock = self.child.lock().await;
        if let Some(ref mut child) = *lock {
            matches!(child.try_wait(), Ok(None))
        } else {
            false
        }
    }
}

fn detect_log_level(line: &str) -> String {
    let lower = line.to_ascii_lowercase();
    if lower.contains("level=error") || lower.contains("level=fatal") || lower.contains("error") {
        "error".to_string()
    } else if lower.contains("level=warning")
        || lower.contains("level=warn")
        || lower.contains("warn")
    {
        "warning".to_string()
    } else if lower.contains("level=debug") {
        "debug".to_string()
    } else {
        "info".to_string()
    }
}
