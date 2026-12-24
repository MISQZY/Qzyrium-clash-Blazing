//! Shared subprocess helpers (hidden Windows console window flags, System32 binary resolution,
//! Mihomo runtime command builder, and Mihomo `-t` config validation runner).

use crate::atomic::write_atomic;
use crate::models::{KernelFailure, KernelFailureKind};
use anyhow::{bail, Context, Result};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

/// Platform-specific Mihomo core executable filename.
#[cfg(windows)]
pub const CORE_BINARY_NAME: &str = "mihomo.exe";
#[cfg(not(windows))]
pub const CORE_BINARY_NAME: &str = "mihomo";

/// Relative path to the bundled Mihomo sidecar executable inside resources.
#[cfg(windows)]
pub const SIDECAR_REL_PATH: &str = "resources/sidecar/mihomo.exe";
#[cfg(not(windows))]
pub const SIDECAR_REL_PATH: &str = "resources/sidecar/mihomo";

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

/// Classify a Mihomo core startup/validation failure from stderr or validator output.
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

/// Quote a single command-line argument using Windows `CommandLineToArgvW` escaping rules.
pub fn quote_windows_arg(arg: &str) -> String {
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        match ch {
            '\\' => backslashes += 1,
            '"' => {
                for _ in 0..(backslashes * 2 + 1) {
                    out.push('\\');
                }
                out.push('"');
                backslashes = 0;
            }
            _ => {
                for _ in 0..backslashes {
                    out.push('\\');
                }
                backslashes = 0;
                out.push(ch);
            }
        }
    }
    for _ in 0..(backslashes * 2) {
        out.push('\\');
    }
    out.push('"');
    out
}

/// Return `true` if `path` exists, is a regular file, and has any Unix execute bit set.
#[cfg(unix)]
pub fn is_executable_file(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .is_ok_and(|m| m.is_file() && (m.permissions().mode() & 0o111 != 0))
}

/// Search `candidates` for an executable file, accepting both absolute paths
/// (e.g. `"/usr/bin/pkexec"`) and bare command names resolved via `PATH`.
#[cfg(unix)]
pub fn find_unix_bin(candidates: &[&str]) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH");
    for candidate in candidates {
        let p = Path::new(candidate);
        if p.is_absolute() {
            if is_executable_file(p) {
                return Some(p.to_path_buf());
            }
        } else if let Some(ref pv) = path_var {
            for dir in std::env::split_paths(pv) {
                let full = dir.join(p);
                if is_executable_file(&full) {
                    return Some(full);
                }
            }
        }
    }
    None
}

/// Resolve an absolute executable path inside the Windows System32 directory
/// via `GetSystemDirectoryW` (never trusting `SystemRoot`/`WINDIR` env vars or `PATH`).
#[cfg(windows)]
pub fn system32_binary(name: &str) -> std::path::PathBuf {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetSystemDirectoryW(lp_buffer: *mut u16, u_size: u32) -> u32;
    }

    let mut buf = [0u16; 260];
    let len = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    let sys_dir = if len > 0 && len < buf.len() {
        std::path::PathBuf::from(String::from_utf16_lossy(&buf[..len]))
    } else {
        std::path::PathBuf::from(r"C:\Windows\System32")
    };
    sys_dir.join(name)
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

/// Validate a staged Mihomo config file via `mihomo -t` with a 15-second timeout.
pub async fn validate_staged_config(
    mihomo_bin: &Path,
    run_dir: &Path,
    staged_path: &Path,
) -> Result<()> {
    let out =
        run_mihomo_config_test(mihomo_bin, run_dir, staged_path, Duration::from_secs(15)).await?;
    if !out.status.success() {
        bail!(
            "Mihomo configuration validation failed: {}",
            format_mihomo_test_error(&out)
        );
    }
    Ok(())
}

/// Back up an existing `active` config into `backup` (when `active` exists), atomically promote
/// `staged` into `active`, and remove `staged`. Returns `Ok(true)` if a previous `active` config
/// was backed up, or `Ok(false)` if no prior `active` config existed.
pub fn backup_and_promote_config(staged: &Path, active: &Path, backup: &Path) -> Result<bool> {
    let had_backup = if active.try_exists()? {
        crate::atomic::copy_file_atomic_with_limit(active, backup, u64::MAX, None, false)
            .with_context(|| format!("Failed to write config backup {}", backup.display()))?;
        true
    } else {
        let _ = std::fs::remove_file(backup);
        false
    };
    if let Err(_rename_err) = crate::atomic::rename_with_retry(staged, active) {
        crate::atomic::copy_file_atomic_with_limit(staged, active, u64::MAX, None, false)
            .with_context(|| format!("Failed to promote config to {}", active.display()))?;
        let _ = std::fs::remove_file(staged);
    }
    Ok(had_backup)
}

/// Restore `active` from `backup` atomically and remove the `backup` file.
pub fn rollback_promoted_config(active: &Path, backup: &Path) -> Result<()> {
    let prev = std::fs::read(backup)
        .with_context(|| format!("Failed to read config backup {}", backup.display()))?;
    write_atomic(active, &prev, false)
        .with_context(|| format!("Failed to restore config backup to {}", active.display()))?;
    let _ = std::fs::remove_file(backup);
    Ok(())
}

/// Reusable stage -> `mihomo -t` validate -> backup/promote -> rollback coordinator for
/// active Mihomo configuration files.
#[derive(Debug, Clone)]
pub struct ConfigStager {
    run_dir: PathBuf,
    active_path: PathBuf,
    staged_path: PathBuf,
    backup_path: PathBuf,
}

impl ConfigStager {
    pub fn new(run_dir: impl Into<PathBuf>, active_path: impl Into<PathBuf>) -> Self {
        let run_dir = run_dir.into();
        let active_path = active_path.into();
        let staged_path = run_dir.join("config.candidate.yaml");
        let mut backup_os = active_path.as_os_str().to_owned();
        backup_os.push(".prev");
        let backup_path = PathBuf::from(backup_os);
        Self {
            run_dir,
            active_path,
            staged_path,
            backup_path,
        }
    }

    pub fn run_dir(&self) -> &Path {
        &self.run_dir
    }

    pub fn active_path(&self) -> &Path {
        &self.active_path
    }

    pub fn staged_path(&self) -> &Path {
        &self.staged_path
    }

    pub fn backup_path(&self) -> &Path {
        &self.backup_path
    }

    pub fn stage(&self, content: &[u8]) -> Result<&Path> {
        std::fs::create_dir_all(&self.run_dir)?;
        write_atomic(&self.staged_path, content, false)?;
        Ok(&self.staged_path)
    }

    pub async fn validate(&self, mihomo_bin: &Path) -> Result<()> {
        validate_staged_config(mihomo_bin, &self.run_dir, &self.staged_path).await
    }

    pub async fn stage_and_validate(&self, mihomo_bin: &Path, content: &[u8]) -> Result<()> {
        let this = self.clone();
        let bytes = content.to_vec();
        tokio::task::spawn_blocking(move || this.stage(&bytes).map(|_| ()))
            .await
            .context("Config staging task panicked")??;
        if let Err(err) = self.validate(mihomo_bin).await {
            let this_cleanup = self.clone();
            let _ = tokio::task::spawn_blocking(move || this_cleanup.cleanup_staged()).await;
            return Err(err);
        }
        Ok(())
    }

    pub fn promote(&self) -> Result<bool> {
        backup_and_promote_config(&self.staged_path, &self.active_path, &self.backup_path)
    }

    pub fn rollback(&self) -> Result<()> {
        rollback_promoted_config(&self.active_path, &self.backup_path)
    }

    pub fn cleanup_staged(&self) {
        let _ = std::fs::remove_file(&self.staged_path);
    }

    pub fn cleanup_backup(&self) {
        let _ = std::fs::remove_file(&self.backup_path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quote_windows_arg_escapes_trailing_backslashes_and_quotes() {
        assert_eq!(
            quote_windows_arg(r"C:\Program Files\Qzyrium\"),
            r#""C:\Program Files\Qzyrium\\""#
        );
        assert_eq!(quote_windows_arg(r#"a"b"#), r#""a\"b""#);
        assert_eq!(quote_windows_arg(r#"a\"b"#), r#""a\\\"b""#);
        assert_eq!(
            quote_windows_arg(r"C:\plain\path.exe"),
            r#""C:\plain\path.exe""#
        );
    }

    #[test]
    fn classify_kernel_failure_maps_common_errors() {
        assert_eq!(
            classify_kernel_failure("Access is denied").kind,
            KernelFailureKind::TunElevationRequired
        );
        assert_eq!(
            classify_kernel_failure("wintun create adapter failed").kind,
            KernelFailureKind::TunDriverError
        );
        assert_eq!(
            classify_kernel_failure("bind: address already in use").kind,
            KernelFailureKind::PortInUse
        );
        assert_eq!(
            classify_kernel_failure("unmarshal errors: invalid yaml").kind,
            KernelFailureKind::InvalidConfig
        );
        assert_eq!(
            classify_kernel_failure("").kind,
            KernelFailureKind::ProcessExited
        );
    }

    #[cfg(unix)]
    #[test]
    fn find_unix_bin_checks_executable_bit_and_absolute_paths() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let non_exec = dir.path().join("plain");
        let exec = dir.path().join("tool");
        std::fs::write(&non_exec, b"x").unwrap();
        std::fs::write(&exec, b"#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&exec, std::fs::Permissions::from_mode(0o755)).unwrap();

        assert!(!is_executable_file(&non_exec));
        assert!(is_executable_file(&exec));
        assert_eq!(
            find_unix_bin(&[non_exec.to_str().unwrap(), exec.to_str().unwrap()]),
            Some(exec)
        );
    }

    #[test]
    fn core_binary_and_sidecar_constants_match_platform() {
        #[cfg(windows)]
        {
            assert_eq!(CORE_BINARY_NAME, "mihomo.exe");
            assert_eq!(SIDECAR_REL_PATH, "resources/sidecar/mihomo.exe");
        }
        #[cfg(not(windows))]
        {
            assert_eq!(CORE_BINARY_NAME, "mihomo");
            assert_eq!(SIDECAR_REL_PATH, "resources/sidecar/mihomo");
        }
    }

    #[test]
    fn backup_promote_and_rollback_config_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let active = dir.path().join("config.yaml");
        let staged = dir.path().join("config.candidate.yaml");
        let backup = dir.path().join("config.yaml.prev");

        // First promotion with no existing active config
        std::fs::write(&staged, b"mode: rule\n").unwrap();
        assert!(!backup_and_promote_config(&staged, &active, &backup).unwrap());
        assert!(!staged.exists());
        assert!(!backup.exists());
        assert_eq!(std::fs::read(&active).unwrap(), b"mode: rule\n");

        // Second promotion backs up previous active config
        std::fs::write(&staged, b"mode: global\n").unwrap();
        assert!(backup_and_promote_config(&staged, &active, &backup).unwrap());
        assert!(!staged.exists());
        assert_eq!(std::fs::read(&active).unwrap(), b"mode: global\n");
        assert_eq!(std::fs::read(&backup).unwrap(), b"mode: rule\n");

        // Rollback restores previous active config and removes backup
        rollback_promoted_config(&active, &backup).unwrap();
        assert!(!backup.exists());
        assert_eq!(std::fs::read(&active).unwrap(), b"mode: rule\n");
    }

    #[test]
    fn config_stager_stages_promotes_and_rolls_back() {
        let dir = tempfile::tempdir().unwrap();
        let run_dir = dir.path().join("run");
        let active = run_dir.join("config.yaml");
        let stager = ConfigStager::new(&run_dir, &active);

        stager.stage(b"v1").unwrap();
        assert!(stager.staged_path().is_file());
        assert!(!stager.promote().unwrap());
        assert_eq!(std::fs::read(&active).unwrap(), b"v1");

        stager.stage(b"v2").unwrap();
        assert!(stager.promote().unwrap());
        assert_eq!(std::fs::read(&active).unwrap(), b"v2");

        stager.rollback().unwrap();
        assert_eq!(std::fs::read(&active).unwrap(), b"v1");
        assert!(!stager.backup_path().exists());
    }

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

    #[tokio::test]
    async fn config_stager_stage_and_validate_cleans_candidate_and_preserves_active_on_failure() {
        let dir = tempfile::tempdir().unwrap();
        let run_dir = dir.path().join("run");
        std::fs::create_dir_all(&run_dir).unwrap();
        let active = run_dir.join("config.yaml");
        std::fs::write(&active, b"mode: rule\n# original\n").unwrap();

        #[cfg(windows)]
        let fake_validator = {
            let p = dir.path().join("fake-mihomo.cmd");
            std::fs::write(
                &p,
                "@echo off\r\necho time=\"2026-01-01\" level=fatal msg=\"Parse config error: bad yaml\" 1>&2\r\nexit /b 1\r\n",
            )
            .unwrap();
            p
        };
        #[cfg(not(windows))]
        let fake_validator = {
            use std::os::unix::fs::PermissionsExt;
            let p = dir.path().join("fake-mihomo.sh");
            std::fs::write(
                &p,
                "#!/bin/sh\necho 'time=\"2026-01-01\" level=fatal msg=\"Parse config error: bad yaml\"' >&2\nexit 1\n",
            )
            .unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
            p
        };

        let stager = ConfigStager::new(&run_dir, &active);
        let err = stager
            .stage_and_validate(&fake_validator, b"invalid: [yaml")
            .await
            .unwrap_err();
        assert!(
            err.to_string().contains("Parse config error: bad yaml"),
            "unexpected validation error: {err}"
        );
        assert!(
            !stager.staged_path().exists(),
            "config.candidate.yaml must be cleaned up when validation fails"
        );
        assert!(
            !stager.backup_path().exists(),
            "backup file must not be created when validation fails"
        );
        assert_eq!(
            std::fs::read(&active).unwrap(),
            b"mode: rule\n# original\n",
            "existing config.yaml must remain untouched"
        );
    }
}
