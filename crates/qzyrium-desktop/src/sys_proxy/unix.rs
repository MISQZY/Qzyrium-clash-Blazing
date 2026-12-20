use super::ProxyRecoverySnapshot;
#[cfg(any(target_os = "macos", target_os = "linux"))]
use super::{parse_bypass_list, split_proxy_endpoint};
#[cfg(target_os = "macos")]
use super::{read_journal, restore, save_journal, Recovery};
use anyhow::Result;
use std::path::Path;
#[cfg(any(target_os = "macos", target_os = "linux"))]
use tracing::info;
#[cfg(target_os = "linux")]
use tracing::warn;

#[cfg(target_os = "macos")]
fn list_macos_network_services() -> Result<Vec<String>> {
    let list = std::process::Command::new("networksetup")
        .arg("-listallnetworkservices")
        .output()?;
    let stdout = String::from_utf8_lossy(&list.stdout);
    Ok(stdout
        .lines()
        .skip(1)
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with('*'))
        .map(String::from)
        .collect())
}

#[cfg(target_os = "macos")]
fn read_macos_proxy_snapshot(services: &[String]) -> ProxyRecoverySnapshot {
    let Some(svc) = services.first() else {
        return ProxyRecoverySnapshot::default();
    };
    let mut snap = ProxyRecoverySnapshot::default();
    if let Ok(out) = std::process::Command::new("networksetup")
        .args(["-getwebproxy", svc.as_str()])
        .output()
    {
        let text = String::from_utf8_lossy(&out.stdout);
        let mut enabled = false;
        let mut server = String::new();
        let mut port = String::new();
        for line in text.lines() {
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
            snap.proxy_server = Some(format!("{server}:{port}"));
        }
    }
    if let Ok(out) = std::process::Command::new("networksetup")
        .args(["-getautoproxyurl", svc.as_str()])
        .output()
    {
        let text = String::from_utf8_lossy(&out.stdout);
        let mut enabled = false;
        let mut url = String::new();
        for line in text.lines() {
            if let Some(val) = line.strip_prefix("Enabled:") {
                enabled = val.trim().eq_ignore_ascii_case("yes");
            } else if let Some(val) = line.strip_prefix("URL:") {
                let trimmed = val.trim();
                if !trimmed.is_empty() && trimmed != "(null)" {
                    url = trimmed.to_string();
                }
            }
        }
        if enabled && !url.is_empty() {
            snap.auto_config_url = Some(url);
        }
    }
    if let Ok(out) = std::process::Command::new("networksetup")
        .args(["-getproxybypassdomains", svc.as_str()])
        .output()
    {
        let text = String::from_utf8_lossy(&out.stdout);
        let domains: Vec<&str> = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with("There aren't any"))
            .collect();
        if !domains.is_empty() {
            snap.proxy_override = Some(domains.join(";"));
        }
    }
    snap
}

#[cfg(target_os = "macos")]
fn write_macos_snapshot(services: &[String], target: &ProxyRecoverySnapshot) {
    let pac_enabled = target
        .auto_config_url
        .as_deref()
        .is_some_and(|u| !u.trim().is_empty());
    let manual_enabled = target.proxy_enable == Some(1)
        && target
            .proxy_server
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty());

    for svc in services {
        if pac_enabled {
            let pac = target.auto_config_url.as_deref().unwrap_or("");
            let _ = std::process::Command::new("networksetup")
                .args(["-setwebproxystate", svc.as_str(), "off"])
                .output();
            let _ = std::process::Command::new("networksetup")
                .args(["-setsecurewebproxystate", svc.as_str(), "off"])
                .output();
            let _ = std::process::Command::new("networksetup")
                .args(["-setsocksfirewallproxystate", svc.as_str(), "off"])
                .output();
            let _ = std::process::Command::new("networksetup")
                .args(["-setautoproxyurl", svc.as_str(), pac])
                .output();
            let _ = std::process::Command::new("networksetup")
                .args(["-setautoproxystate", svc.as_str(), "on"])
                .output();
        } else if manual_enabled {
            let server = target.proxy_server.as_deref().unwrap_or("127.0.0.1:7895");
            let (host_clean, port) = split_proxy_endpoint(server);
            let _ = std::process::Command::new("networksetup")
                .args(["-setautoproxystate", svc.as_str(), "off"])
                .output();
            let _ = std::process::Command::new("networksetup")
                .args(["-setwebproxy", svc.as_str(), host_clean, port])
                .output();
            let _ = std::process::Command::new("networksetup")
                .args(["-setsecurewebproxy", svc.as_str(), host_clean, port])
                .output();
            let _ = std::process::Command::new("networksetup")
                .args(["-setsocksfirewallproxy", svc.as_str(), host_clean, port])
                .output();
            if let Some(ref ovr) = target.proxy_override {
                let bypass = parse_bypass_list(ovr);
                if !bypass.is_empty() {
                    let mut args = vec!["-setproxybypassdomains".to_string(), svc.clone()];
                    args.extend(bypass);
                    let _ = std::process::Command::new("networksetup")
                        .args(&args)
                        .output();
                }
            }
        } else {
            let _ = std::process::Command::new("networksetup")
                .args(["-setwebproxystate", svc.as_str(), "off"])
                .output();
            let _ = std::process::Command::new("networksetup")
                .args(["-setsecurewebproxystate", svc.as_str(), "off"])
                .output();
            let _ = std::process::Command::new("networksetup")
                .args(["-setsocksfirewallproxystate", svc.as_str(), "off"])
                .output();
            let _ = std::process::Command::new("networksetup")
                .args(["-setautoproxystate", svc.as_str(), "off"])
                .output();
        }
    }
}

#[cfg(target_os = "macos")]
pub(super) fn restore_if_owned_by(owner_pid: u32, recovery_dir: Option<&Path>) -> Result<bool> {
    let Some(dir) = recovery_dir else {
        return Ok(false);
    };
    let services = list_macos_network_services()?;
    let current = read_macos_proxy_snapshot(&services);
    restore(dir, &current, Some(owner_pid), |orig| {
        write_macos_snapshot(&services, orig);
        Ok(())
    })
}

#[cfg(target_os = "macos")]
pub(super) fn apply(
    enable: bool,
    recovery_dir: Option<&Path>,
    configure: impl FnOnce(&mut ProxyRecoverySnapshot),
) -> Result<()> {
    let services = list_macos_network_services()?;
    if !enable {
        if let Some(dir) = recovery_dir {
            let current = read_macos_proxy_snapshot(&services);
            if restore(dir, &current, None, |orig| {
                write_macos_snapshot(&services, orig);
                Ok(())
            })? {
                info!("Restored previous macOS system proxy from recovery journal");
                return Ok(());
            }
        }
        write_macos_snapshot(&services, &ProxyRecoverySnapshot::default());
        info!("Updated macOS system proxy (enable=false)");
        return Ok(());
    }

    let original = match recovery_dir.and_then(|d| read_journal(d).ok().flatten()) {
        Some(existing) => existing.original,
        None => read_macos_proxy_snapshot(&services),
    };
    let mut target = ProxyRecoverySnapshot::default();
    configure(&mut target);
    if let Some(dir) = recovery_dir {
        let _ = save_journal(
            dir,
            &Recovery {
                original,
                applied: target.clone(),
                owner_pid: Some(std::process::id()),
            },
        );
    }
    write_macos_snapshot(&services, &target);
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
fn apply_gnome_proxy(enable: bool, target: &ProxyRecoverySnapshot) -> Result<()> {
    let run_gsettings = |args: &[&str]| -> Result<()> {
        let status = std::process::Command::new("gsettings").args(args).status();
        match status {
            Ok(s) if s.success() => Ok(()),
            Ok(_) if !enable => Ok(()),
            Ok(s) => anyhow::bail!("gsettings failed with status {s}"),
            Err(e) if !enable => {
                warn!("gsettings unavailable during proxy disable: {e}");
                Ok(())
            }
            Err(e) => anyhow::bail!("gsettings unavailable on this Linux session: {e}"),
        }
    };

    if !enable {
        return run_gsettings(&["set", "org.gnome.system.proxy", "mode", "none"]);
    }

    if let Some(ref pac) = target.auto_config_url {
        run_gsettings(&["set", "org.gnome.system.proxy", "autoconfig-url", pac])?;
        run_gsettings(&["set", "org.gnome.system.proxy", "mode", "auto"])?;
    } else if let Some(ref server) = target.proxy_server {
        let (host_clean, port) = split_proxy_endpoint(server);
        for schema in [
            "org.gnome.system.proxy.http",
            "org.gnome.system.proxy.https",
            "org.gnome.system.proxy.socks",
        ] {
            run_gsettings(&["set", schema, "host", host_clean])?;
            run_gsettings(&["set", schema, "port", port])?;
        }
        if let Some(ref ovr) = target.proxy_override {
            let items: Vec<String> = parse_bypass_list(ovr)
                .into_iter()
                .map(|s| format!("'{}'", s.replace('\'', "")))
                .collect();
            if !items.is_empty() {
                let list = format!("[{}]", items.join(", "));
                let _ = run_gsettings(&["set", "org.gnome.system.proxy", "ignore-hosts", &list]);
            }
        }
        run_gsettings(&["set", "org.gnome.system.proxy", "mode", "manual"])?;
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn apply_kde_proxy(enable: bool, target: &ProxyRecoverySnapshot) -> Result<()> {
    let tool = ["kwriteconfig6", "kwriteconfig5"]
        .into_iter()
        .find(|bin| {
            std::process::Command::new(bin)
                .arg("--version")
                .output()
                .is_ok_and(|o| o.status.success())
        })
        .ok_or_else(|| anyhow::anyhow!("kwriteconfig6/kwriteconfig5 not found"))?;

    let write_key = |key: &str, val: &str| -> Result<()> {
        let status = std::process::Command::new(tool)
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
        anyhow::ensure!(status.success(), "{tool} failed for key {key}");
        Ok(())
    };

    if !enable {
        write_key("ProxyType", "0")?;
    } else if let Some(ref pac) = target.auto_config_url {
        write_key("Proxy Config Script", pac)?;
        write_key("ProxyType", "2")?;
    } else if let Some(ref server) = target.proxy_server {
        let http_val = format!("http://{server}");
        let socks_val = format!("socks://{server}");
        write_key("httpProxy", &http_val)?;
        write_key("httpsProxy", &http_val)?;
        write_key("socksProxy", &socks_val)?;
        if let Some(ref ovr) = target.proxy_override {
            let bypass = parse_bypass_list(ovr).join(",");
            if !bypass.is_empty() {
                write_key("NoProxyFor", &bypass)?;
            }
        }
        write_key("ProxyType", "1")?;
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
pub(super) fn apply(
    enable: bool,
    _: Option<&Path>,
    configure: impl FnOnce(&mut ProxyRecoverySnapshot),
) -> Result<()> {
    let mut target = ProxyRecoverySnapshot::default();
    configure(&mut target);

    if is_kde_desktop() {
        match apply_kde_proxy(enable, &target) {
            Ok(()) => {
                info!("Updated Linux KDE system proxy (enable={enable})");
                return Ok(());
            }
            Err(kde_err) => {
                if apply_gnome_proxy(enable, &target).is_ok() {
                    info!("Updated Linux GNOME system proxy (enable={enable})");
                    return Ok(());
                }
                if !enable {
                    warn!("KDE proxy disable unavailable: {kde_err}");
                    return Ok(());
                }
                return Err(kde_err);
            }
        }
    }

    match apply_gnome_proxy(enable, &target) {
        Ok(()) => {
            info!("Updated Linux GNOME system proxy (enable={enable})");
            Ok(())
        }
        Err(gnome_err) => {
            if apply_kde_proxy(enable, &target).is_ok() {
                info!("Updated Linux KDE system proxy (enable={enable})");
                return Ok(());
            }
            Err(gnome_err)
        }
    }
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
