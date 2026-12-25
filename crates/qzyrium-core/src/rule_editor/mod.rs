pub mod matcher;
mod merge;
pub mod mrs;
mod parser;
mod quarantine;
mod types;
mod validator;
mod yaml;

pub use matcher::{
    match_rules, match_rules_with_providers, parse_match_target, RuleMatchQuery, RuleMatchResult,
};
pub use mrs::{
    parse_mrs_bytes, MrsBehavior, MrsDomainSet, MrsIpCidrSet, MrsRuleData, RuleProviderIndex,
};

pub use merge::{
    merge_rule_overrides, normalize_moved_flags, parse_base_rules_from_yaml,
    resolve_effective_rules, resolve_effective_rules_with_ids, to_custom_rules,
};
pub use parser::{
    canonical_rule_string, convert_visual_rule_to_string, get_logical_rule_clauses,
    is_fully_wrapped_by_parens, parse_rule_string, split_rule_fields, unwrap_parens,
};
pub use quarantine::{
    parse_mihomo_rule_error, quarantine_invalid_rules_local, validate_rules_with_mihomo,
};
pub use types::{
    get_rule_def, supports_no_resolve, supports_src, RuleTypeDef, VisualRuleItem,
    BUILTIN_PROXY_TARGETS, RULE_DEFINITIONS,
};
pub use validator::{
    validate_additional_params, validate_rule_payload, validate_rule_proxy, validate_visual_rule,
};
pub use yaml::{
    collect_proxy_groups_from_yaml, parse_profile_rules_and_targets_from_yaml,
    parse_yaml_to_visual_rules, serialize_rules_to_yaml,
};
