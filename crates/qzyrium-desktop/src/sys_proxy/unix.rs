use super::ProxyRecoverySnapshot;
use anyhow::Result;
use std::path::Path;
#[cfg(any(target_os = "macos", target_os = "linux"))]
use tracing::info;
#[cfg(target_os = "linux")]
use tracing::warn;

#[cfg(target_os = "macos")]
pub(super) fn apply(
    enable: bool,
    _: Option<&Path>,
    configure: impl FnOnce(&mut ProxyRecoverySnapshot),
) -> Result<()> {
    let mut target = ProxyRecoverySnapshot::default();
    configure(&mut target);

    let list = std::process::Command::new("networksetup")
        .arg("-listallnetworkservices")
        .output()?;
    let stdout = String::from_utf8_lossy(&list.stdout);
    let services: Vec<&str> = stdout
        .lines()
        .skip(1)
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with('*'))
        .collect();

    for svc in services {
        if !enable {
            let _ = std::process::Command::new("networksetup")
                .args(["-setwebproxystate", svc, "off"])
                .output();
            let _ = std::process::Command::new("networksetup")
                .args(["-setsecurewebproxystate", svc, "off"])
                .output();
            let _ = std::process::Command::new("networksetup")
                .args(["-setsocksfirewallproxystate", svc, "off"])
                .output();
            let _ = std::process::Command::new("networksetup")
                .args(["-setautoproxystate", svc, "off"])
                .output();
        } else if let Some(ref pac) = target.auto_config_url {
            let _ = std::process::Command::new("networksetup")
                .args(["-setwebproxystate", svc, "off"])
                .output();
            let _ = std::process::Command::new("networksetup")
                .args(["-setsecurewebproxystate", svc, "off"])
                .output();
            let _ = std::process::Command::new("networksetup")
                .args(["-setsocksfirewallproxystate", svc, "off"])
                .output();
            let _ = std::process::Command::new("networksetup")
                .args(["-setautoproxyurl", svc, pac])
                .output();
            let _ = std::process::Command::new("networksetup")
                .args(["-setautoproxystate", svc, "on"])
                .output();
        } else if let Some(ref server) = target.proxy_server {
            let (host, port) = server.rsplit_once(':').unwrap_or(("127.0.0.1", "7895"));
            let host_clean = host.trim_matches(['[', ']']);
            let _ = std::process::Command::new("networksetup")
                .args(["-setautoproxystate", svc, "off"])
                .output();
            let _ = std::process::Command::new("networksetup")
                .args(["-setwebproxy", svc, host_clean, port])
                .output();
            let _ = std::process::Command::new("networksetup")
                .args(["-setsecurewebproxy", svc, host_clean, port])
                .output();
            let _ = std::process::Command::new("networksetup")
                .args(["-setsocksfirewallproxy", svc, host_clean, port])
                .output();
            if let Some(ref ovr) = target.proxy_override {
                let mut args = vec!["-setproxybypassdomains".to_string(), svc.to_string()];
                args.extend(
                    ovr.split(';')
                        .map(str::trim)
                        .filter(|s| !s.is_empty() && *s != "<local>")
                        .map(String::from),
                );
                if args.len() > 2 {
                    let _ = std::process::Command::new("networksetup")
                        .args(&args)
                        .output();
                }
            }
        }
    }
    info!("Updated macOS system proxy (enable={enable})");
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
        let (host, port) = server.rsplit_once(':').unwrap_or(("127.0.0.1", "7895"));
        let host_clean = host.trim_matches(['[', ']']);
        for schema in [
            "org.gnome.system.proxy.http",
            "org.gnome.system.proxy.https",
            "org.gnome.system.proxy.socks",
        ] {
            run_gsettings(&["set", schema, "host", host_clean])?;
            run_gsettings(&["set", schema, "port", port])?;
        }
        if let Some(ref ovr) = target.proxy_override {
            let items: Vec<String> = ovr
                .split(';')
                .map(str::trim)
                .filter(|s| !s.is_empty() && *s != "<local>")
                .map(|s| format!("'{}'", s.replace('\'', "")))
                .collect();
            if !items.is_empty() {
                let list = format!("[{}]", items.join(", "));
                let _ = run_gsettings(&["set", "org.gnome.system.proxy", "ignore-hosts", &list]);
            }
        }
        run_gsettings(&["set", "org.gnome.system.proxy", "mode", "manual"])?;
    }
    info!("Updated Linux GNOME system proxy (enable={enable})");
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
