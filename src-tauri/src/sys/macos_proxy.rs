use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::{path::{Path, PathBuf}, sync::Arc};
use super::desktop_command::{CommandRunner, NativeCommands};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MacosServiceSnapshot {
    pub service: String,
    pub http_enabled: bool,
    pub http_host: String,
    pub http_port: u16,
    pub https_enabled: bool,
    pub https_host: String,
    pub https_port: u16,
    pub socks_enabled: bool,
    pub socks_host: String,
    pub socks_port: u16,
    pub auto_enabled: bool,
    pub auto_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MacosProxySnapshot {
    pub version: u32,
    pub services: Vec<MacosServiceSnapshot>,
}

pub struct MacosProxySettings {
    pub recovery_file: PathBuf,
    pub runner: Arc<dyn CommandRunner>,
}

impl MacosProxySettings {
    pub fn new(recovery_file: PathBuf) -> Self {
        Self {
            recovery_file,
            runner: Arc::new(NativeCommands),
        }
    }

    pub fn read_snapshot(path: &Path) -> Result<Option<MacosProxySnapshot>> {
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        if bytes.len() > 1024 * 1024 {
            bail!("macOS proxy recovery file is too large");
        }
        let snapshot: MacosProxySnapshot = serde_json::from_slice(&bytes).context("Invalid macOS proxy recovery file")?;
        if snapshot.version != 1 {
            bail!("Unsupported macOS proxy recovery version");
        }
        Ok(Some(snapshot))
    }

    pub fn write_snapshot(path: &Path, snapshot: &MacosProxySnapshot) -> Result<()> {
        use std::io::Write;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let temp = path.with_extension(format!("tmp.{}", uuid::Uuid::new_v4()));
        let result = (|| -> Result<()> {
            let mut file = std::fs::File::create(&temp)?;
            file.write_all(&serde_json::to_vec_pretty(snapshot)?)?;
            file.sync_all()?;
            drop(file);
            std::fs::rename(&temp, path)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(temp);
        }
        result
    }

    pub fn get_network_services(&self) -> Result<Vec<String>> {
        let output = self.runner.run("networksetup", &["-listallnetworkservices"])?;
        let mut services = Vec::new();
        for line in output.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty()
                || trimmed.starts_with('*')
                || trimmed.contains("An asterisk (*) denotes that the network service is disabled")
            {
                continue;
            }
            services.push(trimmed.to_string());
        }
        Ok(services)
    }

    fn parse_standard_proxy(output: &str) -> (bool, String, u16) {
        let mut enabled = false;
        let mut host = String::new();
        let mut port = 0;
        for line in output.lines() {
            let trimmed = line.trim();
            if let Some(val) = trimmed.strip_prefix("Enabled: ") {
                enabled = val.eq_ignore_ascii_case("yes");
            } else if let Some(val) = trimmed.strip_prefix("Server: ") {
                host = val.trim().to_string();
            } else if let Some(val) = trimmed.strip_prefix("Port: ") {
                port = val.trim().parse().unwrap_or(0);
            }
        }
        (enabled, host, port)
    }

    fn parse_auto_proxy(output: &str) -> (bool, String) {
        let mut enabled = false;
        let mut url = String::new();
        for line in output.lines() {
            let trimmed = line.trim();
            if let Some(val) = trimmed.strip_prefix("Enabled: ") {
                enabled = val.eq_ignore_ascii_case("yes");
            } else if let Some(val) = trimmed.strip_prefix("URL: ") {
                url = val.trim().to_string();
            }
        }
        (enabled, url)
    }

    pub fn capture(&self) -> Result<MacosProxySnapshot> {
        if let Some(existing) = Self::read_snapshot(&self.recovery_file)? {
            return Ok(existing);
        }
        let service_names = self.get_network_services()?;
        let mut services = Vec::new();

        for service in service_names {
            let (http_enabled, http_host, http_port) = Self::parse_standard_proxy(
                &self.runner.run("networksetup", &["-getwebproxy", &service])?,
            );
            let (https_enabled, https_host, https_port) = Self::parse_standard_proxy(
                &self.runner.run("networksetup", &["-getsecurewebproxy", &service])?,
            );
            let (socks_enabled, socks_host, socks_port) = Self::parse_standard_proxy(
                &self.runner.run("networksetup", &["-getsocksfirewallproxy", &service])?,
            );
            let (auto_enabled, auto_url) = Self::parse_auto_proxy(
                &self.runner.run("networksetup", &["-getautoproxyurl", &service])?,
            );

            services.push(MacosServiceSnapshot {
                service,
                http_enabled,
                http_host,
                http_port,
                https_enabled,
                https_host,
                https_port,
                socks_enabled,
                socks_host,
                socks_port,
                auto_enabled,
                auto_url,
            });
        }

        let snapshot = MacosProxySnapshot {
            version: 1,
            services,
        };
        Self::write_snapshot(&self.recovery_file, &snapshot)?;
        Ok(snapshot)
    }

    pub fn set_manual(&self, host: &str, port: u16) -> Result<()> {
        let snapshot = self.capture()?;
        let port_str = port.to_string();
        for s in &snapshot.services {
            self.runner.run("networksetup", &["-setwebproxy", &s.service, host, &port_str])?;
            self.runner.run("networksetup", &["-setwebproxystate", &s.service, "on"])?;
            self.runner.run("networksetup", &["-setsecurewebproxy", &s.service, host, &port_str])?;
            self.runner.run("networksetup", &["-setsecurewebproxystate", &s.service, "on"])?;
            self.runner.run("networksetup", &["-setsocksfirewallproxy", &s.service, host, &port_str])?;
            self.runner.run("networksetup", &["-setsocksfirewallproxystate", &s.service, "on"])?;
            self.runner.run("networksetup", &["-setautoproxystate", &s.service, "off"])?;
        }
        Ok(())
    }

    pub fn set_auto(&self, url: &str) -> Result<()> {
        let snapshot = self.capture()?;
        for s in &snapshot.services {
            self.runner.run("networksetup", &["-setautoproxyurl", &s.service, url])?;
            self.runner.run("networksetup", &["-setautoproxystate", &s.service, "on"])?;
            self.runner.run("networksetup", &["-setwebproxystate", &s.service, "off"])?;
            self.runner.run("networksetup", &["-setsecurewebproxystate", &s.service, "off"])?;
            self.runner.run("networksetup", &["-setsocksfirewallproxystate", &s.service, "off"])?;
        }
        Ok(())
    }

    pub fn restore(&self) -> Result<()> {
        let Some(snapshot) = Self::read_snapshot(&self.recovery_file)? else {
            return Ok(());
        };
        let mut errors = Vec::new();
        for s in &snapshot.services {
            let res = (|| -> Result<()> {
                let http_port_str = s.http_port.to_string();
                if !s.http_host.is_empty() && s.http_port > 0 {
                    let _ = self.runner.run("networksetup", &["-setwebproxy", &s.service, &s.http_host, &http_port_str]);
                }
                let _ = self.runner.run("networksetup", &["-setwebproxystate", &s.service, if s.http_enabled { "on" } else { "off" }]);

                let https_port_str = s.https_port.to_string();
                if !s.https_host.is_empty() && s.https_port > 0 {
                    let _ = self.runner.run("networksetup", &["-setsecurewebproxy", &s.service, &s.https_host, &https_port_str]);
                }
                let _ = self.runner.run("networksetup", &["-setsecurewebproxystate", &s.service, if s.https_enabled { "on" } else { "off" }]);

                let socks_port_str = s.socks_port.to_string();
                if !s.socks_host.is_empty() && s.socks_port > 0 {
                    let _ = self.runner.run("networksetup", &["-setsocksfirewallproxy", &s.service, &s.socks_host, &socks_port_str]);
                }
                let _ = self.runner.run("networksetup", &["-setsocksfirewallproxystate", &s.service, if s.socks_enabled { "on" } else { "off" }]);

                if !s.auto_url.is_empty() {
                    let _ = self.runner.run("networksetup", &["-setautoproxyurl", &s.service, &s.auto_url]);
                }
                let _ = self.runner.run("networksetup", &["-setautoproxystate", &s.service, if s.auto_enabled { "on" } else { "off" }]);
                Ok(())
            })();
            if let Err(e) = res {
                errors.push(e.to_string());
            }
        }
        if !errors.is_empty() {
            bail!("macOS proxy recovery incomplete: {}; snapshot retained", errors.join("; "));
        }
        let _ = std::fs::remove_file(&self.recovery_file);
        Ok(())
    }

    pub fn get_status(&self) -> Result<bool> {
        let Some(snapshot) = Self::read_snapshot(&self.recovery_file)? else {
            return Ok(false);
        };
        for s in &snapshot.services {
            if let Ok(output) = self.runner.run("networksetup", &["-getwebproxy", &s.service]) {
                if Self::parse_standard_proxy(&output).0 {
                    return Ok(true);
                }
            }
            if let Ok(output) = self.runner.run("networksetup", &["-getautoproxyurl", &s.service]) {
                if Self::parse_auto_proxy(&output).0 {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    pub fn disable(&self) -> Result<()> {
        self.restore()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use tempfile::tempdir;

    struct FakeRunner {
        calls: Mutex<Vec<Vec<String>>>,
    }

    impl CommandRunner for FakeRunner {
        fn run(&self, program: &str, args: &[&str]) -> Result<String> {
            let mut line = vec![program.to_string()];
            line.extend(args.iter().map(|s| s.to_string()));
            self.calls.lock().unwrap().push(line);

            if program == "networksetup" && args.first() == Some(&"-listallnetworkservices") {
                return Ok("An asterisk (*) denotes that the network service is disabled.\nWi-Fi\n*Bluetooth PAN\nEthernet\n".into());
            }
            if program == "networksetup" && args.contains(&"-getwebproxy") {
                return Ok("Enabled: No\nServer: \nPort: 0\nAuthenticated Proxy Enabled: 0\n".into());
            }
            if program == "networksetup" && args.contains(&"-getsecurewebproxy") {
                return Ok("Enabled: No\nServer: \nPort: 0\nAuthenticated Proxy Enabled: 0\n".into());
            }
            if program == "networksetup" && args.contains(&"-getsocksfirewallproxy") {
                return Ok("Enabled: No\nServer: \nPort: 0\nAuthenticated Proxy Enabled: 0\n".into());
            }
            if program == "networksetup" && args.contains(&"-getautoproxyurl") {
                return Ok("URL: \nEnabled: No\n".into());
            }
            Ok(String::new())
        }
    }

    #[test]
    fn test_macos_proxy_lifecycle_and_recovery() {
        let dir = tempdir().unwrap();
        let recovery = dir.path().join("macos-proxy-recovery.json");
        let fake = Arc::new(FakeRunner { calls: Mutex::new(Vec::new()) });
        let service = MacosProxySettings {
            recovery_file: recovery.clone(),
            runner: fake.clone(),
        };

        // Enable manual proxy
        service.set_manual("127.0.0.1", 7890).unwrap();
        assert!(recovery.exists());

        let snapshot = MacosProxySettings::read_snapshot(&recovery).unwrap().unwrap();
        assert_eq!(snapshot.services.len(), 2);
        assert_eq!(snapshot.services[0].service, "Wi-Fi");
        assert_eq!(snapshot.services[1].service, "Ethernet");

        // Restore
        service.restore().unwrap();
        assert!(!recovery.exists());
    }
}
