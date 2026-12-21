use super::parser::parse_rule_string_with_id;
use super::types::VisualRuleItem;
use super::validator::validate_visual_rule;
use crate::models::CustomRuleItem;
use crate::process::{format_mihomo_test_error, run_mihomo_config_test};
use anyhow::{bail, Context, Result};
use std::collections::HashSet;
use std::path::Path;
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
            VisualRuleItem::from_custom(r)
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

const MAX_QUARANTINE_ITERS: usize = 16;
const MAX_QUARANTINE_PER_RUN_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_QUARANTINE_TOTAL_BUDGET: Duration = Duration::from_secs(45);

/// Validate custom rules against Mihomo (`mihomo -t`) in a bounded quarantine loop:
/// 1. Locally validates enabled custom/replaced rules first (quarantining syntax/type errors).
/// 2. Iteratively runs `mihomo -t` on the synthesized config; if Mihomo reports a `rules[N]`
///    error pointing to a user-owned rule, assigns `validation_error` to that rule and retries
///    so valid rules still apply and the faulty rule is safely preserved in quarantine.
/// 3. Enforces a hard iteration cap and total wall-clock budget so bulk invalid edits cannot
///    hang validation indefinitely; unvalidated rules are never treated as valid on budget exhaustion.
pub async fn validate_rules_with_mihomo(
    builder: &crate::config_builder::ActiveConfigBuilder,
    profile_yaml: &str,
    rules: Vec<CustomRuleItem>,
    mihomo_binary: &Path,
    run_dir: &Path,
) -> Result<Vec<CustomRuleItem>> {
    validate_rules_with_mihomo_budgeted(
        builder,
        profile_yaml,
        rules,
        mihomo_binary,
        run_dir,
        MAX_QUARANTINE_ITERS,
        MAX_QUARANTINE_TOTAL_BUDGET,
    )
    .await
}

async fn validate_rules_with_mihomo_budgeted(
    builder: &crate::config_builder::ActiveConfigBuilder,
    profile_yaml: &str,
    rules: Vec<CustomRuleItem>,
    mihomo_binary: &Path,
    run_dir: &Path,
    max_iters_cap: usize,
    total_budget: Duration,
) -> Result<Vec<CustomRuleItem>> {
    let mut rules = quarantine_invalid_rules_local(rules);
    if !mihomo_binary.exists() {
        return Ok(rules);
    }

    tokio::fs::create_dir_all(run_dir)
        .await
        .with_context(|| format!("Failed to create validation directory {:?}", run_dir))?;

    let max_iters = rules.len().saturating_add(2).min(max_iters_cap.max(1));
    let deadline = tokio::time::Instant::now() + total_budget;
    let mut quarantined_ids: HashSet<String> = HashSet::new();

    for _ in 0..max_iters {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            bail!(
                "Rule validation time budget exceeded after identifying {} invalid rule(s)",
                quarantined_ids.len()
            );
        }
        let (rendered, rule_ids) = builder.render_with_rule_ids(profile_yaml, &rules)?;
        let dir_owned = run_dir.to_path_buf();
        let temp_file =
            tokio::task::spawn_blocking(move || -> Result<tempfile::NamedTempFile> {
                use std::io::Write;
                let mut file = tempfile::Builder::new()
                    .prefix(".validate-rule-")
                    .suffix(".yaml")
                    .tempfile_in(&dir_owned)
                    .context("Failed to create temporary validation config")?;
                file.write_all(rendered.as_bytes())
                    .context("Failed to write temporary validation config")?;
                file.flush()
                    .context("Failed to flush temporary validation config")?;
                Ok(file)
            })
            .await
            .context("Validation config write task panicked")??;

        let run_timeout = remaining.min(MAX_QUARANTINE_PER_RUN_TIMEOUT);
        let output =
            run_mihomo_config_test(mihomo_binary, run_dir, temp_file.path(), run_timeout).await?;
        drop(temp_file);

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

        bail!(
            "Mihomo config validation failed: {}",
            format_mihomo_test_error(&output)
        );
    }

    bail!(
        "Rule validation exceeded maximum quarantine iterations ({}) after identifying {} invalid rule(s)",
        max_iters,
        quarantined_ids.len()
    )
}

#[cfg(test)]
mod budget_tests {
    use super::*;

    #[tokio::test]
    async fn quarantine_budget_zero_fails_closed_when_binary_exists() {
        let dir = tempfile::tempdir().unwrap();
        let fake_bin = dir.path().join("mihomo.exe");
        std::fs::write(&fake_bin, b"").unwrap();
        let builder = crate::config_builder::ActiveConfigBuilder::from_settings(serde_json::json!({}));
        let err = validate_rules_with_mihomo_budgeted(
            &builder,
            "proxies: []\nrules:\n  - MATCH,DIRECT\n",
            Vec::new(),
            &fake_bin,
            dir.path(),
            4,
            Duration::ZERO,
        )
        .await
        .unwrap_err();
        assert!(err.to_string().contains("budget exceeded"));
    }
}
