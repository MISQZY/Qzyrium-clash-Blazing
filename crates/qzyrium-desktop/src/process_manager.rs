use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use tokio::process::{Child, Command};
use tokio::sync::Mutex;
use tracing::info;

pub struct MihomoSupervisor {
    child: Arc<Mutex<Option<Child>>>,
    binary_path: PathBuf,
}

impl MihomoSupervisor {
    pub fn new() -> Self {
        let binary_path = if Path::new("resources/sidecar/mihomo.exe").exists() {
            PathBuf::from("resources/sidecar/mihomo.exe")
        } else if Path::new("../resources/sidecar/mihomo.exe").exists() {
            PathBuf::from("../resources/sidecar/mihomo.exe")
        } else {
            PathBuf::from("resources/sidecar/mihomo.exe")
        };
        Self::with_binary(binary_path)
    }

    pub fn with_binary(binary_path: PathBuf) -> Self {
        Self {
            child: Arc::new(Mutex::new(None)),
            binary_path,
        }
    }

    pub async fn restart(&self, work_dir: &Path, config_path: &Path) -> Result<u32> {
        self.stop().await?;
        self.start(work_dir, config_path).await
    }

    pub async fn start(&self, work_dir: &Path, config_path: &Path) -> Result<u32> {
        self.stop().await?;

        info!("Starting Mihomo core: {:?} with config {:?}", self.binary_path, config_path);
        let mut cmd = Command::new(&self.binary_path);
        cmd.arg("-d")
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

        let child = cmd.spawn().with_context(|| format!("Failed to spawn {:?}", self.binary_path))?;
        let pid = child.id().unwrap_or(0);
        info!("Mihomo core spawned with PID: {}", pid);

        *self.child.lock().await = Some(child);
        Ok(pid)
    }

    pub async fn stop(&self) -> Result<()> {
        let mut lock = self.child.lock().await;
        if let Some(mut child) = lock.take() {
            let _ = child.kill().await;
            info!("Mihomo core process stopped");
        }
        Ok(())
    }

    pub async fn is_running(&self) -> bool {
        let mut lock = self.child.lock().await;
        if let Some(ref mut child) = *lock {
            match child.try_wait() {
                Ok(None) => true,
                _ => false,
            }
        } else {
            false
        }
    }
}
