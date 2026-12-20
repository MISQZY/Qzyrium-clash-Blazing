use super::ProxyRecoverySnapshot;
#[cfg(any(target_os = "macos", target_os = "linux"))]
use super::{
    is_owned_by_journal, journal_path, parse_bypass_list, read_journal, save_journal,
    split_proxy_endpoint, Recovery,
};
#[cfg(target_os = "linux")]
use super::{normalize_kde_proxy_endpoint, parse_gvariant_string_list, restore};
use anyhow::Result;
#[cfg(any(target_os = "macos", target_os = "linux"))]
use qzyrium_core::net::format_host_port;
#[cfg(target_os = "macos")]
use std::collections::BTreeMap;
use std::path::Path;
#[cfg(target_os = "linux")]
use std::path::PathBuf;
#[cfg(any(target_os = "macos", target_os = "linux"))]
use tracing::info;
#[cfg(target_os = "linux")]
use tracing::warn;

#[cfg(target_os = "macos")]
fn run_networksetup(args: &[&str]) -> Result<String> {
    let output = std::process::Command::new("networksetup")
        .args(args)
        .output()?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        anyhow::bail!(
            "networksetup {} failed (status {}): {}",
            args.first().copied().unwrap_or(""),
            output.status,
            stderr.trim()
        );
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(target_os = "macos")]
fn list_macos_network_services() -> Result<Vec<String>> {
    let stdout = run_networksetup(&["-listallnetworkservices"])?;
    Ok(stdout
        .lines()
        .skip(1)
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with('*'))
        .map(String::from)
        .collect())
}

#[cfg(target_os = "macos")]
fn format_macos_endpoint(server: &str, port: &str) -> String {
    if let Ok(port_num) = port.parse::<u16>() {
        format_host_port(server, port_num)
    } else if server.contains(':') && !server.starts_with('[') {
        format!("[{server}]:{port}")
    } else {
        format!("{server}:{port}")
    }
}

#[cfg(target_os = "macos")]
fn read_macos_service_snapshot(svc: &str) -> Result<ProxyRecoverySnapshot> {
    let mut snap = ProxyRecoverySnapshot::default();
    let web_text = run_networksetup(&["-getwebproxy", svc])?;
    let mut enabled = false;
    let mut server = String::new();
    let mut port = String::new();
    for line in web_text.lines() {
        if let Some(val) = line.strip_prefix("Enabled:") {
            enabled = val.trim().eq_ignore_ascii_case("yes");
        } else if let Some(val) = line.strip_prefix("Server:") {
            server = val.trim().to_string();
        } else if let Some(val) = line.strip_prefix("Port:") {
            port = val.trim().to_string();
        }
    }
    snap.proxy_enable = Some(u32::from(enabled));
    if enabled && !server.is_empty() && !port.is_empty() && port != "0" {
        snap.proxy_server = Some(format_macos_endpoint(&server, &port));
    }

    let auto_text = run_networksetup(&["-getautoproxyurl", svc])?;
    let mut auto_enabled = false;
    let mut url = String::new();
    for line in auto_text.lines() {
        if let Some(val) = line.strip_prefix("Enabled:") {
            auto_enabled = val.trim().eq_ignore_ascii_case("yes");
        } else if let Some(val) = line.strip_prefix("URL:") {
            let trimmed = val.trim();
            if !trimmed.is_empty() && trimmed != "(null)" {
                url = trimmed.to_string();
            }
        }
    }
    if auto_enabled && !url.is_empty() {
        snap.auto_config_url = Some(url);
    }

    let bypass_text = run_networksetup(&["-getproxybypassdomains", svc])?;
    let domains: Vec<&str> = bypass_text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("There aren't any"))
        .collect();
    if !domains.is_empty() {
        snap.proxy_override = Some(domains.join(";"));
    }
    Ok(snap)
}

#[cfg(target_os = "macos")]
fn read_macos_all_snapshots(
    services: &[String],
) -> Result<BTreeMap<String, ProxyRecoverySnapshot>> {
    let mut map = BTreeMap::new();
    for svc in services {
        map.insert(svc.clone(), read_macos_service_snapshot(svc)?);
    }
    Ok(map)
}

#[cfg(target_os = "macos")]
fn write_macos_bypass_domains(svc: &str, proxy_override: &Option<String>) -> Result<()> {
    let bypass = proxy_override
        .as_deref()
        .map(parse_bypass_list)
        .unwrap_or_default();
    if bypass.is_empty() {
        run_networksetup(&["-setproxybypassdomains", svc, "Empty"])?;
    } else {
        let mut args: Vec<&str> = Vec::with_capacity(bypass.len() + 2);
        args.push("-setproxybypassdomains");
        args.push(svc);
        args.extend(bypass.iter().map(String::as_str));
        run_networksetup(&args)?;
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn write_macos_service_snapshot(svc: &str, target: &ProxyRecoverySnapshot) -> Result<()> {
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
        run_networksetup(&["-setwebproxystate", svc, "off"])?;
        run_networksetup(&["-setsecurewebproxystate", svc, "off"])?;
        run_networksetup(&["-setsocksfirewallproxystate", svc, "off"])?;
        run_networksetup(&["-setautoproxyurl", svc, pac])?;
        run_networksetup(&["-setautoproxystate", svc, "on"])?;
        write_macos_bypass_domains(svc, &target.proxy_override)?;
    } else if manual_enabled {
        let server = target.proxy_server.as_deref().unwrap_or("127.0.0.1:7895");
        let (host_clean, port) = split_proxy_endpoint(server);
        run_networksetup(&["-setautoproxystate", svc, "off"])?;
        run_networksetup(&["-setwebproxy", svc, host_clean, port])?;
        run_networksetup(&["-setsecurewebproxy", svc, host_clean, port])?;
        run_networksetup(&["-setsocksfirewallproxy", svc, host_clean, port])?;
        write_macos_bypass_domains(svc, &target.proxy_override)?;
    } else {
        run_networksetup(&["-setwebproxystate", svc, "off"])?;
        run_networksetup(&["-setsecurewebproxystate", svc, "off"])?;
        run_networksetup(&["-setsocksfirewallproxystate", svc, "off"])?;
        run_networksetup(&["-setautoproxystate", svc, "off"])?;
        write_macos_bypass_domains(svc, &target.proxy_override)?;
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn restore_macos_from_journal(
    dir: &Path,
    services: &[String],
    expected_owner_pid: Option<u32>,
) -> Result<bool> {
    if !journal_path(dir).try_exists()? {
        return Ok(false);
    }
    let Some(recovery) = read_journal(dir)? else {
        return Ok(false);
    };
    if let Some(expected_pid) = expected_owner_pid {
        if recovery.owner_pid.is_some_and(|pid| pid != expected_pid) {
            return Ok(false);
        }
    }
    let mut restored_any = false;
    for svc in services {
        let current_svc = read_macos_service_snapshot(svc)?;
        if is_owned_by_journal(&recovery.applied, &current_svc) {
            let orig = recovery
                .service_originals
                .get(svc)
                .unwrap_or(&recovery.original);
            write_macos_service_snapshot(svc, orig)?;
            restored_any = true;
        }
    }
    std::fs::remove_file(journal_path(dir))?;
    Ok(restored_any)
}

#[cfg(target_os = "macos")]
pub(super) fn restore_if_owned_by(owner_pid: u32, recovery_dir: Option<&Path>) -> Result<bool> {
    let Some(dir) = recovery_dir else {
        return Ok(false);
    };
    if !journal_path(dir).try_exists()? {
        return Ok(false);
    }
    let services = list_macos_network_services()?;
    restore_macos_from_journal(dir, &services, Some(owner_pid))
}

#[cfg(target_os = "macos")]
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
            let services = list_macos_network_services()?;
            if restore_macos_from_journal(dir, &services, None)? {
                info!("Restored previous macOS system proxy from recovery journal");
            }
            // Never blindly wipe user/corporate proxies when recovery_dir is tracked.
            return Ok(());
        }
        let services = list_macos_network_services()?;
        let empty = ProxyRecoverySnapshot::default();
        for svc in &services {
            write_macos_service_snapshot(svc, &empty)?;
        }
        info!("Updated macOS system proxy (enable=false)");
        return Ok(());
    }

    let services = list_macos_network_services()?;
    let current_map = read_macos_all_snapshots(&services)?;
    let previous = match recovery_dir {
        Some(dir) => read_journal(dir)?,
        None => None,
    };

    let mut service_originals = BTreeMap::new();
    for svc in &services {
        let cur = current_map.get(svc).cloned().unwrap_or_default();
        let orig = match previous.as_ref() {
            Some(r) if is_owned_by_journal(&r.applied, &cur) => r
                .service_originals
                .get(svc)
                .cloned()
                .unwrap_or_else(|| r.original.clone()),
            _ => cur,
        };
        service_originals.insert(svc.clone(), orig);
    }
    let original = services
        .first()
        .and_then(|svc| service_originals.get(svc).cloned())
        .unwrap_or_default();

    let mut target = ProxyRecoverySnapshot::default();
    configure(&mut target);
    if let Some(dir) = recovery_dir {
        save_journal(
            dir,
            &Recovery {
                original,
                applied: target.clone(),
                owner_pid: Some(std::process::id()),
                service_originals,
            },
        )?;
    }

    let mut written_services: Vec<&str> = Vec::with_capacity(services.len());
    for svc in &services {
        if let Err(e) = write_macos_service_snapshot(svc, &target) {
            for prev_svc in written_services {
                if let Some(prev_snap) = current_map.get(prev_svc) {
                    let _ = write_macos_service_snapshot(prev_svc, prev_snap);
                }
            }
            if let Some(dir) = recovery_dir {
                if let Some(ref old) = previous {
                    let _ = save_journal(dir, old);
                } else {
                    let _ = std::fs::remove_file(journal_path(dir));
                }
            }
            return Err(e);
        }
        written_services.push(svc.as_str());
    }
    info!("Updated macOS system proxy (enable=true)");
    Ok(())
}

#[cfg(target_os = "linux")]
fn is_kde_desktop() -> bool {
    std::env::var_os("KDE_FULL_SESSION").is_some()
        || std::env::var("XDG_CURRENT_DESKTOP")
            .map(|v| v.to_ascii_lowercase().contains("kde"))
            .unwrap_or(false)
}

#[cfg(target_os = "linux")]
fn is_executable_file(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .is_ok_and(|m| m.is_file() && (m.permissions().mode() & 0o111 != 0))
}

#[cfg(target_os = "linux")]
fn find_linux_bin(candidates: &[&str]) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for candidate in candidates {
        for dir in std::env::split_paths(&path_var) {
            let full = dir.join(candidate);
            if is_executable_file(&full) {
                return Some(full);
            }
        }
    }
    None
}

#[cfg(target_os = "linux")]
enum LinuxProxyBackend {
    Gnome(PathBuf),
    Kde { read: Option<PathBuf>, write: PathBuf },
}

#[cfg(target_os = "linux")]
fn detect_linux_proxy_backend() -> Result<LinuxProxyBackend> {
    let kde = || {
        find_linux_bin(&["kwriteconfig6", "kwriteconfig5"]).map(|write| LinuxProxyBackend::Kde {
            read: find_linux_bin(&["kreadconfig6", "kreadconfig5"]),
            write,
        })
    };
    let gnome = || find_linux_bin(&["gsettings"]).map(LinuxProxyBackend::Gnome);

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
            let host = gsettings_get(gsettings, "org.gnome.system.proxy.http", "host")
                .unwrap_or_default()
                .trim_matches('\'')
                .trim()
                .to_string();
            let port_str = gsettings_get(gsettings, "org.gnome.system.proxy.http", "port")
                .unwrap_or_default();
            if let Ok(port) = port_str.trim().parse::<u16>() {
                if !host.is_empty() && port > 0 {
                    snap.proxy_server = Some(format_host_port(&host, port));
                }
            }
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
        let server = target.proxy_server.as_deref().unwrap_or("127.0.0.1:7895");
        let (host_clean, port) = split_proxy_endpoint(server);
        for schema in [
            "org.gnome.system.proxy.http",
            "org.gnome.system.proxy.https",
            "org.gnome.system.proxy.socks",
        ] {
            gsettings_set(gsettings, schema, "host", host_clean)?;
            gsettings_set(gsettings, schema, "port", port)?;
        }
        if let Some(ref ovr) = target.proxy_override {
            let items: Vec<String> = parse_bypass_list(ovr)
                .into_iter()
                .map(|s| format!("'{}'", s.replace('\'', "")))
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
                .map(|s| format!("'{}'", s.replace('\'', "")))
                .collect();
            if !items.is_empty() {
                let list = format!("[{}]", items.join(", "));
                let _ = gsettings_set(gsettings, "org.gnome.system.proxy", "ignore-hosts", &list);
            }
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
    anyhow::ensure!(status.success(), "{} failed for key {key}", kwrite.display());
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
        let server = target.proxy_server.as_deref().unwrap_or("127.0.0.1:7895");
        let http_val = format!("http://{server}");
        let socks_val = format!("socks://{server}");
        kde_write_key(kwrite, "httpProxy", &http_val)?;
        kde_write_key(kwrite, "httpsProxy", &http_val)?;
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
            if !bypass.is_empty() {
                let _ = kde_write_key(kwrite, "NoProxyFor", &bypass);
            }
        }
    }

    // Notify running KDE KIO workers to reload proxy configuration immediately.
    let _ = std::process::Command::new("dbus-send")
        .args([
            "--type=signal",
            "/KIO/Scheduler",
            "org.kde.KIO.Scheduler.reparseSlaveConfiguration",
            "string:",
        ])
        .status();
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
fn write_linux_snapshot(
    backend: &LinuxProxyBackend,
    target: &ProxyRecoverySnapshot,
) -> Result<()> {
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
            if restore(dir, &current, None, |orig| write_linux_snapshot(&backend, orig))? {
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

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub(super) fn apply(
    enable: bool,
    _: Option<&Path>,
    _: impl FnOnce(&mut ProxyRecoverySnapshot),
) -> Result<()> {
    anyhow::ensure!(
        !enable,
        "System proxy integration unavailable on this platform"
    );
    Ok(())
}
