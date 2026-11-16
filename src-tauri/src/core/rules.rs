use crate::profile::CustomRuleItem;
use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::collections::HashMap;

#[derive(Clone)]
struct Entry {
    value: String,
    id: Option<String>,
    offset: Option<u64>,
    bottom: bool,
    disabled: bool,
}

pub fn split_rule_fields(value: &str) -> Vec<&str> {
    let mut depth = 0usize;
    let mut start = 0;
    let mut fields = Vec::new();
    for (index, ch) in value.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                fields.push(&value[start..index]);
                start = index + 1;
            }
            _ => {}
        }
    }
    fields.push(&value[start..]);
    fields
}

fn invalid(rule: &CustomRuleItem) -> bool {
    rule.validation_error
        .as_ref()
        .is_some_and(|error| !error.is_empty())
}

fn rule_text(rule: &CustomRuleItem) -> String {
    let kind = rule.rule_type.trim().to_uppercase();
    let target = if rule.target.trim().is_empty() {
        "DIRECT"
    } else {
        rule.target.trim()
    };
    let mut value = if kind == "MATCH" {
        format!("MATCH,{}", target)
    } else {
        format!("{},{},{}", kind, rule.payload.trim(), target)
    };
    for param in &rule.additional_params {
        value.push(',');
        value.push_str(param);
    }
    value
}

/// Preserve the Electron editor's source occurrence, move, delete and append semantics.
/// IDs describe the effective rule index so validation can quarantine only user changes.
pub fn apply_rule_overrides(
    doc: &mut Value,
    rules: &[CustomRuleItem],
) -> Result<Vec<Option<String>>> {
    let base_rules = match doc.get("rules") {
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| {
                item.as_str()
                    .map(str::trim)
                    .map(str::to_string)
                    .context("Profile rules must be strings")
            })
            .collect::<Result<Vec<_>>>()?,
        _ => Vec::new(),
    };
    if rules.is_empty() {
        return Ok(vec![None; base_rules.len()]);
    }
    let sources: HashMap<_, _> = rules
        .iter()
        .filter_map(|rule| {
            rule.source_rule
                .as_ref()
                .map(|source| ((source.as_str(), rule.source_occurrence.unwrap_or(0)), rule))
        })
        .collect();
    let deleted: Vec<_> = rules
        .iter()
        .filter(|rule| rule.is_deleted && rule.enabled && rule.source_rule.is_none())
        .collect();
    let mut occurrences: HashMap<String, u64> = HashMap::new();
    let mut base = Vec::new();
    let mut overrides = Vec::new();
    for value in base_rules {
        let occurrence = occurrences.entry(value.clone()).or_default();
        let source = sources.get(&(value.as_str(), *occurrence)).copied();
        *occurrence += 1;
        if let Some(source) = source {
            overrides.push(Entry {
                value: source.replacement_rule.clone().unwrap_or(value),
                id: source
                    .replacement_rule
                    .as_ref()
                    .filter(|text| !text.is_empty())
                    .map(|_| source.id.clone()),
                offset: source.offset,
                bottom: false,
                disabled: source.is_deleted || !source.enabled || invalid(source),
            });
        } else {
            let fields = split_rule_fields(&value);
            let kind = fields[0].trim().to_uppercase();
            let payload = if kind == "MATCH" {
                ""
            } else {
                fields.get(1).copied().unwrap_or("").trim()
            };
            let target = fields
                .get(if kind == "MATCH" { 1 } else { 2 })
                .copied()
                .unwrap_or("")
                .trim();
            let disabled = deleted.iter().any(|rule| {
                rule.rule_type.to_uppercase() == kind
                    && (kind == "MATCH" || rule.payload == payload)
                    && (rule.target.is_empty() || rule.target == target)
            });
            base.push(Entry {
                value,
                id: None,
                offset: None,
                bottom: false,
                disabled,
            });
        }
    }
    for rule in rules
        .iter()
        .filter(|rule| rule.source_rule.is_none() && !rule.is_deleted)
    {
        overrides.push(Entry {
            value: rule_text(rule),
            id: Some(rule.id.clone()),
            offset: rule.offset,
            bottom: rule.position.as_deref() == Some("bottom"),
            disabled: !rule.enabled || invalid(rule),
        });
    }
    let bottom_index = base
        .iter()
        .rposition(|entry| entry.value.to_uppercase().starts_with("MATCH,"))
        .unwrap_or(base.len());
    let mut result: Vec<Entry> = overrides
        .iter()
        .filter(|entry| entry.offset.is_none() && !entry.bottom)
        .cloned()
        .collect();
    result.extend_from_slice(&base[..bottom_index]);
    result.extend(
        overrides
            .iter()
            .filter(|entry| entry.offset.is_none() && entry.bottom)
            .cloned(),
    );
    result.extend_from_slice(&base[bottom_index..]);
    let total = result.len() as u64
        + overrides
            .iter()
            .filter(|entry| entry.offset.is_some())
            .count() as u64;
    let mut positioned: Vec<_> = overrides
        .into_iter()
        .filter_map(|entry| {
            entry.offset.map(|offset| {
                let index = if entry.bottom {
                    total.saturating_sub(1).saturating_sub(offset)
                } else {
                    offset
                };
                (index, entry)
            })
        })
        .collect();
    positioned.sort_by_key(|(index, _)| *index);
    for (index, entry) in positioned {
        let at = index.min(result.len() as u64) as usize;
        result.insert(at, entry);
    }
    result.retain(|entry| !entry.disabled);
    doc["rules"] = json!(result.iter().map(|entry| &entry.value).collect::<Vec<_>>());
    Ok(result.into_iter().map(|entry| entry.id).collect())
}
