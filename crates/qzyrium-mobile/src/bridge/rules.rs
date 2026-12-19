use super::{err_json, ok_json, parse_json_vec, parse_optional_json_vec};
use qzyrium_core::rule_editor::{
    collect_proxy_groups_from_yaml, merge_rule_overrides, parse_base_rules_from_yaml,
    parse_yaml_to_visual_rules, resolve_effective_rules, serialize_rules_to_yaml, to_custom_rules,
    validate_rule_payload, VisualRuleItem,
};
use qzyrium_core::CustomRuleItem;
use serde_json::json;

pub fn bridge_validate_rule(rule_type: &str, payload: &str) -> String {
    match validate_rule_payload(rule_type, payload) {
        Ok(()) => r#"{"valid":true}"#.to_string(),
        Err(msg) => serde_json::to_string(&json!({
            "valid": false,
            "error": msg,
        }))
        .unwrap_or_else(|_| r#"{"valid":false,"error":"Validation failed"}"#.to_string()),
    }
}

fn resolve_effective_rules_from_json(
    base_rules_json: &str,
    custom_rules_json: &str,
    strict: bool,
) -> Result<Vec<String>, String> {
    let base_res: Result<Vec<String>, String> =
        parse_optional_json_vec!(base_rules_json, "baseRules");
    let custom_res: Result<Vec<CustomRuleItem>, String> =
        parse_optional_json_vec!(custom_rules_json, "customRules");
    let (base, custom) = if strict {
        (base_res?, custom_res?)
    } else {
        (base_res.unwrap_or_default(), custom_res.unwrap_or_default())
    };
    Ok(resolve_effective_rules(&base, &custom))
}

pub fn bridge_resolve_effective_rules(base_rules_json: &str, custom_rules_json: &str) -> String {
    let effective = resolve_effective_rules_from_json(base_rules_json, custom_rules_json, false)
        .unwrap_or_default();
    serde_json::to_string(&effective).unwrap_or_else(|_| "[]".to_string())
}

pub fn bridge_resolve_effective_rules_checked(
    base_rules_json: &str,
    custom_rules_json: &str,
) -> String {
    match resolve_effective_rules_from_json(base_rules_json, custom_rules_json, true) {
        Ok(effective) => ok_json("rules", json!(effective)),
        Err(err) => err_json(err),
    }
}

pub fn bridge_parse_base_rules_from_yaml(profile_yaml: &str) -> String {
    let rules = parse_base_rules_from_yaml(profile_yaml);
    serde_json::to_string(&rules).unwrap_or_else(|_| "[]".to_string())
}

pub fn bridge_merge_rule_overrides(base_rules_json: &str, custom_rules_json: &str) -> String {
    let base: Vec<VisualRuleItem> = parse_json_vec!(base_rules_json, "baseRules");
    let overrides: Vec<CustomRuleItem> = parse_json_vec!(custom_rules_json, "customRules");
    let merged = merge_rule_overrides(&base, &overrides);
    ok_json("rules", json!(merged))
}

pub fn bridge_to_custom_rules(visual_rules_json: &str) -> String {
    let rules: Vec<VisualRuleItem> = parse_json_vec!(visual_rules_json, "visualRules");
    let overrides = to_custom_rules(&rules);
    ok_json("rules", json!(overrides))
}

pub fn bridge_serialize_rules_to_yaml(visual_rules_json: &str) -> String {
    let rules: Vec<VisualRuleItem> = parse_json_vec!(visual_rules_json, "visualRules");
    ok_json("yaml", json!(serialize_rules_to_yaml(&rules)))
}

pub fn bridge_parse_yaml_to_visual_rules(yaml_text: &str, base_rules_json: &str) -> String {
    let base: Vec<VisualRuleItem> = parse_json_vec!(base_rules_json, "baseRules");
    match parse_yaml_to_visual_rules(yaml_text, &base) {
        Ok(rules) => ok_json("rules", json!(rules)),
        Err(err) => err_json(err),
    }
}

pub fn bridge_collect_proxy_groups_from_yaml(profile_yaml: &str) -> String {
    let groups = collect_proxy_groups_from_yaml(profile_yaml);
    serde_json::to_string(&groups).unwrap_or_else(|_| "[]".to_string())
}
