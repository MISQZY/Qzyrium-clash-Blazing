use crate::models::CustomRuleItem;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::net::{Ipv4Addr, Ipv6Addr};

#[derive(Debug, Clone, Copy)]
pub struct RuleTypeDef {
    pub name: &'static str,
    pub example: &'static str,
    pub no_resolve: bool,
    pub src: bool,
    pub logical: bool,
}

pub const RULE_DEFINITIONS: &[RuleTypeDef] = &[
    RuleTypeDef { name: "DOMAIN", example: "example.com", no_resolve: false, src: false, logical: false },
    RuleTypeDef { name: "DOMAIN-SUFFIX", example: "example.com", no_resolve: false, src: false, logical: false },
    RuleTypeDef { name: "DOMAIN-KEYWORD", example: "example", no_resolve: false, src: false, logical: false },
    RuleTypeDef { name: "DOMAIN-REGEX", example: "example.*", no_resolve: false, src: false, logical: false },
    RuleTypeDef { name: "GEOSITE", example: "youtube", no_resolve: false, src: false, logical: false },
    RuleTypeDef { name: "GEOIP", example: "RU", no_resolve: true, src: true, logical: false },
    RuleTypeDef { name: "SRC-GEOIP", example: "RU", no_resolve: false, src: false, logical: false },
    RuleTypeDef { name: "IP-ASN", example: "13335", no_resolve: true, src: true, logical: false },
    RuleTypeDef { name: "SRC-IP-ASN", example: "9808", no_resolve: false, src: false, logical: false },
    RuleTypeDef { name: "IP-CIDR", example: "192.168.1.0/24", no_resolve: true, src: true, logical: false },
    RuleTypeDef { name: "IP-CIDR6", example: "2620:0:2d0:200::7/32", no_resolve: true, src: true, logical: false },
    RuleTypeDef { name: "SRC-IP-CIDR", example: "192.168.1.201/32", no_resolve: false, src: false, logical: false },
    RuleTypeDef { name: "IP-SUFFIX", example: "8.8.8.8/24", no_resolve: true, src: true, logical: false },
    RuleTypeDef { name: "SRC-IP-SUFFIX", example: "192.168.1.201/8", no_resolve: false, src: false, logical: false },
    RuleTypeDef { name: "SRC-PORT", example: "7777", no_resolve: false, src: false, logical: false },
    RuleTypeDef { name: "DST-PORT", example: "80", no_resolve: false, src: false, logical: false },
    RuleTypeDef { name: "IN-PORT", example: "7897", no_resolve: false, src: false, logical: false },
    RuleTypeDef { name: "DSCP", example: "4", no_resolve: false, src: false, logical: false },
    RuleTypeDef { name: "PROCESS-NAME", example: "chrome.exe", no_resolve: false, src: false, logical: false },
    RuleTypeDef { name: "PROCESS-PATH", example: "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe", no_resolve: false, src: false, logical: false },
    RuleTypeDef { name: "PROCESS-NAME-REGEX", example: ".*telegram.*", no_resolve: false, src: false, logical: false },
    RuleTypeDef { name: "PROCESS-PATH-REGEX", example: "(?i).*Application\\\\chrome.*", no_resolve: false, src: false, logical: false },
    RuleTypeDef { name: "NETWORK", example: "udp", no_resolve: false, src: false, logical: false },
    RuleTypeDef { name: "UID", example: "1001", no_resolve: false, src: false, logical: false },
    RuleTypeDef { name: "IN-TYPE", example: "SOCKS/HTTP", no_resolve: false, src: false, logical: false },
    RuleTypeDef { name: "IN-USER", example: "mihomo", no_resolve: false, src: false, logical: false },
    RuleTypeDef { name: "IN-NAME", example: "ss", no_resolve: false, src: false, logical: false },
    RuleTypeDef { name: "SUB-RULE", example: "(NETWORK,tcp)", no_resolve: false, src: false, logical: false },
    RuleTypeDef { name: "RULE-SET", example: "providername", no_resolve: true, src: true, logical: false },
    RuleTypeDef { name: "AND", example: "((DOMAIN,example.com),(NETWORK,UDP))", no_resolve: false, src: false, logical: true },
    RuleTypeDef { name: "OR", example: "((NETWORK,UDP),(DOMAIN,example.com))", no_resolve: false, src: false, logical: true },
    RuleTypeDef { name: "NOT", example: "((DOMAIN,example.com))", no_resolve: false, src: false, logical: true },
    RuleTypeDef { name: "MATCH", example: "MATCH", no_resolve: false, src: false, logical: false },
];

pub const BUILTIN_PROXY_TARGETS: &[&str] = &["DIRECT", "REJECT", "REJECT-DROP", "PASS", "COMPATIBLE"];

pub fn get_rule_def(rule_type: &str) -> Option<&'static RuleTypeDef> {
    let up = rule_type.trim().to_ascii_uppercase();
    RULE_DEFINITIONS.iter().find(|d| d.name == up)
}

pub fn supports_no_resolve(rule_type: &str) -> bool {
    get_rule_def(rule_type).map(|d| d.no_resolve).unwrap_or(false)
}

pub fn supports_src(rule_type: &str) -> bool {
    get_rule_def(rule_type).map(|d| d.src).unwrap_or(false)
}

pub fn is_logical_rule_type(rule_type: &str) -> bool {
    get_rule_def(rule_type).map(|d| d.logical).unwrap_or(false)
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VisualRuleItem {
    pub id: String,
    pub rule_type: String,
    pub payload: String,
    pub proxy: String,
    pub additional_params: Vec<String>,
    pub position: Option<String>, // "top" | "bottom"
    pub is_custom: bool,
    pub is_deleted: bool,
    pub offset: Option<usize>,
    pub source_rule: Option<String>,
    pub source_occurrence: Option<usize>,
    pub is_moved: bool,
    pub enabled: bool,
    pub validation_error: Option<String>,
}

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

pub fn parse_rule_string(rule_str: &str, is_custom: bool) -> VisualRuleItem {
    let parts = split_rule_fields(rule_str);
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
        rule_parts[3..].iter().filter(|s| !s.is_empty()).cloned().collect()
    } else {
        Vec::new()
    };

    let id = uuid::Uuid::new_v4().to_string();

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
        rule_type: if normalized_type.is_empty() { raw_type } else { normalized_type },
        payload,
        proxy: if proxy.is_empty() { "DIRECT".to_string() } else { proxy },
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

pub fn convert_visual_rule_to_string(rule: &VisualRuleItem) -> String {
    let mut parts = vec![rule.rule_type.clone()];
    if rule.rule_type.eq_ignore_ascii_case("MATCH") {
        parts.push(if rule.proxy.is_empty() { "DIRECT".to_string() } else { rule.proxy.clone() });
    } else {
        parts.push(rule.payload.clone());
        parts.push(if rule.proxy.is_empty() { "DIRECT".to_string() } else { rule.proxy.clone() });
    }
    for param in &rule.additional_params {
        if !param.is_empty() {
            parts.push(param.clone());
        }
    }
    parts.join(",")
}

pub fn convert_custom_rule_to_string(rule: &CustomRuleItem) -> String {
    let mut parts = vec![rule.rule_type.clone()];
    if rule.rule_type.eq_ignore_ascii_case("MATCH") {
        parts.push(if rule.proxy.is_empty() { "DIRECT".to_string() } else { rule.proxy.clone() });
    } else {
        parts.push(rule.payload.clone());
        parts.push(if rule.proxy.is_empty() { "DIRECT".to_string() } else { rule.proxy.clone() });
    }
    for param in &rule.additional_params {
        if !param.is_empty() {
            parts.push(param.clone());
        }
    }
    parts.join(",")
}

/// Validate a rule payload according to its Mihomo rule type. Returns Ok(()) or an error message.
pub fn validate_rule_payload(rule_type: &str, payload: &str) -> Result<(), String> {
    let rt = rule_type.trim().to_ascii_uppercase();
    let trimmed = payload.trim();

    if rt == "MATCH" {
        return Ok(());
    }
    if trimmed.is_empty() {
        return Err("Payload is required".to_string());
    }

    match rt.as_str() {
        "IP-CIDR" | "SRC-IP-CIDR" | "IP-SUFFIX" | "SRC-IP-SUFFIX" => {
            validate_cidr(trimmed, false)
        }
        "IP-CIDR6" => validate_cidr(trimmed, true),
        "SRC-PORT" | "DST-PORT" | "IN-PORT" => validate_numeric_ranges(trimmed, 1, 65535),
        "DSCP" => validate_numeric_ranges(trimmed, 0, 63),
        "UID" => validate_numeric_ranges(trimmed, 0, u32::MAX as u64),
        "IP-ASN" | "SRC-IP-ASN" => trimmed
            .parse::<u32>()
            .map(|_| ())
            .map_err(|_| "Expected numeric ASN (e.g. 13335)".to_string()),
        "NETWORK" => {
            let l = trimmed.to_ascii_lowercase();
            if l == "tcp" || l == "udp" {
                Ok(())
            } else {
                Err("Expected 'tcp' or 'udp'".to_string())
            }
        }
        "GEOIP" | "SRC-GEOIP" => {
            if trimmed.len() >= 2 && trimmed.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
                Ok(())
            } else {
                Err("Expected country code (e.g. RU, US, CN)".to_string())
            }
        }
        "AND" | "OR" | "NOT" => {
            if !trimmed.starts_with('(') || !trimmed.ends_with(')') {
                return Err("Logical rules must be wrapped in parentheses, e.g. ((DOMAIN,example.com),(NETWORK,UDP))".to_string());
            }
            let clauses = get_logical_rule_clauses(trimmed);
            if clauses.is_empty() {
                return Err("Logical rule must contain at least one clause".to_string());
            }
            if rt == "NOT" && clauses.len() != 1 {
                return Err("NOT rule expects exactly 1 clause".to_string());
            }
            if (rt == "AND" || rt == "OR") && clauses.len() < 2 {
                return Err(format!("{} rule expects at least 2 clauses", rt));
            }
            Ok(())
        }
        "DOMAIN" | "DOMAIN-SUFFIX" => {
            if trimmed.contains(' ') || trimmed.contains("://") {
                Err("Enter a hostname without protocol or spaces (e.g. example.com)".to_string())
            } else {
                Ok(())
            }
        }
        _ => Ok(()),
    }
}

fn validate_cidr(input: &str, ipv6_only: bool) -> Result<(), String> {
    let Some((ip_str, prefix_str)) = input.split_once('/') else {
        return Err("Expected CIDR notation (e.g. 192.168.1.0/24)".to_string());
    };
    let Ok(prefix) = prefix_str.parse::<u8>() else {
        return Err("Invalid CIDR prefix length".to_string());
    };
    if ipv6_only {
        if ip_str.parse::<Ipv6Addr>().is_ok() && prefix <= 128 {
            Ok(())
        } else {
            Err("Expected IPv6 CIDR (e.g. 2620:0:2d0:200::7/32)".to_string())
        }
    } else if (ip_str.parse::<Ipv4Addr>().is_ok() && prefix <= 32)
        || (ip_str.parse::<Ipv6Addr>().is_ok() && prefix <= 128)
    {
        Ok(())
    } else {
        Err("Expected valid IPv4/IPv6 CIDR (e.g. 192.168.1.0/24)".to_string())
    }
}

fn validate_numeric_ranges(input: &str, min: u64, max: u64) -> Result<(), String> {
    for part in input.split('/') {
        let p = part.trim();
        if p.is_empty() {
            return Err(format!("Expected integer or range ({}-{})", min, max));
        }
        if let Some((a, b)) = p.split_once('-') {
            let start = a.trim().parse::<u64>().map_err(|_| format!("Invalid range start: {}", a))?;
            let end = b.trim().parse::<u64>().map_err(|_| format!("Invalid range end: {}", b))?;
            if start < min || end > max || start > end {
                return Err(format!("Range must be within {}-{}", min, max));
            }
        } else {
            let val = p.parse::<u64>().map_err(|_| format!("Invalid number: {}", p))?;
            if val < min || val > max {
                return Err(format!("Value must be within {}-{}", min, max));
            }
        }
    }
    Ok(())
}

/// Build base VisualRuleItems from raw profile YAML rules list (tracking sourceRule + occurrence).
pub fn parse_base_rules_from_yaml(profile_yaml: &str) -> Vec<VisualRuleItem> {
    let Ok(doc) = serde_yaml::from_str::<Value>(profile_yaml) else {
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
pub fn merge_rule_overrides(base_rules: &[VisualRuleItem], overrides: &[CustomRuleItem]) -> Vec<VisualRuleItem> {
    let mut source_map: HashMap<(String, usize), &CustomRuleItem> = HashMap::new();
    let mut deleted_keys: HashMap<(String, String), HashSet<String>> = HashMap::new();

    for ov in overrides {
        if let Some(ref src) = ov.source_rule {
            source_map.insert((src.clone(), ov.source_occurrence.unwrap_or(0)), ov);
        } else if ov.is_deleted && ov.enabled {
            deleted_keys
                .entry((ov.rule_type.clone(), ov.payload.clone()))
                .or_default()
                .insert(ov.proxy.clone());
        }
    }

    let mut base: Vec<VisualRuleItem> = Vec::new();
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
            rule.source_rule.clone().unwrap_or_default(),
            rule.source_occurrence.unwrap_or(0),
        );
        if let Some(ov) = source_map.get(&key) {
            let mut merged = rule.clone();
            merged.id = ov.id.clone();
            merged.rule_type = ov.rule_type.clone();
            merged.payload = ov.payload.clone();
            merged.proxy = ov.proxy.clone();
            merged.additional_params = ov.additional_params.clone();
            merged.position = Some("top".to_string());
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
            if let Some(proxies) = deleted_keys.get(&(rule.rule_type.clone(), rule.payload.clone())) {
                cloned.is_deleted = proxies.contains("") || proxies.contains(&rule.proxy);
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
    let mut top_items: Vec<VisualRuleItem> = Vec::new();
    let mut bottom_items: Vec<VisualRuleItem> = Vec::new();

    for item in inserts {
        if item.position.as_deref() == Some("bottom") {
            bottom_items.push(item);
        } else {
            top_items.push(item);
        }
    }

    top_items.sort_by_key(|i| i.offset.unwrap_or(0));
    bottom_items.sort_by_key(|i| i.offset.unwrap_or(0));

    let mut result = Vec::with_capacity(base.len() + top_items.len() + bottom_items.len());
    result.extend(top_items);

    let split_at = default_bottom.min(base.len());
    let tail = base.split_off(split_at);
    result.extend(base);
    result.extend(bottom_items);
    result.extend(tail);
    result
}

/// Convert visual list back into minimal non-destructive `CustomRuleItem` overrides.
pub fn to_custom_rules(rule_items: &[VisualRuleItem]) -> Vec<CustomRuleItem> {
    let len = rule_items.len();
    let mut out = Vec::new();
    for (index, rule) in rule_items.iter().enumerate() {
        let rendered = convert_visual_rule_to_string(rule);
        let replacement_rule = match &rule.source_rule {
            Some(src) if src != &rendered => Some(rendered),
            _ => None,
        };
        if rule.source_rule.is_some()
            && !rule.is_moved
            && !rule.is_deleted
            && replacement_rule.is_none()
            && rule.enabled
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

/// Resolve final Mihomo `rules:` string array from base YAML rules + custom overrides.
pub fn resolve_effective_rules(base_rules: &[String], overrides: &[CustomRuleItem]) -> Vec<String> {
    if overrides.is_empty() {
        return base_rules.to_vec();
    }
    let mut counts: HashMap<String, usize> = HashMap::new();
    let base_visual: Vec<VisualRuleItem> = base_rules
        .iter()
        .filter_map(|raw| {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return None;
            }
            let occ = *counts.get(trimmed).unwrap_or(&0);
            counts.insert(trimmed.to_string(), occ + 1);
            let mut item = parse_rule_string(trimmed, false);
            item.source_rule = Some(trimmed.to_string());
            item.source_occurrence = Some(occ);
            Some(item)
        })
        .collect();

    merge_rule_overrides(&base_visual, overrides)
        .into_iter()
        .filter(|r| !r.is_deleted && r.enabled)
        .map(|r| convert_visual_rule_to_string(&r))
        .collect()
}

/// Serialize visual rules to editable YAML (`rules:` array).
pub fn serialize_rules_to_yaml(rules: &[VisualRuleItem]) -> String {
    let active: Vec<String> = rules
        .iter()
        .filter(|r| !r.is_deleted && r.enabled)
        .map(convert_visual_rule_to_string)
        .collect();
    serde_yaml::to_string(&serde_json::json!({ "rules": active })).unwrap_or_default()
}

/// Parse edited YAML text back into visual rules while matching against original base rules.
pub fn parse_yaml_to_visual_rules(yaml_text: &str, base_rules: &[VisualRuleItem]) -> Result<Vec<VisualRuleItem>, String> {
    let doc: Value = serde_yaml::from_str(yaml_text).map_err(|e| format!("Invalid YAML: {}", e))?;
    let lines: Vec<String> = if let Some(arr) = doc.get("rules").and_then(|v| v.as_array()) {
        arr.iter()
            .filter_map(|v| v.as_str().map(|s| s.trim().to_string()))
            .filter(|s| !s.is_empty())
            .collect()
    } else if let Some(arr) = doc.as_array() {
        arr.iter()
            .filter_map(|v| v.as_str().map(|s| s.trim().to_string()))
            .filter(|s| !s.is_empty())
            .collect()
    } else {
        return Err("YAML must contain a 'rules:' sequence".to_string());
    };

    let mut base_lookup: HashMap<String, Vec<&VisualRuleItem>> = HashMap::new();
    for b in base_rules {
        if let Some(ref src) = b.source_rule {
            base_lookup.entry(src.clone()).or_default().push(b);
        }
    }

    let mut matched_ids = HashSet::new();
    let mut out = Vec::new();
    for line in lines {
        if let Some(list) = base_lookup.get_mut(&line) {
            if !list.is_empty() {
                let matched = list.remove(0).clone();
                matched_ids.insert((matched.source_rule.clone(), matched.source_occurrence));
                out.push(matched);
                continue;
            }
        }
        let mut custom = parse_rule_string(&line, true);
        custom.position = Some("top".to_string());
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

/// Collect available proxy target names from profile YAML (`proxy-groups` + `proxies` + builtins).
pub fn collect_proxy_groups_from_yaml(profile_yaml: &str) -> Vec<String> {
    let mut groups: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    if let Ok(doc) = serde_yaml::from_str::<Value>(profile_yaml) {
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
    }

    for builtin in BUILTIN_PROXY_TARGETS {
        if seen.insert((*builtin).to_string()) {
            groups.push((*builtin).to_string());
        }
    }
    groups
}
