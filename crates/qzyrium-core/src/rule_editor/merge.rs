use super::parser::{
    canonical_rule_string, convert_visual_rule_to_string, parse_rule_string_with_id,
};
use super::types::VisualRuleItem;
use super::validator::validate_visual_rule;
use crate::models::CustomRuleItem;
use std::collections::{HashMap, HashSet};

fn build_base_visual_rules<'a>(
    raw_rules: impl IntoIterator<Item = &'a str>,
    mut make_id: impl FnMut(usize) -> String,
) -> Vec<VisualRuleItem> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut out = Vec::new();
    for (idx, raw) in raw_rules.into_iter().enumerate() {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let occ = *counts.get(trimmed).unwrap_or(&0);
        counts.insert(trimmed.to_string(), occ + 1);
        let mut item = parse_rule_string_with_id(trimmed, false, make_id(idx));
        item.source_rule = Some(trimmed.to_string());
        item.source_occurrence = Some(occ);
        out.push(item);
    }
    out
}

/// Build base VisualRuleItems from an already-parsed profile JSON document.
pub(crate) fn parse_base_rules_from_doc(doc: &serde_json::Value) -> Vec<VisualRuleItem> {
    let Some(arr) = doc.get("rules").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    build_base_visual_rules(arr.iter().filter_map(|e| e.as_str()), |_| {
        uuid::Uuid::new_v4().to_string()
    })
}

/// Build base VisualRuleItems from raw profile YAML rules list (tracking sourceRule + occurrence).
pub fn parse_base_rules_from_yaml(profile_yaml: &str) -> Vec<VisualRuleItem> {
    let Ok(doc) = crate::config_builder::parse_yaml_to_json(profile_yaml) else {
        return Vec::new();
    };
    parse_base_rules_from_doc(&doc)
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
        .map(VisualRuleItem::from_custom)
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
            merged.is_deleted = ov.is_deleted;
            merged.enabled = ov.enabled;
            merged.validation_error = ov.validation_error.clone();
            if ov.offset.is_some() {
                merged.is_moved = true;
                inserts.push(merged);
            } else {
                merged.is_moved = false;
                base.push(merged);
            }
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

    let mut merged = Vec::with_capacity(total);
    let mut base_iter = result.into_iter();
    for (idx, _, item) in indexed {
        while merged.len() < idx {
            match base_iter.next() {
                Some(b) => merged.push(b),
                None => break,
            }
        }
        merged.push(item);
    }
    merged.extend(base_iter);
    merged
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
    let base_visual =
        build_base_visual_rules(base_rules.iter().map(String::as_str), |idx| idx.to_string());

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

fn visual_rule_seq_eq(a: &[VisualRuleItem], b: &[VisualRuleItem]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b.iter()).all(|(x, y)| {
            x.rule_type == y.rule_type
                && x.payload == y.payload
                && x.proxy == y.proxy
                && x.additional_params == y.additional_params
                && x.is_deleted == y.is_deleted
                && x.enabled == y.enabled
                && x.validation_error == y.validation_error
        })
}

/// Clear redundant `is_moved` flags on untouched base rules whose effective visual order
/// is already preserved without emitting a `CustomRuleItem` override (e.g. after moving a
/// base rule away and moving it back to its original position).
pub fn normalize_moved_flags(rule_items: &mut [VisualRuleItem], base_rules: &[VisualRuleItem]) {
    let candidates: Vec<usize> = rule_items
        .iter()
        .enumerate()
        .filter_map(|(idx, r)| {
            let src = r.source_rule.as_deref()?;
            if r.is_moved
                && !r.is_deleted
                && r.enabled
                && r.validation_error.is_none()
                && canonical_rule_string(src) == convert_visual_rule_to_string(r)
            {
                Some(idx)
            } else {
                None
            }
        })
        .collect();

    if candidates.is_empty() {
        return;
    }

    // Fast path: clear all candidates in a single merge pass when none affect visual ordering.
    // Skip when there is only 1 candidate to avoid running the same merge twice on non-redundant moves.
    if candidates.len() > 1 {
        for &idx in &candidates {
            rule_items[idx].is_moved = false;
        }
        let batch_merged = merge_rule_overrides(base_rules, &to_custom_rules(rule_items));
        if visual_rule_seq_eq(&batch_merged, rule_items) {
            return;
        }
        for &idx in &candidates {
            rule_items[idx].is_moved = true;
        }
    }
    for idx in candidates {
        rule_items[idx].is_moved = false;
        let merged = merge_rule_overrides(base_rules, &to_custom_rules(rule_items));
        if !visual_rule_seq_eq(&merged, rule_items) {
            rule_items[idx].is_moved = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_YAML: &str = "\
rules:
  - DOMAIN-SUFFIX,google.com,DIRECT
  - RULE-SET,private,DIRECT,no-resolve
  - MATCH,PROXY
";

    fn rendered_seq(items: &[VisualRuleItem]) -> Vec<String> {
        items.iter().map(convert_visual_rule_to_string).collect()
    }

    #[test]
    fn normalize_moved_flags_clears_reverted_base_rule_move() {
        let base = parse_base_rules_from_yaml(SAMPLE_YAML);
        let mut rules = base.clone();

        // Move base rule #0 down then back up.
        rules.swap(0, 1);
        rules[1].is_moved = true;
        rules.swap(0, 1);
        rules[0].is_moved = true;

        assert!(
            !to_custom_rules(&rules).is_empty(),
            "stale is_moved should emit an override before normalization"
        );

        normalize_moved_flags(&mut rules, &base);

        assert!(!rules[0].is_moved);
        assert!(to_custom_rules(&rules).is_empty());
    }

    #[test]
    fn normalize_moved_flags_reverted_move_plus_other_edit_emits_only_edited_rule() {
        let base = parse_base_rules_from_yaml(SAMPLE_YAML);
        let mut rules = base.clone();

        // Move base rule #0 down then back up, leaving stale is_moved = true.
        rules.swap(0, 1);
        rules[1].is_moved = true;
        rules.swap(0, 1);
        rules[0].is_moved = true;

        // Edit base rule #2 (MATCH,PROXY -> MATCH,DIRECT).
        rules[2].proxy = "DIRECT".to_string();

        normalize_moved_flags(&mut rules, &base);

        assert!(!rules[0].is_moved);
        let overrides = to_custom_rules(&rules);
        assert_eq!(overrides.len(), 1);
        assert_eq!(overrides[0].source_rule.as_deref(), Some("MATCH,PROXY"));
        assert_eq!(
            overrides[0].replacement_rule.as_deref(),
            Some("MATCH,DIRECT")
        );

        let merged = merge_rule_overrides(&base, &overrides);
        assert_eq!(rendered_seq(&merged), rendered_seq(&rules));
    }

    #[test]
    fn normalize_moved_flags_preserves_move_above_top_custom_rule() {
        let base = parse_base_rules_from_yaml(SAMPLE_YAML);
        let top_custom = CustomRuleItem {
            id: "custom-top".to_string(),
            rule_type: "DOMAIN".to_string(),
            payload: "custom.example".to_string(),
            proxy: "PROXY".to_string(),
            additional_params: Vec::new(),
            position: Some("top".to_string()),
            offset: Some(0),
            source_rule: None,
            source_occurrence: None,
            replacement_rule: None,
            is_deleted: false,
            enabled: true,
            validation_error: None,
        };

        let mut rules = merge_rule_overrides(&base, &[top_custom]);
        // Initial order: [custom.example, google.com, private, MATCH]
        assert_eq!(
            rendered_seq(&rules),
            vec![
                "DOMAIN,custom.example,PROXY",
                "DOMAIN-SUFFIX,google.com,DIRECT",
                "RULE-SET,private,DIRECT,no-resolve",
                "MATCH,PROXY",
            ]
        );

        // Move base rule `RULE-SET,private,DIRECT,no-resolve` (index 2) above the custom rule at top.
        let mut moved = rules.remove(2);
        moved.is_moved = true;
        rules.insert(0, moved);

        normalize_moved_flags(&mut rules, &base);

        assert!(
            rules[0].is_moved,
            "clearing is_moved would drop the base rule below the top custom rule"
        );
        let overrides = to_custom_rules(&rules);
        let merged = merge_rule_overrides(&base, &overrides);
        assert_eq!(
            rendered_seq(&merged),
            vec![
                "RULE-SET,private,DIRECT,no-resolve",
                "DOMAIN,custom.example,PROXY",
                "DOMAIN-SUFFIX,google.com,DIRECT",
                "MATCH,PROXY",
            ]
        );
    }

    #[test]
    fn normalize_moved_flags_preserves_order_when_first_base_rule_above_custom() {
        let base = parse_base_rules_from_yaml(SAMPLE_YAML);
        let top_custom = CustomRuleItem {
            id: "custom-top".to_string(),
            rule_type: "DOMAIN".to_string(),
            payload: "custom.example".to_string(),
            proxy: "PROXY".to_string(),
            additional_params: Vec::new(),
            position: Some("top".to_string()),
            offset: Some(0),
            source_rule: None,
            source_occurrence: None,
            replacement_rule: None,
            is_deleted: false,
            enabled: true,
            validation_error: None,
        };

        let mut rules = merge_rule_overrides(&base, &[top_custom]);
        // Move base rule #0 (`google.com`, index 1) above the custom rule at top (index 0).
        rules.swap(0, 1);
        rules[0].is_moved = true;

        normalize_moved_flags(&mut rules, &base);

        // Order must remain exact after round-trip through to_custom_rules + merge_rule_overrides.
        let overrides = to_custom_rules(&rules);
        let merged = merge_rule_overrides(&base, &overrides);
        assert_eq!(
            rendered_seq(&merged),
            vec![
                "DOMAIN-SUFFIX,google.com,DIRECT",
                "DOMAIN,custom.example,PROXY",
                "RULE-SET,private,DIRECT,no-resolve",
                "MATCH,PROXY",
            ]
        );
    }

    #[test]
    fn normalize_moved_flags_minimizes_double_flagged_swap() {
        let base = parse_base_rules_from_yaml(SAMPLE_YAML);
        let mut rules = base.clone();

        // Swap #0 and #1 with both marked moved.
        rules.swap(0, 1);
        rules[0].is_moved = true;
        rules[1].is_moved = true;

        normalize_moved_flags(&mut rules, &base);

        let overrides = to_custom_rules(&rules);
        assert_eq!(
            overrides.len(),
            1,
            "only one override is needed for a single swap"
        );
        let merged = merge_rule_overrides(&base, &overrides);
        assert_eq!(rendered_seq(&merged), rendered_seq(&rules));
    }

    #[test]
    fn in_place_source_rule_override_without_offset_preserves_order() {
        let base = parse_base_rules_from_yaml(SAMPLE_YAML);
        let match_override = CustomRuleItem {
            id: "ov-match".to_string(),
            rule_type: "MATCH".to_string(),
            payload: String::new(),
            proxy: "DIRECT".to_string(),
            additional_params: Vec::new(),
            position: Some("top".to_string()),
            offset: None,
            source_rule: Some("MATCH,PROXY".to_string()),
            source_occurrence: Some(0),
            replacement_rule: Some("MATCH,DIRECT".to_string()),
            is_deleted: false,
            enabled: true,
            validation_error: None,
        };

        let merged = merge_rule_overrides(&base, &[match_override]);
        assert_eq!(
            rendered_seq(&merged),
            vec![
                "DOMAIN-SUFFIX,google.com,DIRECT",
                "RULE-SET,private,DIRECT,no-resolve",
                "MATCH,DIRECT",
            ]
        );
        assert!(!merged[2].is_moved);
    }

    #[test]
    fn linear_merge_handles_large_positioned_and_bottom_and_oob_offsets() {
        let mut base = Vec::with_capacity(10_000);
        for i in 0..10_000 {
            let mut item = parse_rule_string_with_id(
                &format!("DOMAIN,b{i}.example,DIRECT"),
                false,
                format!("b{i}"),
            );
            item.source_rule = Some(format!("DOMAIN,b{i}.example,DIRECT"));
            item.source_occurrence = Some(0);
            base.push(item);
        }
        let mut overrides = Vec::with_capacity(1_002);
        for i in 0..1_000 {
            overrides.push(CustomRuleItem {
                id: format!("t{i}"),
                rule_type: "DOMAIN".into(),
                payload: format!("t{i}.example"),
                proxy: "PROXY".into(),
                additional_params: Vec::new(),
                position: Some("top".into()),
                offset: Some(i),
                source_rule: None,
                source_occurrence: None,
                replacement_rule: None,
                is_deleted: false,
                enabled: true,
                validation_error: None,
            });
        }
        // Bottom offset 0 and out-of-bounds top offset
        overrides.push(CustomRuleItem {
            id: "bot0".into(),
            rule_type: "DOMAIN".into(),
            payload: "bot.example".into(),
            proxy: "REJECT".into(),
            additional_params: Vec::new(),
            position: Some("bottom".into()),
            offset: Some(0),
            source_rule: None,
            source_occurrence: None,
            replacement_rule: None,
            is_deleted: false,
            enabled: true,
            validation_error: None,
        });
        overrides.push(CustomRuleItem {
            id: "oob".into(),
            rule_type: "DOMAIN".into(),
            payload: "oob.example".into(),
            proxy: "DIRECT".into(),
            additional_params: Vec::new(),
            position: Some("top".into()),
            offset: Some(999_999),
            source_rule: None,
            source_occurrence: None,
            replacement_rule: None,
            is_deleted: false,
            enabled: true,
            validation_error: None,
        });

        let merged = merge_rule_overrides(&base, &overrides);
        assert_eq!(merged.len(), 11_002);
        assert_eq!(merged[0].id, "t0");
        assert_eq!(merged[999].id, "t999");
        assert_eq!(merged[1000].id, "b0");
        assert_eq!(merged[11_000].id, "bot0");
        assert_eq!(merged[11_001].id, "oob");
    }
}
