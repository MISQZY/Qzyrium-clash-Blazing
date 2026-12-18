use super::parser::{
    canonical_rule_string, convert_visual_rule_to_string, parse_rule_string,
    parse_rule_string_with_id,
};
use super::types::VisualRuleItem;
use super::validator::validate_visual_rule;
use crate::models::CustomRuleItem;
use std::collections::{HashMap, HashSet};

/// Build base VisualRuleItems from raw profile YAML rules list (tracking sourceRule + occurrence).
pub fn parse_base_rules_from_yaml(profile_yaml: &str) -> Vec<VisualRuleItem> {
    let Ok(doc) = crate::config_builder::parse_yaml_to_json(profile_yaml) else {
        return Vec::new();
    };
    let Some(arr) = doc.get("rules").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut out = Vec::with_capacity(arr.len());
    for entry in arr {
        let Some(raw) = entry.as_str() else { continue };
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let occ = *counts.get(trimmed).unwrap_or(&0);
        counts.insert(trimmed.to_string(), occ + 1);
        let mut item = parse_rule_string(trimmed, false);
        item.source_rule = Some(trimmed.to_string());
        item.source_occurrence = Some(occ);
        out.push(item);
    }
    out
}

/// Merge base profile rules with non-destructive CustomRuleItem overrides.
pub fn merge_rule_overrides(
    base_rules: &[VisualRuleItem],
    overrides: &[CustomRuleItem],
) -> Vec<VisualRuleItem> {
    let mut source_map: HashMap<(&str, usize), &CustomRuleItem> = HashMap::new();
    let mut deleted_keys: HashMap<(&str, &str), HashSet<&str>> = HashMap::new();

    for ov in overrides {
        if let Some(ref src) = ov.source_rule {
            source_map.insert((src.as_str(), ov.source_occurrence.unwrap_or(0)), ov);
        } else if ov.is_deleted && ov.enabled {
            deleted_keys
                .entry((ov.rule_type.as_str(), ov.payload.as_str()))
                .or_default()
                .insert(ov.proxy.as_str());
        }
    }

    let mut base: Vec<VisualRuleItem> = Vec::with_capacity(base_rules.len());
    let mut inserts: Vec<VisualRuleItem> = overrides
        .iter()
        .filter(|ov| ov.source_rule.is_none() && !ov.is_deleted)
        .map(|ov| VisualRuleItem {
            id: ov.id.clone(),
            rule_type: ov.rule_type.clone(),
            payload: ov.payload.clone(),
            proxy: ov.proxy.clone(),
            additional_params: ov.additional_params.clone(),
            position: ov.position.clone().or_else(|| Some("top".to_string())),
            is_custom: true,
            is_deleted: false,
            offset: ov.offset,
            source_rule: None,
            source_occurrence: None,
            is_moved: false,
            enabled: ov.enabled,
            validation_error: ov.validation_error.clone(),
        })
        .collect();

    for rule in base_rules {
        let key = (
            rule.source_rule.as_deref().unwrap_or(""),
            rule.source_occurrence.unwrap_or(0),
        );
        if let Some(ov) = source_map.get(&key) {
            let mut merged = if let Some(ref repl) = ov.replacement_rule {
                parse_rule_string_with_id(repl, false, ov.id.clone())
            } else {
                let mut m = rule.clone();
                m.id = ov.id.clone();
                m.rule_type = ov.rule_type.clone();
                m.payload = ov.payload.clone();
                m.proxy = ov.proxy.clone();
                m.additional_params = ov.additional_params.clone();
                m
            };
            merged.source_rule = rule.source_rule.clone();
            merged.source_occurrence = rule.source_occurrence;
            merged.position = ov.position.clone().or_else(|| Some("top".to_string()));
            merged.offset = ov.offset;
            merged.is_custom = false;
            merged.is_moved = true;
            merged.is_deleted = ov.is_deleted;
            merged.enabled = ov.enabled;
            merged.validation_error = ov.validation_error.clone();
            inserts.push(merged);
        } else {
            let mut cloned = rule.clone();
            cloned.offset = None;
            cloned.is_moved = false;
            if let Some(proxies) =
                deleted_keys.get(&(rule.rule_type.as_str(), rule.payload.as_str()))
            {
                cloned.is_deleted = proxies.contains("") || proxies.contains(rule.proxy.as_str());
            }
            base.push(cloned);
        }
    }

    let match_idx = base
        .iter()
        .rposition(|r| r.rule_type.eq_ignore_ascii_case("MATCH"))
        .unwrap_or(base.len());

    insert_rule_overrides(base, inserts, match_idx)
}

fn insert_rule_overrides(
    mut base: Vec<VisualRuleItem>,
    inserts: Vec<VisualRuleItem>,
    default_bottom: usize,
) -> Vec<VisualRuleItem> {
    let mut positioned: Vec<VisualRuleItem> = Vec::new();
    let mut top_defaults: Vec<VisualRuleItem> = Vec::new();
    let mut bottom_defaults: Vec<VisualRuleItem> = Vec::new();

    for item in inserts {
        if item.offset.is_some() {
            positioned.push(item);
        } else if item.position.as_deref() == Some("bottom") {
            bottom_defaults.push(item);
        } else {
            top_defaults.push(item);
        }
    }

    let mut result = Vec::with_capacity(
        base.len() + top_defaults.len() + bottom_defaults.len() + positioned.len(),
    );
    result.extend(top_defaults);

    let split_at = default_bottom.min(base.len());
    let tail = base.split_off(split_at);
    result.extend(base);
    result.extend(bottom_defaults);
    result.extend(tail);

    let total = result.len() + positioned.len();
    let mut indexed: Vec<(usize, usize, VisualRuleItem)> = positioned
        .into_iter()
        .enumerate()
        .map(|(seq, item)| {
            let off = item.offset.unwrap_or(0);
            let idx = if item.position.as_deref() == Some("bottom") {
                total.saturating_sub(1).saturating_sub(off)
            } else {
                off
            };
            (idx, seq, item)
        })
        .collect();
    indexed.sort_by_key(|(idx, seq, _)| (*idx, *seq));

    for (idx, _, item) in indexed {
        let pos = idx.min(result.len());
        result.insert(pos, item);
    }
    result
}

/// Convert visual list back into minimal non-destructive `CustomRuleItem` overrides.
pub fn to_custom_rules(rule_items: &[VisualRuleItem]) -> Vec<CustomRuleItem> {
    let len = rule_items.len();
    let mut out = Vec::new();
    for (index, rule) in rule_items.iter().enumerate() {
        let rendered = convert_visual_rule_to_string(rule);
        let replacement_rule = match &rule.source_rule {
            Some(src) if canonical_rule_string(src) != rendered => Some(rendered),
            _ => None,
        };
        if rule.source_rule.is_some()
            && !rule.is_moved
            && !rule.is_deleted
            && replacement_rule.is_none()
            && rule.enabled
            && rule.validation_error.is_none()
        {
            continue;
        }
        if rule.source_rule.is_none() && !rule.is_custom && !rule.is_deleted {
            continue;
        }
        let position = if rule.source_rule.is_some() {
            "top".to_string()
        } else {
            rule.position.clone().unwrap_or_else(|| "top".to_string())
        };
        let offset = if position == "bottom" {
            len.saturating_sub(1).saturating_sub(index)
        } else {
            index
        };
        out.push(CustomRuleItem {
            id: rule.id.clone(),
            rule_type: rule.rule_type.clone(),
            payload: rule.payload.clone(),
            proxy: rule.proxy.clone(),
            additional_params: rule.additional_params.clone(),
            position: Some(position),
            offset: Some(offset),
            source_rule: rule.source_rule.clone(),
            source_occurrence: rule.source_occurrence,
            replacement_rule,
            is_deleted: rule.is_deleted,
            enabled: rule.enabled,
            validation_error: rule.validation_error.clone(),
        });
    }
    out
}

/// Resolve final Mihomo `rules:` string array from base YAML rules + custom overrides,
/// returning both the emitted rule strings and a parallel `Vec<Option<String>>` mapping each
/// effective rule index back to its `CustomRuleItem.id` (`None` for untouched base rules).
pub fn resolve_effective_rules_with_ids(
    base_rules: &[String],
    overrides: &[CustomRuleItem],
) -> (Vec<String>, Vec<Option<String>>) {
    if overrides.is_empty() {
        return (base_rules.to_vec(), vec![None; base_rules.len()]);
    }
    let mut counts: HashMap<&str, usize> = HashMap::with_capacity(base_rules.len());
    let base_visual: Vec<VisualRuleItem> = base_rules
        .iter()
        .enumerate()
        .filter_map(|(idx, raw)| {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return None;
            }
            let occ = *counts.get(trimmed).unwrap_or(&0);
            counts.insert(trimmed, occ + 1);
            let mut item = parse_rule_string_with_id(trimmed, false, idx.to_string());
            item.source_rule = Some(trimmed.to_string());
            item.source_occurrence = Some(occ);
            Some(item)
        })
        .collect();

    let merged = merge_rule_overrides(&base_visual, overrides);
    let mut rules_out = Vec::with_capacity(merged.len());
    let mut ids_out = Vec::with_capacity(merged.len());

    for mut r in merged {
        if r.is_deleted || !r.enabled || r.validation_error.is_some() {
            continue;
        }
        let rendered = convert_visual_rule_to_string(&r);
        let is_replaced_base = r
            .source_rule
            .as_deref()
            .is_some_and(|src| canonical_rule_string(src) != rendered);
        if r.is_custom || is_replaced_base {
            if validate_visual_rule(&r).is_err() {
                continue;
            }
            rules_out.push(rendered);
            ids_out.push(Some(r.id));
        } else {
            rules_out.push(r.source_rule.take().unwrap_or(rendered));
            ids_out.push(None);
        }
    }

    (rules_out, ids_out)
}

/// Resolve final Mihomo `rules:` string array from base YAML rules + custom overrides.
pub fn resolve_effective_rules(base_rules: &[String], overrides: &[CustomRuleItem]) -> Vec<String> {
    resolve_effective_rules_with_ids(base_rules, overrides).0
}
