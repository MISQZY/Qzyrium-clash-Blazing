use super::types::VisualRuleItem;
use crate::models::CustomRuleItem;

/// Split rule string by top-level commas (ignoring commas inside parentheses).
pub fn split_rule_fields(input: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut depth: i32 = 0;

    for ch in input.chars() {
        match ch {
            '(' => {
                depth += 1;
                current.push(ch);
            }
            ')' => {
                if depth > 0 {
                    depth -= 1;
                }
                current.push(ch);
            }
            ',' if depth == 0 => {
                parts.push(current.trim().to_string());
                current.clear();
            }
            _ => current.push(ch),
        }
    }
    if !current.is_empty() || input.ends_with(',') {
        parts.push(current.trim().to_string());
    }
    parts
}

pub fn is_fully_wrapped_by_parens(value: &str) -> bool {
    let s = value.trim();
    if !s.starts_with('(') || !s.ends_with(')') {
        return false;
    }
    let mut depth = 0i32;
    let chars: Vec<char> = s.chars().collect();
    for (i, ch) in chars.iter().enumerate() {
        if *ch == '(' {
            depth += 1;
        } else if *ch == ')' {
            depth -= 1;
        }
        if depth < 0 {
            return false;
        }
        if depth == 0 && i < chars.len() - 1 {
            return false;
        }
    }
    depth == 0
}

pub fn unwrap_parens(value: &str) -> String {
    let mut result = value.trim().to_string();
    while is_fully_wrapped_by_parens(&result) {
        result = result[1..result.len() - 1].trim().to_string();
    }
    result
}

pub fn get_logical_rule_clauses(payload: &str) -> Vec<String> {
    let trimmed = payload.trim();
    let normalized = if is_fully_wrapped_by_parens(trimmed) {
        trimmed[1..trimmed.len() - 1].trim()
    } else {
        trimmed
    };
    if normalized.is_empty() {
        return Vec::new();
    }
    split_rule_fields(normalized)
        .into_iter()
        .map(|c| unwrap_parens(&c))
        .filter(|c| !c.is_empty())
        .collect()
}

fn is_paren_payload_rule_type(rule_type: &str) -> bool {
    matches!(
        rule_type.trim().to_ascii_uppercase().as_str(),
        "AND" | "OR" | "NOT" | "SUB-RULE"
    )
}

/// Split a full rule line into fields. Only logical/SUB-RULE types use parenthesized
/// comma-containing payloads; other types (e.g. regexes or file paths with unmatched `(`)
/// split directly on commas so trailing targets are never swallowed.
pub(super) fn split_rule_line(input: &str) -> Vec<String> {
    let first_comma = input.find(',');
    let first_tok = first_comma.map(|i| input[..i].trim()).unwrap_or(input.trim());
    let is_paren_rule = if first_tok.parse::<usize>().is_ok() {
        if let Some(i) = first_comma {
            let rest = &input[i + 1..];
            let second_tok = rest.split(',').next().unwrap_or("").trim();
            is_paren_payload_rule_type(second_tok)
        } else {
            false
        }
    } else {
        is_paren_payload_rule_type(first_tok)
    };
    if is_paren_rule {
        split_rule_fields(input)
    } else {
        input.split(',').map(|s| s.trim().to_string()).collect()
    }
}

pub(super) fn parse_rule_string_with_id(
    rule_str: &str,
    is_custom: bool,
    id: String,
) -> VisualRuleItem {
    let parts = split_rule_line(rule_str);
    let (offset, rule_parts) = if parts.len() >= 3 && !parts[0].is_empty() {
        if let Ok(off) = parts[0].parse::<usize>() {
            (Some(off), &parts[1..])
        } else {
            (None, &parts[..])
        }
    } else {
        (None, &parts[..])
    };

    let raw_type = rule_parts.first().cloned().unwrap_or_default();
    let normalized_type = raw_type.to_ascii_uppercase();
    let payload = rule_parts.get(1).cloned().unwrap_or_default();
    let proxy = rule_parts.get(2).cloned().unwrap_or_default();
    let extra: Vec<String> = if rule_parts.len() > 3 {
        rule_parts[3..]
            .iter()
            .filter(|s| !s.is_empty())
            .cloned()
            .collect()
    } else {
        Vec::new()
    };

    if normalized_type == "MATCH" {
        return VisualRuleItem {
            id,
            rule_type: "MATCH".to_string(),
            payload: String::new(),
            proxy: if !payload.is_empty() {
                payload
            } else if !proxy.is_empty() {
                proxy
            } else {
                "DIRECT".to_string()
            },
            additional_params: Vec::new(),
            position: None,
            is_custom,
            is_deleted: false,
            offset,
            source_rule: None,
            source_occurrence: None,
            is_moved: false,
            enabled: true,
            validation_error: None,
        };
    }

    VisualRuleItem {
        id,
        rule_type: if normalized_type.is_empty() {
            raw_type
        } else {
            normalized_type
        },
        payload,
        proxy: if proxy.is_empty() {
            "DIRECT".to_string()
        } else {
            proxy
        },
        additional_params: extra,
        position: None,
        is_custom,
        is_deleted: false,
        offset,
        source_rule: None,
        source_occurrence: None,
        is_moved: false,
        enabled: true,
        validation_error: None,
    }
}

pub fn parse_rule_string(rule_str: &str, is_custom: bool) -> VisualRuleItem {
    parse_rule_string_with_id(rule_str, is_custom, uuid::Uuid::new_v4().to_string())
}

fn format_rule_fields(
    rule_type: &str,
    payload: &str,
    proxy: &str,
    additional_params: &[String],
) -> String {
    let rt = rule_type.trim();
    let mut parts = vec![rt.to_string()];
    let resolved_proxy = if proxy.trim().is_empty() {
        "DIRECT".to_string()
    } else {
        proxy.trim().to_string()
    };
    if rt.eq_ignore_ascii_case("MATCH") {
        parts.push(resolved_proxy);
        return parts.join(",");
    }
    parts.push(payload.trim().to_string());
    parts.push(resolved_proxy);
    for param in additional_params {
        let p = param.trim();
        if !p.is_empty() {
            parts.push(p.to_string());
        }
    }
    parts.join(",")
}

pub fn convert_visual_rule_to_string(rule: &VisualRuleItem) -> String {
    format_rule_fields(
        &rule.rule_type,
        &rule.payload,
        &rule.proxy,
        &rule.additional_params,
    )
}

pub fn convert_custom_rule_to_string(rule: &CustomRuleItem) -> String {
    format_rule_fields(
        &rule.rule_type,
        &rule.payload,
        &rule.proxy,
        &rule.additional_params,
    )
}

/// Normalize a raw rule string (trimming field whitespace and uppercasing the rule type)
/// so cosmetic spacing/case differences don't cause false mismatches against `source_rule`.
pub fn canonical_rule_string(raw: &str) -> String {
    convert_visual_rule_to_string(&parse_rule_string_with_id(
        raw.trim(),
        false,
        String::new(),
    ))
}
