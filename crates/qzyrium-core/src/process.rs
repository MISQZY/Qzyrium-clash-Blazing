//! Shared subprocess helpers (hidden Windows console window flags, System32 binary resolution,
//! and Mihomo `-t` config validation runner).

use anyhow::{Context, Result};
use std::ffi::OsStr;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

#[cfg(windows)]
pub const CREATE_NO_WINDOW: u32 = 0x08000000;

/// Create a `std::process::Command` that suppresses console windows on Windows.
pub fn hidden_std_command(program: impl AsRef<OsStr>) -> std::process::Command {
    #[allow(unused_mut)]
    let mut cmd = std::process::Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Create a `tokio::process::Command` that suppresses console windows on Windows.
pub fn hidden_tokio_command(program: impl AsRef<OsStr>) -> tokio::process::Command {
    #[allow(unused_mut)]
    let mut cmd = tokio::process::Command::new(program);
    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Resolve an absolute executable path inside `%SystemRoot%\System32` (prevents PATH hijacking).
#[cfg(windows)]
pub fn system32_binary(name: &str) -> std::path::PathBuf {
    let root = std::env::var_os("SystemRoot")
        .or_else(|| std::env::var_os("WINDIR"))
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Windows"));
    root.join("System32").join(name)
}

/// Execute `mihomo -t -d <run_dir> -f <config_path>` with a timeout and captured output.
pub async fn run_mihomo_config_test(
    mihomo_binary: &Path,
    run_dir: &Path,
    config_path: &Path,
    timeout: Duration,
) -> Result<std::process::Output> {
    let mut cmd = hidden_tokio_command(mihomo_binary);
    cmd.kill_on_drop(true)
        .arg("-t")
        .arg("-d")
        .arg(run_dir)
        .arg("-f")
        .arg(config_path)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let child = cmd
        .spawn()
        .with_context(|| format!("Failed to spawn Mihomo validator {:?}", mihomo_binary))?;
    tokio::time::timeout(timeout, child.wait_with_output())
        .await
        .map_err(|_| {
            anyhow::anyhow!(
                "Mihomo config validation timed out after {}s",
                timeout.as_secs()
            )
        })?
        .context("Failed to wait for Mihomo validation process")
}
