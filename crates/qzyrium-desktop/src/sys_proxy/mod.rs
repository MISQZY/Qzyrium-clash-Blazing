#[cfg(not(windows))]
mod unix;
#[cfg(windows)]
mod windows;

use anyhow::Result;
use qzyrium_core::net::format_host_port;
use serde::{Deserialize, Serialize};
use std::path::Path;
#[cfg(any(windows, target_os = "macos", target_os = "linux", test))]
use std::path::PathBuf;
#[cfg(any(windows, target_os = "macos", target_os = "linux", test))]
use tracing::warn;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct ProxyRecoverySnapshot {
    #[cfg_attr(not(any(windows, target_os = "macos", target_os = "linux")), allow(dead_code))]
    pub(super) proxy_enable: Option<u32>,
    pub(super) proxy_server: Option<String>,
    pub(super) proxy_override: Option<String>,
    pub(super) auto_config_url: Option<String>,
}

/// Split a formatted `host:port` (or `[ipv6]:port`) proxy endpoint into `(clean_host, port)`.
#[cfg(any(not(windows), test))]
pub(super) fn split_proxy_endpoint(server: &str) -> (&str, &str) {
    let (host, port) = server.rsplit_once(':').unwrap_or(("127.0.0.1", "7895"));
    let host_clean = host.trim_matches(['[', ']']);
    (
        if host_clean.is_empty() {
            "127.0.0.1"
        } else {
            host_clean
        },
        if port.is_empty() { "7895" } else { port },
    )
}

/// Parse a semicolon-separated Windows-style bypass string into clean Unix bypass entries.
#[cfg(any(not(windows), test))]
pub(super) fn parse_bypass_list(override_str: &str) -> Vec<String> {
    override_str
        .split(';')
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "<local>")
        .map(String::from)
        .collect()
}

/// Parse a GVariant string array returned by `gsettings get ... ignore-hosts`
/// (e.g. `['localhost', '127.0.0.0/8', '::1']` or `@as []`) into clean entries.
#[cfg(any(target_os = "linux", test))]
pub(super) fn parse_gvariant_string_list(raw: &str) -> Vec<String> {
    let trimmed = raw.trim();
    let Some(start) = trimmed.find('[') else {
        return Vec::new();
    };
    let Some(end) = trimmed.rfind(']') else {
        return Vec::new();
    };
    if start >= end {
        return Vec::new();
    }
    trimmed[start + 1..end]
        .split(',')
        .map(|item| item.trim().trim_matches(['\'', '"']).trim())
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect()
}

/// Normalize a KDE `kioslaverc` proxy endpoint (e.g. `http://127.0.0.1:7895` or `http://[::1]:7895/`)
/// into a canonical `host:port` (or `[ipv6]:port`) string.
#[cfg(any(target_os = "linux", test))]
pub(super) fn normalize_kde_proxy_endpoint(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let without_scheme = trimmed
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(trimmed)
        .trim_end_matches('/');
    let (host_part, port_part) = without_scheme.rsplit_once(':')?;
    let host = host_part.trim().trim_matches(['[', ']']);
    let port: u16 = port_part.trim().parse().ok()?;
    if host.is_empty() || port == 0 {
        return None;
    }
    Some(format_host_port(host, port))
}

#[cfg(any(windows, target_os = "macos", target_os = "linux", test))]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct Recovery {
    pub(super) original: ProxyRecoverySnapshot,
    pub(super) applied: ProxyRecoverySnapshot,
    #[serde(default)]
    pub(super) owner_pid: Option<u32>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub(super) service_originals: std::collections::BTreeMap<String, ProxyRecoverySnapshot>,
}

#[cfg(any(windows, target_os = "macos", target_os = "linux", test))]
pub(super) fn journal_path(dir: &Path) -> PathBuf {
    dir.join("system-proxy-recovery.json")
}

// No journal means that this process does not own the proxy settings.
// Reject corrupted snapshots without touching the live configuration.
#[cfg(any(windows, target_os = "macos", target_os = "linux", test))]
pub(super) fn read_journal(dir: &Path) -> Result<Option<Recovery>> {
    match std::fs::read(journal_path(dir)) {
        Ok(data) => match serde_json::from_slice(&data) {
            Ok(journal) => Ok(Some(journal)),
            Err(e) => {
                // Older releases stored only the original proxy, without proof of
                // ownership. Preserve those files for manual recovery.
                let archive = dir.join(format!(
                    "system-proxy-recovery-{}.bak",
                    chrono::Utc::now().timestamp_micros()
                ));
                std::fs::rename(journal_path(dir), &archive)?;
                warn!("Unverified system proxy snapshot at {archive:?}: {e}");
                Ok(None)
            }
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

#[cfg(any(windows, target_os = "macos", target_os = "linux", test))]
pub(super) fn save_journal(dir: &Path, recovery: &Recovery) -> Result<()> {
    qzyrium_core::atomic::write_atomic(&journal_path(dir), &serde_json::to_vec(recovery)?, false)
}

#[cfg(any(windows, target_os = "macos", target_os = "linux", test))]
fn norm_opt(val: &Option<String>) -> Option<&str> {
    val.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

/// Semantic ownership match: tolerates OS normalizing empty `AutoConfigURL` or `ProxyOverride`
/// while never overwriting a proxy owned by another application.
#[cfg(any(windows, target_os = "macos", target_os = "linux", test))]
pub(super) fn is_owned_by_journal(
    applied: &ProxyRecoverySnapshot,
    current: &ProxyRecoverySnapshot,
) -> bool {
    if applied == current {
        return true;
    }
    if applied.proxy_enable == Some(1)
        && current.proxy_enable == Some(1)
        && norm_opt(&applied.proxy_server).is_some()
        && norm_opt(&applied.proxy_server) == norm_opt(&current.proxy_server)
    {
        return true;
    }
    if let Some(applied_pac) = norm_opt(&applied.auto_config_url) {
        // If we applied PAC mode (`proxy_enable == 0`) but another app or user has since
        // enabled a manual proxy server, never clobber their manual proxy.
        if applied.proxy_enable == Some(0)
            && current.proxy_enable == Some(1)
            && norm_opt(&current.proxy_server).is_some()
        {
            return false;
        }
        if norm_opt(&current.auto_config_url) == Some(applied_pac) {
            return true;
        }
    }
    false
}

#[cfg(any(windows, target_os = "linux", test))]
pub(super) fn restore(
    dir: &Path,
    current: &ProxyRecoverySnapshot,
    expected_owner_pid: Option<u32>,
    write: impl FnOnce(&ProxyRecoverySnapshot) -> Result<()>,
) -> Result<bool> {
    let Some(recovery) = read_journal(dir)? else {
        return Ok(false);
    };
    if let Some(expected_pid) = expected_owner_pid {
        if recovery.owner_pid.is_some_and(|pid| pid != expected_pid) {
            // Another live instance (e.g. elevated replacement) now owns the journal.
            return Ok(false);
        }
    }
    let owned = is_owned_by_journal(&recovery.applied, current);
    if owned {
        write(&recovery.original)?;
    }
    // A user or another application has changed the proxy. Do not overwrite it.
    std::fs::remove_file(journal_path(dir))?;
    Ok(owned)
}

pub struct DesktopSysProxy;

impl DesktopSysProxy {
    pub fn set_proxy(enable: bool, host: &str, port: u16) -> Result<()> {
        Self::apply_manual(enable, host, port, &[], None)
    }

    pub fn apply_manual(
        enable: bool,
        host: &str,
        port: u16,
        bypass: &[String],
        recovery_dir: Option<&Path>,
    ) -> Result<()> {
        let proxy_endpoint = format_host_port(host, port);
        Self::apply(enable, recovery_dir, |target| {
            target.proxy_enable = Some(1);
            target.proxy_server = Some(proxy_endpoint);
            target.proxy_override = Some(if bypass.is_empty() {
                "localhost;127.*;10.*;172.16.*;172.17.*;172.18.*;172.19.*;172.20.*;172.21.*;172.22.*;172.23.*;172.24.*;172.25.*;172.26.*;172.27.*;172.28.*;172.29.*;172.30.*;172.31.*;192.168.*;<local>".to_owned()
            } else {
                bypass.join(";")
            });
            target.auto_config_url = None;
        })
    }

    pub fn apply_pac(enable: bool, pac_url: &str, recovery_dir: Option<&Path>) -> Result<()> {
        Self::apply(enable, recovery_dir, |target| {
            target.proxy_enable = Some(0);
            target.auto_config_url = Some(pac_url.to_owned());
        })
    }

    /// Restore the system proxy only if the recovery journal still belongs to `owner_pid`.
    /// Prevents a dying process's crash-recovery watchdog from overwriting a newly launched
    /// (e.g. UAC-elevated) replacement instance's proxy settings.
    pub fn restore_if_owned_by(owner_pid: u32, recovery_dir: Option<&Path>) -> Result<bool> {
        #[cfg(windows)]
        {
            windows::restore_if_owned_by(owner_pid, recovery_dir)
        }
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        {
            unix::restore_if_owned_by(owner_pid, recovery_dir)
        }
        #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
        {
            let _ = (owner_pid, recovery_dir);
            Ok(false)
        }
    }

    fn apply(
        enable: bool,
        recovery_dir: Option<&Path>,
        configure: impl FnOnce(&mut ProxyRecoverySnapshot),
    ) -> Result<()> {
        #[cfg(windows)]
        {
            windows::apply(enable, recovery_dir, configure)
        }
        #[cfg(not(windows))]
        {
            unix::apply(enable, recovery_dir, configure)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn proxy_restore_once_and_preserve_missing_values() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let previous = ProxyRecoverySnapshot {
            auto_config_url: Some("example".into()),
            ..Default::default()
        };
        let applied = ProxyRecoverySnapshot {
            proxy_enable: Some(1),
            ..Default::default()
        };
        let mut current = applied.clone();
        save_journal(
            dir.path(),
            &Recovery {
                original: previous.clone(),
                applied,
                owner_pid: Some(1234),
                service_originals: Default::default(),
            },
        )?;
        assert!(restore(dir.path(), &current.clone(), None, |value| {
            current = value.clone();
            Ok(())
        })?);
        assert_eq!(current, previous);
        assert!(!restore(dir.path(), &current, None, |_| panic!(
            "unexpected write"
        ))?);
        Ok(())
    }

    #[test]
    fn watchdog_skips_restore_when_another_pid_owns_journal() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let original = ProxyRecoverySnapshot {
            proxy_enable: Some(0),
            ..Default::default()
        };
        let applied = ProxyRecoverySnapshot {
            proxy_enable: Some(1),
            proxy_server: Some("127.0.0.1:7895".into()),
            ..Default::default()
        };
        save_journal(
            dir.path(),
            &Recovery {
                original: original.clone(),
                applied: applied.clone(),
                owner_pid: Some(9999),
                service_originals: Default::default(),
            },
        )?;
        // Old parent PID 1111 must NOT touch PID 9999's journal or proxy
        assert!(!restore(dir.path(), &applied, Some(1111), |_| panic!(
            "unexpected write for foreign owner_pid"
        ))?);
        assert!(journal_path(dir.path()).exists());
        // Matching owner PID 9999 restores cleanly
        let mut current = applied.clone();
        assert!(restore(dir.path(), &applied, Some(9999), |val| {
            current = val.clone();
            Ok(())
        })?);
        assert_eq!(current, original);
        assert!(!journal_path(dir.path()).exists());
        Ok(())
    }

    #[test]
    fn legacy_snapshot_is_preserved_and_never_blindly_restored() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let old = br#"{"proxy_enable":1}"#;
        std::fs::write(journal_path(dir.path()), old)?;
        assert!(!restore(dir.path(), &Default::default(), None, |_| panic!(
            "unexpected write"
        ))?);
        let archived = std::fs::read_dir(dir.path())?.next().unwrap()?.path();
        assert_eq!(std::fs::read(archived)?, old);
        Ok(())
    }

    #[test]
    fn failed_restore_is_retryable_and_external_changes_win() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let record = Recovery {
            original: Default::default(),
            applied: ProxyRecoverySnapshot {
                proxy_enable: Some(1),
                ..Default::default()
            },
            owner_pid: Some(42),
            service_originals: Default::default(),
        };
        save_journal(dir.path(), &record)?;
        assert!(restore(dir.path(), &record.applied, None, |_| anyhow::bail!(
            "write denied"
        ))
        .is_err());
        assert!(read_journal(dir.path())?.is_some());
        assert!(!restore(dir.path(), &record.original, None, |_| panic!(
            "unexpected write"
        ))?);
        assert!(!journal_path(dir.path()).exists());
        Ok(())
    }

    #[test]
    fn split_proxy_endpoint_and_parse_bypass_list_handle_ipv4_ipv6_and_local() {
        assert_eq!(split_proxy_endpoint("127.0.0.1:7895"), ("127.0.0.1", "7895"));
        assert_eq!(split_proxy_endpoint("[::1]:10808"), ("::1", "10808"));
        assert_eq!(split_proxy_endpoint("invalid"), ("127.0.0.1", "7895"));
        assert_eq!(
            parse_bypass_list("localhost; 127.* ; <local>; ; 192.168.*"),
            vec!["localhost", "127.*", "192.168.*"]
        );
    }

    #[test]
    fn pac_journal_does_not_claim_ownership_when_manual_proxy_is_active() {
        let applied_pac = ProxyRecoverySnapshot {
            proxy_enable: Some(0),
            proxy_server: None,
            proxy_override: None,
            auto_config_url: Some("http://127.0.0.1:41234/proxy.pac".into()),
        };
        let external_manual = ProxyRecoverySnapshot {
            proxy_enable: Some(1),
            proxy_server: Some("10.0.0.5:8080".into()),
            proxy_override: None,
            auto_config_url: Some("http://127.0.0.1:41234/proxy.pac".into()),
        };
        assert!(!is_owned_by_journal(&applied_pac, &external_manual));

        let still_pac = ProxyRecoverySnapshot {
            proxy_enable: Some(0),
            proxy_server: Some("10.0.0.5:8080".into()),
            proxy_override: None,
            auto_config_url: Some("http://127.0.0.1:41234/proxy.pac".into()),
        };
        assert!(is_owned_by_journal(&applied_pac, &still_pac));
    }

    #[test]
    fn parses_linux_gvariant_and_kde_proxy_helpers() {
        assert_eq!(
            parse_gvariant_string_list("['localhost', '127.0.0.0/8', '::1']"),
            vec!["localhost", "127.0.0.0/8", "::1"]
        );
        assert!(parse_gvariant_string_list("@as []").is_empty());
        assert_eq!(
            normalize_kde_proxy_endpoint("http://127.0.0.1:7895"),
            Some("127.0.0.1:7895".to_string())
        );
        assert_eq!(
            normalize_kde_proxy_endpoint("http://[::1]:7895/"),
            Some("[::1]:7895".to_string())
        );
        assert_eq!(normalize_kde_proxy_endpoint(""), None);
    }
}
