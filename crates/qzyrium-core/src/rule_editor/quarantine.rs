use super::parser::parse_rule_string_with_id;
use super::types::VisualRuleItem;
use super::validator::validate_visual_rule;
use crate::models::CustomRuleItem;
use anyhow::{bail, Context, Result};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::OnceLock;
use std::time::Duration;

/// Quarantine locally-invalid custom/replaced rules by assigning `validation_error`,
/// while clearing stale `validation_error` on valid enabled rules so repaired rules recover.
pub fn quarantine_invalid_rules_local(mut rules: Vec<CustomRuleItem>) -> Vec<CustomRuleItem> {
    for r in &mut rules {
        if r.is_deleted || !r.enabled {
            continue;
        }
        let is_custom_or_replaced = r.source_rule.is_none() || r.replacement_rule.is_some();
        if !is_custom_or_replaced {
            r.validation_error = None;
            continue;
        }
        let vis = if let Some(ref repl) = r.replacement_rule {
            parse_rule_string_with_id(repl, false, r.id.clone())
        } else {
            VisualRuleItem {
                id: r.id.clone(),
                rule_type: r.rule_type.clone(),
                payload: r.payload.clone(),
                proxy: r.proxy.clone(),
                additional_params: r.additional_params.clone(),
                position: r.position.clone(),
                is_custom: true,
                is_deleted: false,
                offset: r.offset,
                source_rule: r.source_rule.clone(),
                source_occurrence: r.source_occurrence,
                is_moved: false,
                enabled: true,
                validation_error: None,
            }
        };
        r.validation_error = validate_visual_rule(&vis).err();
    }
    rules
}

/// Parse a `rules[N]` error from Mihomo `-t` output.
pub fn parse_mihomo_rule_error(output: &str) -> Option<(usize, String)> {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        regex::Regex::new(r"(?i)rules\[(\d+)\]([^\r\n]*)").expect("valid rule error regex")
    });
    for line in output.lines() {
        if let Some(caps) = re.captures(line) {
            if let Ok(idx) = caps[1].parse::<usize>() {
                let tail = caps
                    .get(2)
                    .map(|m| m.as_str().trim())
                    .unwrap_or("")
                    .trim_end_matches('"')
                    .trim_start_matches(':')
                    .trim();
                let detail = if tail.is_empty() {
                    format!("rules[{}] validation failed", idx)
                } else {
                    tail.to_string()
                };
                return Some((idx, detail));
            }
        }
    }
    None
}

struct TempValidateFileGuard(PathBuf);

impl Drop for TempValidateFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Validate custom rules against Mihomo (`mihomo -t`) in a quarantine loop:
/// 1. Locally validates enabled custom/replaced rules first (quarantining syntax/type errors).
/// 2. Iteratively runs `mihomo -t` on the synthesized config; if Mihomo reports a `rules[N]`
///    error pointing to a user-owned rule, assigns `validation_error` to that rule and retries
///    so valid rules still apply and the faulty rule is safely preserved in quarantine.
/// 3. Base-profile, provider, timeout, or non-rule Mihomo failures remain fatal errors.
pub async fn validate_rules_with_mihomo(
    builder: &crate::config_builder::ActiveConfigBuilder,
    profile_yaml: &str,
    rules: Vec<CustomRuleItem>,
    mihomo_binary: &Path,
    run_dir: &Path,
) -> Result<Vec<CustomRuleItem>> {
    let mut rules = quarantine_invalid_rules_local(rules);
    if !mihomo_binary.exists() {
        return Ok(rules);
    }

    tokio::fs::create_dir_all(run_dir)
        .await
        .with_context(|| format!("Failed to create validation directory {:?}", run_dir))?;

    let temp_path = run_dir.join(format!(".validate-{}.yaml", uuid::Uuid::new_v4()));
    let _guard = TempValidateFileGuard(temp_path.clone());

    let max_iters = rules.len().saturating_add(2);
    let mut quarantined_ids: HashSet<String> = HashSet::new();

    for _ in 0..max_iters {
        let (rendered, rule_ids) = builder.render_with_rule_ids(profile_yaml, &rules)?;
        tokio::fs::write(&temp_path, rendered.as_bytes())
            .await
            .context("Failed to write temporary validation config")?;

        let mut cmd = tokio::process::Command::new(mihomo_binary);
        cmd.kill_on_drop(true);
        cmd.arg("-t")
            .arg("-d")
            .arg(run_dir)
            .arg("-f")
            .arg(&temp_path)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            const CREATE_NO_WINDOW: u32 = 0x08000000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let child = cmd
            .spawn()
            .with_context(|| format!("Failed to spawn Mihomo validator {:?}", mihomo_binary))?;
        let output = tokio::time::timeout(Duration::from_secs(15), child.wait_with_output())
            .await
            .map_err(|_| anyhow::anyhow!("Mihomo config validation timed out after 15s"))?
            .context("Failed to wait for Mihomo validation process")?;

        if output.status.success() {
            return Ok(rules);
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let combined = format!("{}\n{}", stdout, stderr);

        if let Some((rule_idx, detail)) = parse_mihomo_rule_error(&combined) {
            if let Some(Some(rule_id)) = rule_ids.get(rule_idx) {
                if quarantined_ids.insert(rule_id.clone()) {
                    if let Some(target) = rules.iter_mut().find(|r| r.id == *rule_id) {
                        target.validation_error = Some(detail);
                        continue;
                    }
                }
            }
            bail!("Base profile rule error: {}", detail);
        }

        let summary = combined
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .rev()
            .find(|l| {
                let low = l.to_ascii_lowercase();
                low.contains("fatal") || low.contains("error") || low.contains("failed")
            })
            .or_else(|| combined.lines().map(str::trim).filter(|l| !l.is_empty()).last())
            .unwrap_or("Mihomo config test failed");
        bail!("Mihomo config validation failed: {}", summary);
    }

    bail!("Rule validation exceeded maximum quarantine iterations")
}
