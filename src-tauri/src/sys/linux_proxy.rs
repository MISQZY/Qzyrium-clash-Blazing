use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;
use tracing::info;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum LinuxBackend {
    #[serde(rename = "gnome")]
    Gnome,
    #[serde(rename = "kde")]
    Kde,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LinuxSnapshotEntry {
    pub schema: String,
    pub key: String,
    pub value: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LinuxProxySnapshot {
    pub version: u32,
    pub backend: LinuxBackend,
    pub binary: String,
    pub values: Vec<LinuxSnapshotEntry>,
}

pub fn gnome_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        ("org.gnome.system.proxy.http", "host"),
        ("org.gnome.system.proxy.http", "port"),
        ("org.gnome.system.proxy.https", "host"),
        ("org.gnome.system.proxy.https", "port"),
        ("org.gnome.system.proxy.socks", "host"),
        ("org.gnome.system.proxy.socks", "port"),
        ("org.gnome.system.proxy", "ignore-hosts"),
        ("org.gnome.system.proxy", "autoconfig-url"),
        ("org.gnome.system.proxy", "mode"),
    ]
}

pub fn kde_entries() -> Vec<&'static str> {
    vec![
        "httpProxy",
        "httpsProxy",
        "socksProxy",
        "NoProxyFor",
        "Proxy Config Script",
        "ProxyType",
    ]
}

pub fn to_gvariant_string(val: &str) -> String {
    let escaped = val.replace('\\', "\\\\").replace('\'', "\\'");
    format!("'{escaped}'")
}

pub struct LinuxProxySettings {
    recovery_file: PathBuf,
}

impl LinuxProxySettings {
    pub fn new(recovery_file: PathBuf) -> Self {
        Self { recovery_file }
    }

    pub fn is_kde() -> bool {
        let desktop = std::env::var("XDG_CURRENT_DESKTOP")
            .unwrap_or_default()
            .to_lowercase();
        desktop.contains("kde") || std::env::var("KDE_FULL_SESSION").as_deref() == Ok("true")
    }

    pub fn find_kwriteconfig() -> Option<String> {
        for bin in ["kwriteconfig6", "kwriteconfig5"] {
            if Command::new(bin).arg("--help").output().is_ok() {
                return Some(bin.to_string());
            }
        }
        None
    }

    pub fn is_gnome_available() -> bool {
        Command::new("gsettings")
            .arg("--version")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }

    pub fn read_snapshot(path: &Path) -> Result<Option<LinuxProxySnapshot>> {
        if !path.exists() {
            return Ok(None);
        }
        let data = std::fs::read_to_string(path)?;
        if data.len() > 1024 * 1024 {
            bail!("Linux proxy recovery file is too large");
        }
        let snap: LinuxProxySnapshot =
            serde_json::from_str(&data).context("Invalid Linux proxy recovery file format")?;
        if snap.version != 1 {
            bail!("Unsupported Linux proxy recovery file version");
        }
        Ok(Some(snap))
    }

    pub fn write_snapshot(path: &Path, snapshot: &LinuxProxySnapshot) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let temp = path.with_extension(format!("tmp.{}", uuid::Uuid::new_v4()));
        let json = serde_json::to_string_pretty(snapshot)?;
        std::fs::write(&temp, json)?;
        std::fs::rename(temp, path)?;
        Ok(())
    }

    pub fn capture(&self) -> Result<LinuxProxySnapshot> {
        if let Some(existing) = Self::read_snapshot(&self.recovery_file)? {
            return Ok(existing);
        }

        let is_kde_env = Self::is_kde();
        let kwrite = if is_kde_env {
            Self::find_kwriteconfig()
        } else {
            None
        };
        let backend = if kwrite.is_some() {
            LinuxBackend::Kde
        } else if Self::is_gnome_available() {
            LinuxBackend::Gnome
        } else {
            LinuxBackend::Kde
        };

        let binary = match backend {
            LinuxBackend::Gnome => "gsettings".to_string(),
            LinuxBackend::Kde => kwrite
                .or_else(Self::find_kwriteconfig)
                .unwrap_or_else(|| "kwriteconfig5".to_string()),
        };

        let mut values = Vec::new();
        let absent_sentinel = format!("qzyrium-absent-{}", uuid::Uuid::new_v4());

        match backend {
            LinuxBackend::Gnome => {
                for (schema, key) in gnome_entries() {
                    let out = Command::new(&binary)
                        .args(["get", schema, key])
                        .output();
                    let val = match out {
                        Ok(o) if o.status.success() => {
                            let text = String::from_utf8_lossy(&o.stdout).trim().to_string();
                            Some(text)
                        }
                        _ => None,
                    };
                    values.push(LinuxSnapshotEntry {
                        schema: schema.to_string(),
                        key: key.to_string(),
                        value: val,
                    });
                }
            }
            LinuxBackend::Kde => {
                let kread = binary.replace("kwriteconfig", "kreadconfig");
                for key in kde_entries() {
                    let out = Command::new(&kread)
                        .args([
                            "--file",
                            "kioslaverc",
                            "--group",
                            "Proxy Settings",
                            "--key",
                            key,
                            "--default",
                            &absent_sentinel,
                        ])
                        .output();
                    let val = match out {
                        Ok(o) if o.status.success() => {
                            let text = String::from_utf8_lossy(&o.stdout).trim().to_string();
                            if text == absent_sentinel {
                                None
                            } else {
                                Some(text)
                            }
                        }
                        _ => None,
                    };
                    values.push(LinuxSnapshotEntry {
                        schema: "Proxy Settings".to_string(),
                        key: key.to_string(),
                        value: val,
                    });
                }
            }
        }

        let snapshot = LinuxProxySnapshot {
            version: 1,
            backend,
            binary,
            values,
        };

        Self::write_snapshot(&self.recovery_file, &snapshot)?;
        Ok(snapshot)
    }

    pub fn restore(&self) -> Result<()> {
        let Some(snapshot) = Self::read_snapshot(&self.recovery_file)? else {
            return Ok(());
        };

        for entry in &snapshot.values {
            match snapshot.backend {
                LinuxBackend::Gnome => {
                    if let Some(ref val) = entry.value {
                        let _ = Command::new(&snapshot.binary)
                            .args(["set", &entry.schema, &entry.key, val])
                            .output();
                    } else {
                        let _ = Command::new(&snapshot.binary)
                            .args(["reset", &entry.schema, &entry.key])
                            .output();
                    }
                }
                LinuxBackend::Kde => {
                    if let Some(ref val) = entry.value {
                        let _ = Command::new(&snapshot.binary)
                            .args([
                                "--file",
                                "kioslaverc",
                                "--group",
                                &entry.schema,
                                "--key",
                                &entry.key,
                                val,
                            ])
                            .output();
                    } else {
                        let _ = Command::new(&snapshot.binary)
                            .args([
                                "--file",
                                "kioslaverc",
                                "--group",
                                &entry.schema,
                                "--key",
                                &entry.key,
                                "--delete",
                            ])
                            .output();
                    }
                }
            }
        }

        if snapshot.backend == LinuxBackend::Kde {
            reload_kde();
        }

        let _ = std::fs::remove_file(&self.recovery_file);
        Ok(())
    }

    pub fn set_manual(&self, host: &str, port: u16, bypass: &[String]) -> Result<()> {
        let snapshot = self.capture()?;
        let address = if host.contains(':') && !host.starts_with('[') {
            format!("[{host}]")
        } else {
            host.to_string()
        };

        match snapshot.backend {
            LinuxBackend::Gnome => {
                let gv_host = to_gvariant_string(&address);
                let _ = Command::new(&snapshot.binary)
                    .args(["set", "org.gnome.system.proxy", "mode", "'manual'"])
                    .output();
                let _ = Command::new(&snapshot.binary)
                    .args(["set", "org.gnome.system.proxy.http", "host", &gv_host])
                    .output();
                let _ = Command::new(&snapshot.binary)
                    .args([
                        "set",
                        "org.gnome.system.proxy.http",
                        "port",
                        &port.to_string(),
                    ])
                    .output();
                let _ = Command::new(&snapshot.binary)
                    .args(["set", "org.gnome.system.proxy.https", "host", &gv_host])
                    .output();
                let _ = Command::new(&snapshot.binary)
                    .args([
                        "set",
                        "org.gnome.system.proxy.https",
                        "port",
                        &port.to_string(),
                    ])
                    .output();
                let _ = Command::new(&snapshot.binary)
                    .args(["set", "org.gnome.system.proxy.socks", "host", &gv_host])
                    .output();
                let _ = Command::new(&snapshot.binary)
                    .args([
                        "set",
                        "org.gnome.system.proxy.socks",
                        "port",
                        &port.to_string(),
                    ])
                    .output();

                let ignore_items: Vec<String> = bypass.iter().map(|b| to_gvariant_string(b)).collect();
                let ignore_hosts = format!("[{}]", ignore_items.join(", "));
                let _ = Command::new(&snapshot.binary)
                    .args(["set", "org.gnome.system.proxy", "ignore-hosts", &ignore_hosts])
                    .output();
            }
            LinuxBackend::Kde => {
                let url = format!("http://{address}:{port}");
                let socks_url = format!("socks://{address}:{port}");
                let _ = Command::new(&snapshot.binary)
                    .args(["--file", "kioslaverc", "--group", "Proxy Settings", "--key", "ProxyType", "1"])
                    .output();
                let _ = Command::new(&snapshot.binary)
                    .args(["--file", "kioslaverc", "--group", "Proxy Settings", "--key", "httpProxy", &url])
                    .output();
                let _ = Command::new(&snapshot.binary)
                    .args(["--file", "kioslaverc", "--group", "Proxy Settings", "--key", "httpsProxy", &url])
                    .output();
                let _ = Command::new(&snapshot.binary)
                    .args(["--file", "kioslaverc", "--group", "Proxy Settings", "--key", "socksProxy", &socks_url])
                    .output();
                let _ = Command::new(&snapshot.binary)
                    .args(["--file", "kioslaverc", "--group", "Proxy Settings", "--key", "NoProxyFor", &bypass.join(",")])
                    .output();
                reload_kde();
            }
        }
        Ok(())
    }

    pub fn set_auto(&self, pac_url: &str) -> Result<()> {
        let snapshot = self.capture()?;
        match snapshot.backend {
            LinuxBackend::Gnome => {
                let gv_url = to_gvariant_string(pac_url);
                let _ = Command::new(&snapshot.binary)
                    .args(["set", "org.gnome.system.proxy", "mode", "'auto'"])
                    .output();
                let _ = Command::new(&snapshot.binary)
                    .args(["set", "org.gnome.system.proxy", "autoconfig-url", &gv_url])
                    .output();
            }
            LinuxBackend::Kde => {
                let _ = Command::new(&snapshot.binary)
                    .args(["--file", "kioslaverc", "--group", "Proxy Settings", "--key", "ProxyType", "2"])
                    .output();
                let _ = Command::new(&snapshot.binary)
                    .args(["--file", "kioslaverc", "--group", "Proxy Settings", "--key", "Proxy Config Script", pac_url])
                    .output();
                reload_kde();
            }
        }
        Ok(())
    }

    pub fn get_status(&self) -> Result<bool> {
        let Some(snapshot) = Self::read_snapshot(&self.recovery_file)? else { return Ok(false); };
        let output = match snapshot.backend {
            LinuxBackend::Gnome => Command::new(&snapshot.binary).args(["get", "org.gnome.system.proxy", "mode"]).output()?,
            LinuxBackend::Kde => Command::new(snapshot.binary.replace("kwriteconfig", "kreadconfig"))
                .args(["--file", "kioslaverc", "--group", "Proxy Settings", "--key", "ProxyType"]).output()?,
        };
        if !output.status.success() { bail!("Cannot read desktop proxy status"); }
        let value = String::from_utf8_lossy(&output.stdout);
        Ok(matches!(value.trim().trim_matches('\''), "manual" | "auto" | "1" | "2"))
    }

    pub fn disable(&self) -> Result<()> {
        self.restore()
    }
}

pub fn reload_kde() {
    let _ = Command::new("dbus-send")
        .args([
            "--type=signal",
            "--dest=org.kde.kded5",
            "/kded",
            "org.kde.kded5.reloadConfiguration",
        ])
        .output();
    let _ = Command::new("dbus-send")
        .args([
            "--type=signal",
            "--dest=org.kde.kded6",
            "/kded",
            "org.kde.kded6.reloadConfiguration",
        ])
        .output();
    let _ = Command::new("dbus-send")
        .args([
            "--type=signal",
            "/KIO/Scheduler",
            "org.kde.KIO.Scheduler.reparseSlaveConfiguration",
            "string:",
        ])
        .output();
}

pub fn flush_system_dns() {
    #[cfg(windows)]
    {
        let _ = Command::new("ipconfig").arg("/flushdns").output();
    }
    #[cfg(target_os = "linux")]
    {
        let _ = Command::new("resolvectl").arg("flush-caches").output();
    }
}

pub fn grant_linux_core_capabilities(binary: &Path) -> Result<()> {
    if !cfg!(target_os = "linux") {
        return Ok(());
    }

    let setcap_candidates = [
        "/usr/sbin/setcap",
        "/sbin/setcap",
        "/usr/bin/setcap",
        "/bin/setcap",
    ];

    let setcap_bin = setcap_candidates
        .iter()
        .find(|p| Path::new(p).exists())
        .copied();

    let Some(setcap) = setcap_bin else {
        bail!("Cannot install Mihomo network capabilities: install libcap2-bin (Debian/Ubuntu) or libcap (RPM).");
    };

    let bin_str = binary.to_string_lossy();
    let args = ["cap_net_admin,cap_net_bind_service+ep", &bin_str];

    let is_root = false; // By default invoke pkexec for unprivileged user
    let res = if is_root {
        Command::new(setcap).args(args).status()
    } else {
        Command::new("/usr/bin/pkexec")
            .arg(setcap)
            .args(args)
            .status()
    };

    match res {
        Ok(s) if s.success() => {
            info!("Successfully granted Linux core network capabilities");
            Ok(())
        }
        _ => {
            bail!("Cannot install Mihomo network capabilities. Authorize the setcap request through polkit and ensure filesystem supports file capabilities.");
        }
    }
}

pub fn apply_linux_startup(enabled: bool) -> Result<()> {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    let autostart_dir = Path::new(&home).join(".config").join("autostart");
    let desktop_file = autostart_dir.join("qzyrium-clash.desktop");

    if !enabled {
        if desktop_file.exists() {
            let _ = std::fs::remove_file(&desktop_file);
            info!("Removed Linux autostart desktop entry");
        }
        return Ok(());
    }

    std::fs::create_dir_all(&autostart_dir)?;
    let exec_path = std::env::var("APPIMAGE")
        .or_else(|_| std::env::current_exe().map(|p| p.to_string_lossy().to_string()))
        .unwrap_or_else(|_| "qzyrium-clash".into());

    let entry = format!(
r#"[Desktop Entry]
Type=Application
Version=1.0
Name=Qzyrium Clash
Comment=Qzyrium Clash VPN Client
Exec="{exec_path}" --silent
Icon=qzyrium-clash
Terminal=false
Categories=Network;
StartupWMClass=Qzyrium-clash
X-GNOME-Autostart-enabled=true
"#
    );

    std::fs::write(&desktop_file, entry)?;
    info!("Configured Linux autostart: {:?}", desktop_file);
    Ok(())
}
