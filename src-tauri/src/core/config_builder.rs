use anyhow::{Context, Result};
use serde_yaml::{Mapping, Value};
use std::fs;
use std::path::{Path, PathBuf};

pub struct ActiveConfigBuilder {
    mixed_port: u16,
    controller_port: u16,
    secret: Option<String>,
    tun_enabled: bool,
}

impl ActiveConfigBuilder {
    pub fn new(mixed_port: u16, controller_port: u16, secret: Option<String>, tun_enabled: bool) -> Self {
        Self {
            mixed_port,
            controller_port,
            secret,
            tun_enabled,
        }
    }

    pub fn build_and_write(&self, profile_yaml: &str, output_path: &Path) -> Result<()> {
        let mut doc: Value = serde_yaml::from_str(profile_yaml)
            .unwrap_or_else(|_| Value::Mapping(Mapping::new()));

        let map = match doc {
            Value::Mapping(ref mut m) => m,
            _ => {
                doc = Value::Mapping(Mapping::new());
                match doc {
                    Value::Mapping(ref mut m) => m,
                    _ => unreachable!(),
                }
            }
        };

        // Inject core controller and networking ports
        map.insert(
            Value::String("mixed-port".to_string()),
            Value::Number(self.mixed_port.into()),
        );
        map.insert(
            Value::String("external-controller".to_string()),
            Value::String(format!("127.0.0.1:{}", self.controller_port)),
        );

        if let Some(ref sec) = self.secret {
            map.insert(
                Value::String("secret".to_string()),
                Value::String(sec.clone()),
            );
        }

        // Configure TUN interface
        let mut tun_map = Mapping::new();
        tun_map.insert(Value::String("enable".to_string()), Value::Bool(self.tun_enabled));
        tun_map.insert(Value::String("stack".to_string()), Value::String("mixed".to_string()));
        tun_map.insert(Value::String("auto-route".to_string()), Value::Bool(true));
        tun_map.insert(Value::String("auto-detect-interface".to_string()), Value::Bool(true));
        map.insert(Value::String("tun".to_string()), Value::Mapping(tun_map));

        let rendered = serde_yaml::to_string(&doc).context("Failed to serialize active YAML config")?;

        // Atomic write: write to temp file then rename
        if let Some(parent) = output_path.parent() {
            fs::create_dir_all(parent)?;
        }

        let temp_path = output_path.with_extension(format!("tmp.{}", uuid::Uuid::new_v4()));
        fs::write(&temp_path, rendered.as_bytes())?;
        fs::rename(&temp_path, output_path)?;

        Ok(())
    }
}
