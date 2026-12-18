use crate::models::CustomRuleItem;
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::net::{Ipv4Addr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::OnceLock;
use std::time::Duration;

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

pub const BUILTIN_PROXY_TARGETS: &[&str] = &[
    "DIRECT",
    "REJECT",
    "REJECT-DROP",
    "PASS",
    "COMPATIBLE",
    "GLOBAL",
];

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

fn is_paren_payload_rule_type(rule_type: &str) -> bool {
    matches!(
        rule_type.trim().to_ascii_uppercase().as_str(),
        "AND" | "OR" | "NOT" | "SUB-RULE"
    )
}

/// Split a full rule line into fields. Only logical/SUB-RULE types use parenthesized
/// comma-containing payloads; other types (e.g. regexes or file paths with unmatched `(`)
/// split directly on commas so trailing targets are never swallowed.
fn split_rule_line(input: &str) -> Vec<String> {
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

fn parse_rule_string_with_id(rule_str: &str, is_custom: bool, id: String) -> VisualRuleItem {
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

pub fn convert_visual_rule_to_string(rule: &VisualRuleItem) -> String {
    let rt = rule.rule_type.trim();
    let mut parts = vec![rt.to_string()];
    if rt.eq_ignore_ascii_case("MATCH") {
        parts.push(if rule.proxy.trim().is_empty() {
            "DIRECT".to_string()
        } else {
            rule.proxy.trim().to_string()
        });
        return parts.join(",");
    }
    parts.push(rule.payload.trim().to_string());
    parts.push(if rule.proxy.trim().is_empty() {
        "DIRECT".to_string()
    } else {
        rule.proxy.trim().to_string()
    });
    for param in &rule.additional_params {
        let p = param.trim();
        if !p.is_empty() {
            parts.push(p.to_string());
        }
    }
    parts.join(",")
}

pub fn convert_custom_rule_to_string(rule: &CustomRuleItem) -> String {
    let rt = rule.rule_type.trim();
    let mut parts = vec![rt.to_string()];
    if rt.eq_ignore_ascii_case("MATCH") {
        parts.push(if rule.proxy.trim().is_empty() {
            "DIRECT".to_string()
        } else {
            rule.proxy.trim().to_string()
        });
        return parts.join(",");
    }
    parts.push(rule.payload.trim().to_string());
    parts.push(if rule.proxy.trim().is_empty() {
        "DIRECT".to_string()
    } else {
        rule.proxy.trim().to_string()
    });
    for param in &rule.additional_params {
        let p = param.trim();
        if !p.is_empty() {
            parts.push(p.to_string());
        }
    }
    parts.join(",")
}

/// Normalize a raw rule string (trimming field whitespace and uppercasing the rule type)
/// so cosmetic spacing/case differences don't cause false mismatches against `source_rule`.
pub fn canonical_rule_string(raw: &str) -> String {
    convert_visual_rule_to_string(&parse_rule_string_with_id(raw.trim(), false, String::new()))
}

pub fn validate_rule_proxy(proxy: &str) -> Result<(), String> {
    let trimmed = proxy.trim();
    if trimmed.is_empty() {
        return Err("Proxy target is required".to_string());
    }
    if trimmed.chars().any(|c| matches!(c, ',' | '\r' | '\n' | '\0')) {
        return Err("Proxy target cannot contain commas or control characters".to_string());
    }
    Ok(())
}

pub fn validate_additional_params(rule_type: &str, params: &[String]) -> Result<(), String> {
    for raw in params {
        let p = raw.trim();
        if p.is_empty() {
            continue;
        }
        if p.chars().any(|c| matches!(c, ',' | '\r' | '\n' | '\0')) {
            return Err("Additional rule parameter contains invalid characters".to_string());
        }
        if p.eq_ignore_ascii_case("no-resolve") {
            if !supports_no_resolve(rule_type) {
                return Err(format!("Rule type {} does not support no-resolve", rule_type));
            }
        } else if p.eq_ignore_ascii_case("src") {
            if !supports_src(rule_type) {
                return Err(format!("Rule type {} does not support src", rule_type));
            }
        } else {
            return Err(format!("Unsupported rule parameter: {}", p));
        }
    }
    Ok(())
}

pub fn validate_visual_rule(rule: &VisualRuleItem) -> Result<(), String> {
    validate_rule_payload(&rule.rule_type, &rule.payload)?;
    validate_rule_proxy(&rule.proxy)?;
    validate_additional_params(&rule.rule_type, &rule.additional_params)?;
    Ok(())
}

/// Validate a rule payload according to its Mihomo rule type. Returns Ok(()) or an error message.
pub fn validate_rule_payload(rule_type: &str, payload: &str) -> Result<(), String> {
    validate_rule_payload_inner(rule_type, payload, 0)
}

fn validate_logical_clause(clause: &str, depth: usize) -> Result<(), String> {
    if depth >= 8 {
        return Err("Logical rule nesting is too deep".to_string());
    }
    let parts = split_rule_line(clause.trim());
    if parts.len() < 2 {
        return Err("Logical rule clause must be formatted as (TYPE,PAYLOAD)".to_string());
    }
    let clause_type = &parts[0];
    let clause_payload = &parts[1];
    validate_rule_payload_inner(clause_type, clause_payload, depth + 1)?;
    if parts.len() > 2 {
        validate_additional_params(clause_type, &parts[2..])?;
    }
    Ok(())
}

fn validate_rule_payload_inner(rule_type: &str, payload: &str, depth: usize) -> Result<(), String> {
    let rt = rule_type.trim().to_ascii_uppercase();
    let trimmed = payload.trim();

    if rt.is_empty()
        || rt.chars().any(|c| matches!(c, ',' | '\r' | '\n' | '\0'))
        || get_rule_def(&rt).is_none()
    {
        return Err(format!("Unsupported rule type: {}", rule_type.trim()));
    }

    if rt == "MATCH" {
        return Ok(());
    }
    if trimmed.is_empty() {
        return Err("Payload is required".to_string());
    }
    if trimmed.chars().any(|c| matches!(c, '\r' | '\n' | '\0')) {
        return Err("Payload cannot contain newlines or control characters".to_string());
    }

    match rt.as_str() {
        "IP-CIDR" | "SRC-IP-CIDR" => validate_cidr(trimmed, false),
        "IP-SUFFIX" | "SRC-IP-SUFFIX" => validate_cidr(trimmed, false)
            .map_err(|_| "Expected valid IP or CIDR suffix (e.g. 8.8.8.8/24)".to_string()),
        "IP-CIDR6" => validate_cidr(trimmed, true),
        "SRC-PORT" | "DST-PORT" | "IN-PORT" => validate_numeric_ranges(trimmed, 1, 65535),
        "DSCP" => {
            if trimmed == "*" {
                Ok(())
            } else {
                validate_numeric_ranges(trimmed, 0, 63)
            }
        }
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
        "SUB-RULE" => {
            if !is_fully_wrapped_by_parens(trimmed) {
                return Err("Logical rules must be wrapped in parentheses, e.g. ((DOMAIN,example.com),(NETWORK,UDP))".to_string());
            }
            let inner = unwrap_parens(trimmed);
            if inner.is_empty() {
                return Err("Logical rule must contain at least one clause".to_string());
            }
            validate_logical_clause(&inner, depth)
        }
        "AND" | "OR" | "NOT" => {
            if !is_fully_wrapped_by_parens(trimmed) {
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
            for clause in &clauses {
                validate_logical_clause(clause, depth)?;
            }
            Ok(())
        }
        "DOMAIN" | "DOMAIN-SUFFIX" => {
            if trimmed.chars().any(char::is_whitespace)
                || trimmed.contains("://")
                || trimmed.contains(',')
                || trimmed.contains('/')
                || trimmed.contains(':')
                || trimmed.starts_with('.')
                || trimmed.ends_with('.')
                || trimmed.contains("..")
            {
                Err("Enter a hostname without protocol, slashes, commas, or spaces (e.g. example.com)".to_string())
            } else {
                Ok(())
            }
        }
        "DOMAIN-KEYWORD" => {
            if trimmed.contains(',') || trimmed.chars().any(char::is_whitespace) {
                Err("Domain keyword cannot contain spaces or commas".to_string())
            } else {
                Ok(())
            }
        }
        "DOMAIN-REGEX" | "PROCESS-NAME-REGEX" | "PROCESS-PATH-REGEX" => {
            if trimmed.contains(',') {
                return Err("Regex payload cannot contain commas".to_string());
            }
            regex::RegexBuilder::new(trimmed)
                .size_limit(256 * 1024)
                .build()
                .map(|_| ())
                .map_err(|e| format!("Invalid regular expression: {}", e))
        }
        _ => {
            if trimmed.contains(',') {
                Err("Rule payload cannot contain commas".to_string())
            } else {
                Ok(())
            }
        }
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
    if input.contains('[') || input.contains(']') {
        return Err(format!("Expected integer or range ({}-{})", min, max));
    }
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
pub fn merge_rule_overrides(base_rules: &[VisualRuleItem], overrides: &[CustomRuleItem]) -> Vec<VisualRuleItem> {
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
            if let Some(proxies) = deleted_keys.get(&(rule.rule_type.as_str(), rule.payload.as_str())) {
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

fn read_yaml_rule_entries(arr: &[Value], field_name: &str) -> Result<Vec<ParsedYamlRuleEntry>, String> {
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
pub fn parse_yaml_to_visual_rules(yaml_text: &str, base_rules: &[VisualRuleItem]) -> Result<Vec<VisualRuleItem>, String> {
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
