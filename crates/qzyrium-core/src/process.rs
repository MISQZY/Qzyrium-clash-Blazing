//! Shared subprocess helpers (hidden Windows console window flags, System32 binary resolution,
//! Mihomo runtime command builder, and Mihomo `-t` config validation runner).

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

/// Build a configured `tokio::process::Command` for launching Mihomo with standard flags,
/// hidden Windows console window, piped stdio, `kill_on_drop(true)`, and Go GC/memory tuning.
pub fn build_mihomo_command(
    bin: &Path,
    run_dir: &Path,
    cfg: &Path,
    ext_ctl: Option<u16>,
    low_mem: bool,
) -> tokio::process::Command {
    let mut cmd = hidden_tokio_command(bin);
    cmd.kill_on_drop(true)
        .arg("-d")
        .arg(run_dir)
        .arg("-f")
        .arg(cfg);
    if let Some(port) = ext_ctl {
        cmd.arg("-ext-ctl").arg(format!("127.0.0.1:{}", port));
    }
    cmd.env("GOGC", if low_mem { "20" } else { "35" })
        .env("GOMEMLIMIT", if low_mem { "32MiB" } else { "48MiB" })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    cmd
}

/// Extract a concise error summary from a failed `mihomo -t` process output.
pub fn format_mihomo_test_error(output: &std::process::Output) -> String {
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let lines: Vec<&str> = stderr
        .lines()
        .chain(stdout.lines())
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if let Some(err_line) = lines.iter().rev().find(|l| {
        let low = l.to_ascii_lowercase();
        low.contains("fatal") || low.contains("error") || low.contains("failed")
    }) {
        (*err_line).to_string()
    } else if !lines.is_empty() {
        lines.join(" | ")
    } else {
        "Mihomo config test failed".to_string()
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_mihomo_test_error_prefers_fatal_or_error_line() {
        let out = std::process::Output {
            status: std::process::ExitStatus::default(),
            stdout: b"time=\"2026-01-01\" level=info msg=\"Start initial configuration\"\ntime=\"2026-01-01\" level=fatal msg=\"Parse config error: invalid YAML\"\n".to_vec(),
            stderr: Vec::new(),
        };
        let detail = format_mihomo_test_error(&out);
        assert!(detail.contains("level=fatal"));
        assert!(detail.contains("invalid YAML"));
    }

    #[test]
    fn format_mihomo_test_error_falls_back_when_empty() {
        let out = std::process::Output {
            status: std::process::ExitStatus::default(),
            stdout: Vec::new(),
            stderr: Vec::new(),
        };
        assert_eq!(format_mihomo_test_error(&out), "Mihomo config test failed");
    }
}
