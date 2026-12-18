use super::parser::{canonical_rule_string, convert_visual_rule_to_string, parse_rule_string};
use super::types::{VisualRuleItem, BUILTIN_PROXY_TARGETS};
use super::validator::validate_visual_rule;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// Serialize visual rules to editable YAML (`rules:` array, plus optional `disabled:` list).
/// Quarantined rules (`validation_error.is_some()`) are emitted into `disabled:` as metadata
/// objects so their `enabled` state and error details survive YAML round-trips cleanly.
pub fn serialize_rules_to_yaml(rules: &[VisualRuleItem]) -> String {
    let active: Vec<String> = rules
        .iter()
        .filter(|r| !r.is_deleted && r.enabled && r.validation_error.is_none())
        .map(convert_visual_rule_to_string)
        .collect();
    let disabled: Vec<Value> = rules
        .iter()
        .filter(|r| !r.is_deleted && (!r.enabled || r.validation_error.is_some()))
        .map(|r| {
            let rule_str = convert_visual_rule_to_string(r);
            if let Some(ref err) = r.validation_error {
                serde_json::json!({
                    "rule": rule_str,
                    "enabled": r.enabled,
                    "validationError": err,
                })
            } else {
                Value::String(rule_str)
            }
        })
        .collect();
    if disabled.is_empty() {
        serde_yaml::to_string(&serde_json::json!({ "rules": active })).unwrap_or_default()
    } else {
        serde_yaml::to_string(&serde_json::json!({ "rules": active, "disabled": disabled }))
            .unwrap_or_default()
    }
}

/// Compute indices (into `seq`) that form a Longest Increasing Subsequence.
fn lis_positions(seq: &[usize]) -> HashSet<usize> {
    if seq.is_empty() {
        return HashSet::new();
    }
    let n = seq.len();
    let mut tails: Vec<usize> = Vec::new();
    let mut tail_idx: Vec<usize> = Vec::new();
    let mut prev: Vec<Option<usize>> = vec![None; n];

    for (i, &val) in seq.iter().enumerate() {
        let pos = tails.partition_point(|&x| x < val);
        if pos > 0 {
            prev[i] = Some(tail_idx[pos - 1]);
        }
        if pos == tails.len() {
            tails.push(val);
            tail_idx.push(i);
        } else {
            tails[pos] = val;
            tail_idx[pos] = i;
        }
    }

    let mut keep = HashSet::new();
    let mut cur = tail_idx.last().copied();
    while let Some(idx) = cur {
        keep.insert(idx);
        cur = prev[idx];
    }
    keep
}

#[derive(Debug, Clone)]
struct ParsedYamlRuleEntry {
    rule: String,
    enabled: Option<bool>,
    validation_error: Option<String>,
}

fn read_yaml_rule_entries(
    arr: &[Value],
    field_name: &str,
) -> Result<Vec<ParsedYamlRuleEntry>, String> {
    let mut out = Vec::with_capacity(arr.len());
    for entry in arr {
        match entry {
            Value::String(s) => {
                let trimmed = s.trim();
                if !trimmed.is_empty() {
                    out.push(ParsedYamlRuleEntry {
                        rule: trimmed.to_string(),
                        enabled: None,
                        validation_error: None,
                    });
                }
            }
            Value::Object(map) => {
                let Some(rule_str) = map.get("rule").and_then(|v| v.as_str()).map(str::trim) else {
                    return Err(format!(
                        "Invalid YAML: '{}' object entries must contain a string 'rule' field",
                        field_name
                    ));
                };
                if rule_str.is_empty() {
                    continue;
                }
                let enabled = map.get("enabled").and_then(|v| v.as_bool());
                let validation_error = map
                    .get("validationError")
                    .or_else(|| map.get("validation_error"))
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from);
                out.push(ParsedYamlRuleEntry {
                    rule: rule_str.to_string(),
                    enabled,
                    validation_error,
                });
            }
            _ => {
                return Err(format!(
                    "Invalid YAML: '{}' entries must be strings or rule objects",
                    field_name
                ));
            }
        }
    }
    Ok(out)
}

/// Parse edited YAML text back into visual rules while matching against original base rules.
/// Accepts flat `rules:` (with optional `disabled:`) / sequence as well as classic override
/// format (`prepend`/`append`/`delete`/`disabled`), supporting both plain rule strings and
/// `{ rule, enabled, validationError }` metadata objects.
pub fn parse_yaml_to_visual_rules(
    yaml_text: &str,
    base_rules: &[VisualRuleItem],
) -> Result<Vec<VisualRuleItem>, String> {
    let doc: Value = crate::config_builder::parse_yaml_to_json(yaml_text)
        .map_err(|e| format!("Invalid YAML: {}", e))?;

    if doc.get("rules").is_none()
        && !doc.is_array()
        && (doc.get("prepend").is_some()
            || doc.get("append").is_some()
            || doc.get("delete").is_some()
            || doc.get("disabled").is_some())
    {
        let read_entries = |key: &str| -> Result<Vec<ParsedYamlRuleEntry>, String> {
            match doc.get(key) {
                None | Some(Value::Null) => Ok(Vec::new()),
                Some(Value::Array(arr)) => read_yaml_rule_entries(arr, key),
                Some(_) => Err(format!("Invalid YAML: '{}' must be a sequence", key)),
            }
        };
        let prepend = read_entries("prepend")?;
        let append = read_entries("append")?;
        let deleted: HashSet<String> = read_entries("delete")?
            .into_iter()
            .map(|e| canonical_rule_string(&e.rule))
            .collect();
        let disabled_entries = read_entries("disabled")?;
        let mut disabled_map: HashMap<String, ParsedYamlRuleEntry> = HashMap::new();
        for e in &disabled_entries {
            disabled_map.insert(canonical_rule_string(&e.rule), e.clone());
        }

        let mut out: Vec<VisualRuleItem> = Vec::new();
        let mut consumed_disabled: HashSet<String> = HashSet::new();
        for entry in prepend {
            let canon = canonical_rule_string(&entry.rule);
            let mut item = parse_rule_string(&entry.rule, true);
            item.position = Some("top".to_string());
            if let Some(dis) = disabled_map.get(&canon) {
                consumed_disabled.insert(canon);
                item.enabled = dis.enabled.unwrap_or(dis.validation_error.is_some());
                item.validation_error = dis
                    .validation_error
                    .clone()
                    .or_else(|| validate_visual_rule(&item).err());
            } else {
                if let Some(en) = entry.enabled {
                    item.enabled = en;
                }
                item.validation_error = entry
                    .validation_error
                    .or_else(|| validate_visual_rule(&item).err());
            }
            out.push(item);
        }
        let mut match_tail = Vec::new();
        for b in base_rules {
            let mut item = b.clone();
            let canon = item
                .source_rule
                .as_deref()
                .map(canonical_rule_string)
                .unwrap_or_else(|| convert_visual_rule_to_string(&item));
            if deleted.contains(&canon) {
                item.is_deleted = true;
            }
            if let Some(dis) = disabled_map.get(&canon) {
                consumed_disabled.insert(canon);
                item.enabled = dis.enabled.unwrap_or(dis.validation_error.is_some());
                item.validation_error = dis.validation_error.clone();
            }
            if item.rule_type.eq_ignore_ascii_case("MATCH") {
                match_tail.push(item);
            } else {
                out.push(item);
            }
        }
        for entry in append {
            let canon = canonical_rule_string(&entry.rule);
            let mut item = parse_rule_string(&entry.rule, true);
            item.position = Some("bottom".to_string());
            if let Some(dis) = disabled_map.get(&canon) {
                consumed_disabled.insert(canon);
                item.enabled = dis.enabled.unwrap_or(dis.validation_error.is_some());
                item.validation_error = dis
                    .validation_error
                    .clone()
                    .or_else(|| validate_visual_rule(&item).err());
            } else {
                if let Some(en) = entry.enabled {
                    item.enabled = en;
                }
                item.validation_error = entry
                    .validation_error
                    .or_else(|| validate_visual_rule(&item).err());
            }
            out.push(item);
        }
        for entry in disabled_entries {
            let canon = canonical_rule_string(&entry.rule);
            if consumed_disabled.contains(&canon) {
                continue;
            }
            let mut item = parse_rule_string(&entry.rule, true);
            item.position = Some("top".to_string());
            item.enabled = entry.enabled.unwrap_or(entry.validation_error.is_some());
            item.validation_error = entry
                .validation_error
                .or_else(|| validate_visual_rule(&item).err());
            out.push(item);
        }
        out.extend(match_tail);
        return Ok(out);
    }

    let entries: Vec<ParsedYamlRuleEntry> = if let Some(val) = doc.get("rules") {
        if val.is_null() {
            Vec::new()
        } else if let Some(arr) = val.as_array() {
            read_yaml_rule_entries(arr, "rules")?
        } else {
            return Err("YAML must contain a 'rules:' sequence".to_string());
        }
    } else if let Some(arr) = doc.as_array() {
        read_yaml_rule_entries(arr, "rules")?
    } else {
        return Err("YAML must contain a 'rules:' sequence".to_string());
    };

    let disabled_entries: Vec<ParsedYamlRuleEntry> = match doc.get("disabled") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(arr)) => read_yaml_rule_entries(arr, "disabled")?,
        Some(_) => return Err("Invalid YAML: 'disabled' must be a sequence".to_string()),
    };

    // Match base rules by canonical rule string so whitespace/casing differences don't orphan them.
    let mut base_lookup: HashMap<String, Vec<(usize, &VisualRuleItem)>> = HashMap::new();
    for (orig_idx, b) in base_rules.iter().enumerate() {
        if let Some(ref src) = b.source_rule {
            base_lookup
                .entry(canonical_rule_string(src))
                .or_default()
                .push((orig_idx, b));
        }
    }

    let mut matched_ids = HashSet::new();
    let mut out = Vec::with_capacity(entries.len() + disabled_entries.len());
    // Track (out_index, base_orig_index) for matched base rules to detect YAML reordering via LIS.
    let mut matched_order: Vec<(usize, usize)> = Vec::new();

    for entry in entries {
        let canon = canonical_rule_string(&entry.rule);
        if let Some(list) = base_lookup.get_mut(&canon) {
            if !list.is_empty() {
                let (base_idx, base_item) = list.remove(0);
                let mut matched = base_item.clone();
                matched.is_deleted = false;
                matched.enabled = entry.enabled.unwrap_or(true);
                matched.is_moved = false;
                matched.validation_error = entry.validation_error;
                matched_ids.insert((matched.source_rule.clone(), matched.source_occurrence));
                matched_order.push((out.len(), base_idx));
                out.push(matched);
                continue;
            }
        }
        let mut custom = parse_rule_string(&entry.rule, true);
        custom.position = Some("top".to_string());
        custom.enabled = entry.enabled.unwrap_or(true);
        custom.validation_error = entry
            .validation_error
            .or_else(|| validate_visual_rule(&custom).err());
        out.push(custom);
    }

    // Mark base rules whose relative order changed in YAML as `is_moved = true` so `to_custom_rules` preserves it.
    let base_seq: Vec<usize> = matched_order.iter().map(|(_, bi)| *bi).collect();
    let lis = lis_positions(&base_seq);
    for (seq_pos, (out_idx, _)) in matched_order.iter().enumerate() {
        if !lis.contains(&seq_pos) {
            out[*out_idx].is_moved = true;
        }
    }

    // Restore disabled & quarantined rules without converting them into deleted rules.
    for entry in disabled_entries {
        let canon = canonical_rule_string(&entry.rule);
        let restored_enabled = entry
            .enabled
            .unwrap_or_else(|| entry.validation_error.is_some());
        if let Some(list) = base_lookup.get_mut(&canon) {
            if !list.is_empty() {
                let (_, base_item) = list.remove(0);
                let mut matched = base_item.clone();
                matched.is_deleted = false;
                matched.enabled = restored_enabled;
                matched.validation_error = entry.validation_error;
                matched_ids.insert((matched.source_rule.clone(), matched.source_occurrence));
                out.push(matched);
                continue;
            }
        }
        let mut custom = parse_rule_string(&entry.rule, true);
        custom.position = Some("top".to_string());
        custom.enabled = restored_enabled;
        custom.validation_error = entry
            .validation_error
            .or_else(|| validate_visual_rule(&custom).err());
        out.push(custom);
    }

    // Preserve deleted base rules as soft-deleted so they aren't lost silently on next subscription update
    for b in base_rules {
        let key = (b.source_rule.clone(), b.source_occurrence);
        if !matched_ids.contains(&key) {
            let mut deleted = b.clone();
            deleted.is_deleted = true;
            out.push(deleted);
        }
    }

    Ok(out)
}

/// Collect available proxy target names from profile YAML (`proxy-groups` + `proxies` + `sub-rules` + builtins).
pub fn collect_proxy_groups_from_yaml(profile_yaml: &str) -> Vec<String> {
    let mut groups: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    if let Ok(doc) = crate::config_builder::parse_yaml_to_json(profile_yaml) {
        for key in ["proxy-groups", "proxies"] {
            if let Some(arr) = doc.get(key).and_then(|v| v.as_array()) {
                for item in arr {
                    if let Some(name) = item.get("name").and_then(|v| v.as_str()) {
                        if !name.is_empty() && seen.insert(name.to_string()) {
                            groups.push(name.to_string());
                        }
                    }
                }
            }
        }
        if let Some(sub_rules) = doc.get("sub-rules").and_then(|v| v.as_object()) {
            for name in sub_rules.keys() {
                if !name.is_empty() && seen.insert(name.clone()) {
                    groups.push(name.clone());
                }
            }
        }
    }

    for builtin in BUILTIN_PROXY_TARGETS {
        if seen.insert((*builtin).to_string()) {
            groups.push((*builtin).to_string());
        }
    }
    groups
}
