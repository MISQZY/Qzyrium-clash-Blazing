use super::{
    is_owned_by_journal, journal_path, parse_bypass_list, read_journal, save_journal,
    split_proxy_endpoint, ProxyRecoverySnapshot, Recovery,
};
use anyhow::Result;
use qzyrium_core::net::format_host_port;
use std::collections::BTreeMap;
use std::path::Path;
use tracing::info;

const NETWORKSETUP_BIN: &str = "/usr/sbin/networksetup";

fn run_networksetup(args: &[&str]) -> Result<String> {
    let output = std::process::Command::new(NETWORKSETUP_BIN)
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

fn format_macos_endpoint(server: &str, port: &str) -> String {
    if let Ok(port_num) = port.parse::<u16>() {
        format_host_port(server, port_num)
    } else if server.contains(':') && !server.starts_with('[') {
        format!("[{server}]:{port}")
    } else {
        format!("{server}:{port}")
    }
}

fn parse_networksetup_proxy(text: &str) -> (bool, Option<String>) {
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
    let endpoint = if enabled && !server.is_empty() && !port.is_empty() && port != "0" {
        Some(format_macos_endpoint(&server, &port))
    } else {
        None
    };
    (enabled, endpoint)
}

fn read_macos_service_snapshot(svc: &str) -> Result<ProxyRecoverySnapshot> {
    let mut snap = ProxyRecoverySnapshot::default();
    let (web_enabled, web_endpoint) =
        parse_networksetup_proxy(&run_networksetup(&["-getwebproxy", svc])?);
    snap.proxy_enable = Some(u32::from(web_enabled));
    snap.proxy_server = web_endpoint;

    if let Ok(sec_text) = run_networksetup(&["-getsecurewebproxy", svc]) {
        let (sec_enabled, sec_endpoint) = parse_networksetup_proxy(&sec_text);
        snap.secure_proxy_enable = Some(u32::from(sec_enabled));
        snap.secure_proxy_server = sec_endpoint;
    }

    if let Ok(socks_text) = run_networksetup(&["-getsocksfirewallproxy", svc]) {
        let (socks_enabled, socks_endpoint) = parse_networksetup_proxy(&socks_text);
        snap.socks_proxy_enable = Some(u32::from(socks_enabled));
        snap.socks_proxy_server = socks_endpoint;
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

fn read_macos_all_snapshots(
    services: &[String],
) -> Result<BTreeMap<String, ProxyRecoverySnapshot>> {
    let mut map = BTreeMap::new();
    for svc in services {
        map.insert(svc.clone(), read_macos_service_snapshot(svc)?);
    }
    Ok(map)
}

fn write_macos_bypass_domains(svc: &str, proxy_override: &Option<String>) -> Result<()> {
    let bypass: Vec<String> = proxy_override
        .as_deref()
        .map(parse_bypass_list)
        .unwrap_or_default()
        .into_iter()
        .filter(|b| !b.starts_with('-') && !b.chars().any(char::is_control))
        .collect();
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

fn validate_networksetup_arg(val: &str, label: &str) -> Result<()> {
    if val.starts_with('-') || val.chars().any(char::is_control) {
        anyhow::bail!("Refusing unsafe networksetup {label} argument");
    }
    Ok(())
}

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
        validate_networksetup_arg(pac, "PAC URL")?;
        run_networksetup(&["-setwebproxystate", svc, "off"])?;
        run_networksetup(&["-setsecurewebproxystate", svc, "off"])?;
        run_networksetup(&["-setsocksfirewallproxystate", svc, "off"])?;
        run_networksetup(&["-setautoproxyurl", svc, pac])?;
        run_networksetup(&["-setautoproxystate", svc, "on"])?;
        write_macos_bypass_domains(svc, &target.proxy_override)?;
    } else if manual_enabled {
        let server = target
            .proxy_server
            .as_deref()
            .unwrap_or_else(|| super::default_proxy_endpoint());
        let (host_clean, port) = split_proxy_endpoint(server);
        validate_networksetup_arg(host_clean, "proxy host")?;
        validate_networksetup_arg(port, "proxy port")?;
        run_networksetup(&["-setautoproxystate", svc, "off"])?;
        run_networksetup(&["-setwebproxy", svc, host_clean, port])?;
        match target.secure_proxy_enable {
            Some(1) => {
                let sec_server = target.secure_proxy_server.as_deref().unwrap_or(server);
                let (h, p) = split_proxy_endpoint(sec_server);
                validate_networksetup_arg(h, "HTTPS proxy host")?;
                validate_networksetup_arg(p, "HTTPS proxy port")?;
                run_networksetup(&["-setsecurewebproxy", svc, h, p])?;
            }
            Some(_) => {
                run_networksetup(&["-setsecurewebproxystate", svc, "off"])?;
            }
            None => {
                run_networksetup(&["-setsecurewebproxy", svc, host_clean, port])?;
            }
        }
        match target.socks_proxy_enable {
            Some(1) => {
                let socks_server = target.socks_proxy_server.as_deref().unwrap_or(server);
                let (h, p) = split_proxy_endpoint(socks_server);
                validate_networksetup_arg(h, "SOCKS proxy host")?;
                validate_networksetup_arg(p, "SOCKS proxy port")?;
                run_networksetup(&["-setsocksfirewallproxy", svc, h, p])?;
            }
            Some(_) => {
                run_networksetup(&["-setsocksfirewallproxystate", svc, "off"])?;
            }
            None => {
                run_networksetup(&["-setsocksfirewallproxy", svc, host_clean, port])?;
            }
        }
        write_macos_bypass_domains(svc, &target.proxy_override)?;
    } else {
        run_networksetup(&["-setwebproxystate", svc, "off"])?;
        if target.secure_proxy_enable == Some(1) {
            if let Some(ref sec_server) = target.secure_proxy_server {
                let (h, p) = split_proxy_endpoint(sec_server);
                run_networksetup(&["-setsecurewebproxy", svc, h, p])?;
            }
        } else {
            run_networksetup(&["-setsecurewebproxystate", svc, "off"])?;
        }
        if target.socks_proxy_enable == Some(1) {
            if let Some(ref socks_server) = target.socks_proxy_server {
                let (h, p) = split_proxy_endpoint(socks_server);
                run_networksetup(&["-setsocksfirewallproxy", svc, h, p])?;
            }
        } else {
            run_networksetup(&["-setsocksfirewallproxystate", svc, "off"])?;
        }
        run_networksetup(&["-setautoproxystate", svc, "off"])?;
        write_macos_bypass_domains(svc, &target.proxy_override)?;
    }
    Ok(())
}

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
    let mut first_err: Option<anyhow::Error> = None;
    for svc in services {
        match read_macos_service_snapshot(svc) {
            Ok(current_svc) => {
                if is_owned_by_journal(&recovery.applied, &current_svc) {
                    let orig = recovery
                        .service_originals
                        .get(svc)
                        .unwrap_or(&recovery.original);
                    if let Err(err) = write_macos_service_snapshot(svc, orig) {
                        first_err.get_or_insert(err);
                    } else {
                        restored_any = true;
                    }
                }
            }
            Err(err) => {
                first_err.get_or_insert(err);
            }
        }
    }
    if let Some(err) = first_err {
        return Err(err);
    }
    std::fs::remove_file(journal_path(dir))?;
    Ok(restored_any)
}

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
