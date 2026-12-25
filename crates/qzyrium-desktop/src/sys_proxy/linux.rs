#[cfg(target_os = "linux")]
use super::{
    is_owned_by_journal, journal_path, parse_bypass_list, read_journal, restore, save_journal,
    split_proxy_endpoint, ProxyRecoverySnapshot, Recovery,
};
#[cfg(target_os = "linux")]
use anyhow::Result;
use qzyrium_core::net::format_host_port;
#[cfg(target_os = "linux")]
use std::path::{Path, PathBuf};
#[cfg(target_os = "linux")]
use tracing::{info, warn};

/// Parse a GVariant string array returned by `gsettings get ... ignore-hosts`
/// (e.g. `['localhost', '127.0.0.0/8', '::1']` or `@as []`) into clean entries.
fn parse_gvariant_string_list(raw: &str) -> Vec<String> {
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
fn normalize_kde_proxy_endpoint(raw: &str) -> Option<String> {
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

#[cfg(target_os = "linux")]
fn is_kde_desktop() -> bool {
    std::env::var_os("KDE_FULL_SESSION").is_some()
        || std::env::var("XDG_CURRENT_DESKTOP")
            .map(|v| v.to_ascii_lowercase().contains("kde"))
            .unwrap_or(false)
}

#[cfg(target_os = "linux")]
use qzyrium_core::process::find_unix_bin;
#[cfg(target_os = "linux")]
enum LinuxProxyBackend {
    Gnome(PathBuf),
    Kde {
        read: Option<PathBuf>,
        write: PathBuf,
    },
}

#[cfg(target_os = "linux")]
fn detect_linux_proxy_backend() -> Result<LinuxProxyBackend> {
    let kde = || {
        find_unix_bin(&["kwriteconfig6", "kwriteconfig5"]).map(|write| LinuxProxyBackend::Kde {
            read: find_unix_bin(&["kreadconfig6", "kreadconfig5"]),
            write,
        })
    };
    let gnome = || find_unix_bin(&["gsettings"]).map(LinuxProxyBackend::Gnome);

    if is_kde_desktop() {
        kde().or_else(gnome).ok_or_else(|| {
            anyhow::anyhow!("Neither kwriteconfig6/kwriteconfig5 nor gsettings found")
        })
    } else {
        gnome().or_else(kde).ok_or_else(|| {
            anyhow::anyhow!("Neither gsettings nor kwriteconfig6/kwriteconfig5 found")
        })
    }
}

#[cfg(target_os = "linux")]
fn gsettings_get(gsettings: &Path, schema: &str, key: &str) -> Result<String> {
    let out = std::process::Command::new(gsettings)
        .args(["get", schema, key])
        .output()?;
    anyhow::ensure!(
        out.status.success(),
        "gsettings get {schema} {key} failed (status {})",
        out.status
    );
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

#[cfg(target_os = "linux")]
fn gsettings_set(gsettings: &Path, schema: &str, key: &str, val: &str) -> Result<()> {
    if val.starts_with('-') {
        anyhow::bail!("Refusing gsettings value starting with '-' for {schema}.{key}");
    }
    let status = std::process::Command::new(gsettings)
        .args(["set", schema, key, val])
        .status()?;
    anyhow::ensure!(
        status.success(),
        "gsettings set {schema} {key} failed (status {status})"
    );
    Ok(())
}

#[cfg(target_os = "linux")]
fn read_gnome_snapshot(gsettings: &Path) -> Result<ProxyRecoverySnapshot> {
    let mut snap = ProxyRecoverySnapshot::default();
    let mode = gsettings_get(gsettings, "org.gnome.system.proxy", "mode")?
        .trim_matches('\'')
        .to_string();
    if let Ok(raw_ignore) = gsettings_get(gsettings, "org.gnome.system.proxy", "ignore-hosts") {
        let hosts = parse_gvariant_string_list(&raw_ignore);
        if !hosts.is_empty() {
            snap.proxy_override = Some(hosts.join(";"));
        }
    }
    match mode.as_str() {
        "manual" => {
            snap.proxy_enable = Some(1);
            let read_ep = |schema: &str| -> Option<String> {
                let host = gsettings_get(gsettings, schema, "host")
                    .unwrap_or_default()
                    .trim_matches('\'')
                    .trim()
                    .to_string();
                let port_str = gsettings_get(gsettings, schema, "port").unwrap_or_default();
                port_str
                    .trim()
                    .parse::<u16>()
                    .ok()
                    .filter(|&port| !host.is_empty() && port > 0)
                    .map(|port| format_host_port(&host, port))
            };
            snap.proxy_server = read_ep("org.gnome.system.proxy.http");
            snap.secure_proxy_server = read_ep("org.gnome.system.proxy.https");
            snap.secure_proxy_enable = Some(u32::from(snap.secure_proxy_server.is_some()));
            snap.socks_proxy_server = read_ep("org.gnome.system.proxy.socks");
            snap.socks_proxy_enable = Some(u32::from(snap.socks_proxy_server.is_some()));
        }
        "auto" => {
            snap.proxy_enable = Some(0);
            let pac = gsettings_get(gsettings, "org.gnome.system.proxy", "autoconfig-url")
                .unwrap_or_default()
                .trim_matches('\'')
                .trim()
                .to_string();
            if !pac.is_empty() {
                snap.auto_config_url = Some(pac);
            }
        }
        _ => {
            snap.proxy_enable = Some(0);
        }
    }
    Ok(snap)
}

#[cfg(target_os = "linux")]
fn write_gnome_snapshot(gsettings: &Path, target: &ProxyRecoverySnapshot) -> Result<()> {
    let pac_enabled = target
        .auto_config_url
        .as_deref()
        .is_some_and(|u| !u.trim().is_empty());
    let manual_enabled = target.proxy_enable == Some(1)
        && target
            .proxy_server
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty());

    if pac_enabled {
        let pac = target.auto_config_url.as_deref().unwrap_or("");
        gsettings_set(gsettings, "org.gnome.system.proxy", "autoconfig-url", pac)?;
        gsettings_set(gsettings, "org.gnome.system.proxy", "mode", "auto")?;
    } else if manual_enabled {
        let server = target
            .proxy_server
            .as_deref()
            .unwrap_or_else(|| super::default_proxy_endpoint());
        let (host_clean, port) = split_proxy_endpoint(server);
        gsettings_set(gsettings, "org.gnome.system.proxy.http", "host", host_clean)?;
        gsettings_set(gsettings, "org.gnome.system.proxy.http", "port", port)?;
        match target.secure_proxy_enable {
            Some(0) => {
                gsettings_set(gsettings, "org.gnome.system.proxy.https", "host", "")?;
                gsettings_set(gsettings, "org.gnome.system.proxy.https", "port", "0")?;
            }
            _ => {
                let sec_srv = target.secure_proxy_server.as_deref().unwrap_or(server);
                let (h, p) = split_proxy_endpoint(sec_srv);
                gsettings_set(gsettings, "org.gnome.system.proxy.https", "host", h)?;
                gsettings_set(gsettings, "org.gnome.system.proxy.https", "port", p)?;
            }
        }
        match target.socks_proxy_enable {
            Some(0) => {
                gsettings_set(gsettings, "org.gnome.system.proxy.socks", "host", "")?;
                gsettings_set(gsettings, "org.gnome.system.proxy.socks", "port", "0")?;
            }
            _ => {
                let socks_srv = target.socks_proxy_server.as_deref().unwrap_or(server);
                let (h, p) = split_proxy_endpoint(socks_srv);
                gsettings_set(gsettings, "org.gnome.system.proxy.socks", "host", h)?;
                gsettings_set(gsettings, "org.gnome.system.proxy.socks", "port", p)?;
            }
        }
        if let Some(ref ovr) = target.proxy_override {
            let items: Vec<String> = parse_bypass_list(ovr)
                .into_iter()
                .map(|s| format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'")))
                .collect();
            if !items.is_empty() {
                let list = format!("[{}]", items.join(", "));
                let _ = gsettings_set(gsettings, "org.gnome.system.proxy", "ignore-hosts", &list);
            }
        }
        gsettings_set(gsettings, "org.gnome.system.proxy", "mode", "manual")?;
    } else {
        gsettings_set(gsettings, "org.gnome.system.proxy", "mode", "none")?;
        if let Some(ref ovr) = target.proxy_override {
            let items: Vec<String> = parse_bypass_list(ovr)
                .into_iter()
                .map(|s| format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'")))
                .collect();
            let list = format!("[{}]", items.join(", "));
            let _ = gsettings_set(gsettings, "org.gnome.system.proxy", "ignore-hosts", &list);
        } else {
            let _ = gsettings_set(gsettings, "org.gnome.system.proxy", "ignore-hosts", "[]");
        }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn kde_read_key(kread: &Path, key: &str) -> Result<String> {
    let out = std::process::Command::new(kread)
        .args([
            "--file",
            "kioslaverc",
            "--group",
            "Proxy Settings",
            "--key",
            key,
        ])
        .output()?;
    anyhow::ensure!(
        out.status.success(),
        "{} failed for key {key}",
        kread.display()
    );
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

#[cfg(target_os = "linux")]
fn kde_write_key(kwrite: &Path, key: &str, val: &str) -> Result<()> {
    if val.starts_with('-') {
        anyhow::bail!("Refusing KDE proxy value starting with '-' for key {key}");
    }
    let status = std::process::Command::new(kwrite)
        .args([
            "--file",
            "kioslaverc",
            "--group",
            "Proxy Settings",
            "--key",
            key,
            val,
        ])
        .status()?;
    anyhow::ensure!(
        status.success(),
        "{} failed for key {key}",
        kwrite.display()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
fn read_kde_snapshot(kread: Option<&Path>) -> Result<ProxyRecoverySnapshot> {
    let Some(kread) = kread else {
        return Ok(ProxyRecoverySnapshot {
            proxy_enable: Some(0),
            ..Default::default()
        });
    };
    let mut snap = ProxyRecoverySnapshot::default();
    let proxy_type = kde_read_key(kread, "ProxyType").unwrap_or_default();
    let no_proxy = kde_read_key(kread, "NoProxyFor").unwrap_or_default();
    if !no_proxy.is_empty() {
        let entries: Vec<&str> = no_proxy
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        if !entries.is_empty() {
            snap.proxy_override = Some(entries.join(";"));
        }
    }
    match proxy_type.as_str() {
        "1" => {
            snap.proxy_enable = Some(1);
            let http = kde_read_key(kread, "httpProxy").unwrap_or_default();
            snap.proxy_server = normalize_kde_proxy_endpoint(&http);
            let https = kde_read_key(kread, "httpsProxy").unwrap_or_default();
            snap.secure_proxy_server = normalize_kde_proxy_endpoint(&https);
            snap.secure_proxy_enable = Some(u32::from(snap.secure_proxy_server.is_some()));
            let socks = kde_read_key(kread, "socksProxy").unwrap_or_default();
            snap.socks_proxy_server = normalize_kde_proxy_endpoint(&socks);
            snap.socks_proxy_enable = Some(u32::from(snap.socks_proxy_server.is_some()));
        }
        "2" => {
            snap.proxy_enable = Some(0);
            let pac = kde_read_key(kread, "Proxy Config Script").unwrap_or_default();
            if !pac.is_empty() {
                snap.auto_config_url = Some(pac);
            }
        }
        _ => {
            snap.proxy_enable = Some(0);
        }
    }
    Ok(snap)
}

#[cfg(target_os = "linux")]
fn write_kde_snapshot(kwrite: &Path, target: &ProxyRecoverySnapshot) -> Result<()> {
    let pac_enabled = target
        .auto_config_url
        .as_deref()
        .is_some_and(|u| !u.trim().is_empty());
    let manual_enabled = target.proxy_enable == Some(1)
        && target
            .proxy_server
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty());

    if pac_enabled {
        let pac = target.auto_config_url.as_deref().unwrap_or("");
        kde_write_key(kwrite, "Proxy Config Script", pac)?;
        kde_write_key(kwrite, "ProxyType", "2")?;
    } else if manual_enabled {
        let server = target
            .proxy_server
            .as_deref()
            .unwrap_or_else(|| super::default_proxy_endpoint());
        let http_val = format!("http://{server}");
        let https_val = match target.secure_proxy_enable {
            Some(0) => String::new(),
            _ => format!(
                "http://{}",
                target.secure_proxy_server.as_deref().unwrap_or(server)
            ),
        };
        let socks_val = match target.socks_proxy_enable {
            Some(0) => String::new(),
            _ => format!(
                "socks://{}",
                target.socks_proxy_server.as_deref().unwrap_or(server)
            ),
        };
        kde_write_key(kwrite, "httpProxy", &http_val)?;
        kde_write_key(kwrite, "httpsProxy", &https_val)?;
        kde_write_key(kwrite, "socksProxy", &socks_val)?;
        if let Some(ref ovr) = target.proxy_override {
            let bypass = parse_bypass_list(ovr).join(",");
            if !bypass.is_empty() {
                kde_write_key(kwrite, "NoProxyFor", &bypass)?;
            }
        }
        kde_write_key(kwrite, "ProxyType", "1")?;
    } else {
        kde_write_key(kwrite, "ProxyType", "0")?;
        if let Some(ref ovr) = target.proxy_override {
            let bypass = parse_bypass_list(ovr).join(",");
            let _ = kde_write_key(kwrite, "NoProxyFor", &bypass);
        } else {
            let _ = kde_write_key(kwrite, "NoProxyFor", "");
        }
    }

    // Notify running KDE KIO workers to reload proxy configuration immediately (bounded wait).
    if let Some(dbus_send) = find_unix_bin(&["/usr/bin/dbus-send", "dbus-send"]) {
        if let Ok(mut child) = std::process::Command::new(dbus_send)
            .args([
                "--type=signal",
                "/KIO/Scheduler",
                "org.kde.KIO.Scheduler.reparseSlaveConfiguration",
                "string:",
            ])
            .spawn()
        {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
            loop {
                match child.try_wait() {
                    Ok(Some(_)) | Err(_) => break,
                    Ok(None) if std::time::Instant::now() >= deadline => {
                        let _ = child.kill();
                        let _ = child.wait();
                        break;
                    }
                    Ok(None) => std::thread::sleep(std::time::Duration::from_millis(25)),
                }
            }
        }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn read_linux_snapshot(backend: &LinuxProxyBackend) -> Result<ProxyRecoverySnapshot> {
    match backend {
        LinuxProxyBackend::Gnome(gsettings) => read_gnome_snapshot(gsettings),
        LinuxProxyBackend::Kde { read, .. } => read_kde_snapshot(read.as_deref()),
    }
}

#[cfg(target_os = "linux")]
fn write_linux_snapshot(backend: &LinuxProxyBackend, target: &ProxyRecoverySnapshot) -> Result<()> {
    match backend {
        LinuxProxyBackend::Gnome(gsettings) => write_gnome_snapshot(gsettings, target),
        LinuxProxyBackend::Kde { write, .. } => write_kde_snapshot(write, target),
    }
}

#[cfg(target_os = "linux")]
pub(super) fn restore_if_owned_by(owner_pid: u32, recovery_dir: Option<&Path>) -> Result<bool> {
    let Some(dir) = recovery_dir else {
        return Ok(false);
    };
    if !journal_path(dir).try_exists()? {
        return Ok(false);
    }
    let backend = detect_linux_proxy_backend()?;
    let current = read_linux_snapshot(&backend)?;
    restore(dir, &current, Some(owner_pid), |orig| {
        write_linux_snapshot(&backend, orig)
    })
}

#[cfg(target_os = "linux")]
pub(super) fn apply(
    enable: bool,
    recovery_dir: Option<&Path>,
    configure: impl FnOnce(&mut ProxyRecoverySnapshot),
) -> Result<()> {
    if !enable {
        if let Some(dir) = recovery_dir {
            if !journal_path(dir).try_exists()? {
                return Ok(());
            }
            let backend = match detect_linux_proxy_backend() {
                Ok(b) => b,
                Err(e) => {
                    warn!("Linux system proxy backend unavailable during restore: {e}");
                    return Ok(());
                }
            };
            let current = read_linux_snapshot(&backend)?;
            if restore(dir, &current, None, |orig| {
                write_linux_snapshot(&backend, orig)
            })? {
                info!("Restored previous Linux system proxy from recovery journal");
            }
            return Ok(());
        }
        let backend = match detect_linux_proxy_backend() {
            Ok(b) => b,
            Err(e) => {
                warn!("Linux system proxy backend unavailable during disable: {e}");
                return Ok(());
            }
        };
        write_linux_snapshot(
            &backend,
            &ProxyRecoverySnapshot {
                proxy_enable: Some(0),
                ..Default::default()
            },
        )?;
        info!("Updated Linux system proxy (enable=false)");
        return Ok(());
    }

    let backend = detect_linux_proxy_backend()?;
    let current = read_linux_snapshot(&backend)?;
    let previous = match recovery_dir {
        Some(dir) => read_journal(dir)?,
        None => None,
    };
    let original = previous
        .as_ref()
        .filter(|r| is_owned_by_journal(&r.applied, &current))
        .map(|r| r.original.clone())
        .unwrap_or_else(|| current.clone());

    let mut target = ProxyRecoverySnapshot::default();
    configure(&mut target);
    if let Some(dir) = recovery_dir {
        save_journal(
            dir,
            &Recovery {
                original,
                applied: target.clone(),
                owner_pid: Some(std::process::id()),
                service_originals: Default::default(),
            },
        )?;
    }
    if let Err(e) = write_linux_snapshot(&backend, &target) {
        let _ = write_linux_snapshot(&backend, &current);
        if let Some(dir) = recovery_dir {
            if let Some(ref old) = previous {
                let _ = save_journal(dir, old);
            } else {
                let _ = std::fs::remove_file(journal_path(dir));
            }
        }
        return Err(e);
    }
    info!("Updated Linux system proxy (enable=true)");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{normalize_kde_proxy_endpoint, parse_gvariant_string_list};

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
