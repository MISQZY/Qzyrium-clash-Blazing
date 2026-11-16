use crate::core::ActiveConfigBuilder;
use crate::profile::CustomRuleItem;
use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::process::Command;

struct ValidationFile(PathBuf);
impl Drop for ValidationFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Validate the synthesized configuration with Mihomo, retaining rejected user
/// rules in the editor while excluding them from the effective configuration.
pub async fn validate_rules(
    builder: &ActiveConfigBuilder,
    profile: &str,
    mut rules: Vec<CustomRuleItem>,
    binary: &Path,
    data_dir: &Path,
) -> Result<Vec<CustomRuleItem>> {
    #[cfg(windows)]
    crate::sys::process_job::ensure_child_job().map_err(anyhow::Error::msg)?;
    let mut ids = std::collections::HashSet::new();
    for rule in &mut rules {
        if rule.id.is_empty() || !ids.insert(rule.id.clone()) {
            bail!("Rule IDs must be nonempty and unique");
        }
        if rule
            .position
            .as_deref()
            .is_some_and(|value| value != "top" && value != "bottom")
        {
            bail!("Invalid rule position");
        }
        rule.validation_error = None;
    }
    std::fs::create_dir_all(data_dir)?;
    let file = ValidationFile(data_dir.join(format!(".validate-{}.yaml", uuid::Uuid::new_v4())));
    loop {
        let (config, rule_ids) = builder
            .clone()
            .with_rules(rules.clone())
            .render_with_rule_ids(profile)?;
        std::fs::write(&file.0, config)?;
        let mut command = Command::new(binary);
        command
            .args(["-t", "-d"])
            .arg(data_dir)
            .arg("-f")
            .arg(&file.0)
            .kill_on_drop(true);
        #[cfg(windows)]
        command.creation_flags(0x08000000);
        let output = tokio::time::timeout(Duration::from_secs(15), command.output())
            .await
            .context("Profile validation timed out")?
            .context("Failed to run Mihomo configuration validation")?;
        if output.status.success() {
            return Ok(rules);
        }
        let output = format!(
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let attributed = output.find("rules[").and_then(|start| {
            let rest = &output[start + 6..];
            let end = rest.find(']')?;
            let index = rest[..end].parse::<usize>().ok()?;
            let id = rule_ids.get(index)?.as_ref()?;
            Some((
                id.clone(),
                output[start..]
                    .lines()
                    .next()
                    .unwrap_or("")
                    .chars()
                    .take(2048)
                    .collect::<String>(),
            ))
        });
        if let Some((id, detail)) = attributed {
            if let Some(rule) = rules
                .iter_mut()
                .find(|rule| rule.id == id && rule.validation_error.is_none())
            {
                rule.validation_error = Some(detail);
                continue;
            }
        }
        // Provider, base profile, timeout and process failures must remain fatal.
        bail!(
            "Profile validation failed: {}",
            output.chars().take(4096).collect::<String>()
        );
    }
}
