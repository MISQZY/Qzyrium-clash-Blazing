use super::parser::{
    get_logical_rule_clauses, is_fully_wrapped_by_parens, split_rule_line, unwrap_parens,
};
use super::types::{get_rule_def, supports_no_resolve, supports_src, VisualRuleItem};
use std::net::{Ipv4Addr, Ipv6Addr};

pub fn validate_rule_proxy(proxy: &str) -> Result<(), String> {
    let trimmed = proxy.trim();
    if trimmed.is_empty() {
        return Err("Proxy target is required".to_string());
    }
    if trimmed
        .chars()
        .any(|c| matches!(c, ',' | '\r' | '\n' | '\0'))
    {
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
                return Err(format!(
                    "Rule type {} does not support no-resolve",
                    rule_type
                ));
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
            if trimmed.len() >= 2
                && trimmed
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            {
                Ok(())
            } else {
                Err("Expected country code (e.g. RU, US, CN)".to_string())
            }
        }
        "SUB-RULE" => {
            if !is_fully_wrapped_by_parens(trimmed) {
                return Err(
                    "Logical rules must be wrapped in parentheses, e.g. ((DOMAIN,example.com),(NETWORK,UDP))"
                        .to_string(),
                );
            }
            let inner = unwrap_parens(trimmed);
            if inner.is_empty() {
                return Err("Logical rule must contain at least one clause".to_string());
            }
            validate_logical_clause(&inner, depth)
        }
        "AND" | "OR" | "NOT" => {
            if !is_fully_wrapped_by_parens(trimmed) {
                return Err(
                    "Logical rules must be wrapped in parentheses, e.g. ((DOMAIN,example.com),(NETWORK,UDP))"
                        .to_string(),
                );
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
                Err(
                    "Enter a hostname without protocol, slashes, commas, or spaces (e.g. example.com)"
                        .to_string(),
                )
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
        "DOMAIN-WILDCARD" => {
            if trimmed.chars().any(char::is_whitespace)
                || trimmed.contains("://")
                || trimmed.contains(',')
                || trimmed.contains('/')
                || trimmed.contains(':')
                || trimmed.starts_with('.')
                || trimmed.ends_with('.')
                || trimmed.contains("..")
            {
                Err(
                    "Enter a domain wildcard without protocol, slashes, commas, or spaces (e.g. *.example.com)"
                        .to_string(),
                )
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
            let start = a
                .trim()
                .parse::<u64>()
                .map_err(|_| format!("Invalid range start: {}", a))?;
            let end = b
                .trim()
                .parse::<u64>()
                .map_err(|_| format!("Invalid range end: {}", b))?;
            if start < min || end > max || start > end {
                return Err(format!("Range must be within {}-{}", min, max));
            }
        } else {
            let val = p
                .parse::<u64>()
                .map_err(|_| format!("Invalid number: {}", p))?;
            if val < min || val > max {
                return Err(format!("Value must be within {}-{}", min, max));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_domain_wildcard_payloads() {
        assert!(validate_rule_payload("DOMAIN-WILDCARD", "*.example.com").is_ok());
        assert!(validate_rule_payload("DOMAIN-WILDCARD", "*.cdn?.example.org").is_ok());
        assert!(validate_rule_payload("DOMAIN-WILDCARD", "https://*.example.com").is_err());
        assert!(validate_rule_payload("DOMAIN-WILDCARD", "*.example.com/path").is_err());
        assert!(validate_rule_payload("DOMAIN-WILDCARD", ".example.com").is_err());
        assert!(validate_rule_payload("DOMAIN-WILDCARD", "example..com").is_err());
        assert!(validate_rule_payload("DOMAIN-WILDCARD", "").is_err());
    }
}
