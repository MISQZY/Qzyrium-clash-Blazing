use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy)]
pub struct RuleTypeDef {
    pub name: &'static str,
    pub example: &'static str,
    pub no_resolve: bool,
    pub src: bool,
    pub logical: bool,
}

pub const RULE_DEFINITIONS: &[RuleTypeDef] = &[
    RuleTypeDef {
        name: "DOMAIN",
        example: "example.com",
        no_resolve: false,
        src: false,
        logical: false,
    },
    RuleTypeDef {
        name: "DOMAIN-SUFFIX",
        example: "example.com",
        no_resolve: false,
        src: false,
        logical: false,
    },
    RuleTypeDef {
        name: "DOMAIN-KEYWORD",
        example: "example",
        no_resolve: false,
        src: false,
        logical: false,
    },
    RuleTypeDef {
        name: "DOMAIN-WILDCARD",
        example: "*.example.com",
        no_resolve: false,
        src: false,
        logical: false,
    },
    RuleTypeDef {
        name: "DOMAIN-REGEX",
        example: "example.*",
        no_resolve: false,
        src: false,
        logical: false,
    },
    RuleTypeDef {
        name: "GEOSITE",
        example: "youtube",
        no_resolve: false,
        src: false,
        logical: false,
    },
    RuleTypeDef {
        name: "GEOIP",
        example: "RU",
        no_resolve: true,
        src: true,
        logical: false,
    },
    RuleTypeDef {
        name: "SRC-GEOIP",
        example: "RU",
        no_resolve: false,
        src: false,
        logical: false,
    },
    RuleTypeDef {
        name: "IP-ASN",
        example: "13335",
        no_resolve: true,
        src: true,
        logical: false,
    },
    RuleTypeDef {
        name: "SRC-IP-ASN",
        example: "9808",
        no_resolve: false,
        src: false,
        logical: false,
    },
    RuleTypeDef {
        name: "IP-CIDR",
        example: "192.168.1.0/24",
        no_resolve: true,
        src: true,
        logical: false,
    },
    RuleTypeDef {
        name: "IP-CIDR6",
        example: "2620:0:2d0:200::7/32",
        no_resolve: true,
        src: true,
        logical: false,
    },
    RuleTypeDef {
        name: "SRC-IP-CIDR",
        example: "192.168.1.201/32",
        no_resolve: false,
        src: false,
        logical: false,
    },
    RuleTypeDef {
        name: "IP-SUFFIX",
        example: "8.8.8.8/24",
        no_resolve: true,
        src: true,
        logical: false,
    },
    RuleTypeDef {
        name: "SRC-IP-SUFFIX",
        example: "192.168.1.201/8",
        no_resolve: false,
        src: false,
        logical: false,
    },
    RuleTypeDef {
        name: "SRC-PORT",
        example: "7777",
        no_resolve: false,
        src: false,
        logical: false,
    },
    RuleTypeDef {
        name: "DST-PORT",
        example: "80",
        no_resolve: false,
        src: false,
        logical: false,
    },
    RuleTypeDef {
        name: "IN-PORT",
        example: "7897",
        no_resolve: false,
        src: false,
        logical: false,
    },
    RuleTypeDef {
        name: "DSCP",
        example: "4",
        no_resolve: false,
        src: false,
        logical: false,
    },
    RuleTypeDef {
        name: "PROCESS-NAME",
        example: "chrome.exe",
        no_resolve: false,
        src: false,
        logical: false,
    },
    RuleTypeDef {
        name: "PROCESS-PATH",
        example: "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe",
        no_resolve: false,
        src: false,
        logical: false,
    },
    RuleTypeDef {
        name: "PROCESS-NAME-REGEX",
        example: ".*telegram.*",
        no_resolve: false,
        src: false,
        logical: false,
    },
    RuleTypeDef {
        name: "PROCESS-PATH-REGEX",
        example: "(?i).*Application\\\\chrome.*",
        no_resolve: false,
        src: false,
        logical: false,
    },
    RuleTypeDef {
        name: "NETWORK",
        example: "udp",
        no_resolve: false,
        src: false,
        logical: false,
    },
    RuleTypeDef {
        name: "UID",
        example: "1001",
        no_resolve: false,
        src: false,
        logical: false,
    },
    RuleTypeDef {
        name: "IN-TYPE",
        example: "SOCKS/HTTP",
        no_resolve: false,
        src: false,
        logical: false,
    },
    RuleTypeDef {
        name: "IN-USER",
        example: "mihomo",
        no_resolve: false,
        src: false,
        logical: false,
    },
    RuleTypeDef {
        name: "IN-NAME",
        example: "ss",
        no_resolve: false,
        src: false,
        logical: false,
    },
    RuleTypeDef {
        name: "SUB-RULE",
        example: "(NETWORK,tcp)",
        no_resolve: false,
        src: false,
        logical: false,
    },
    RuleTypeDef {
        name: "RULE-SET",
        example: "providername",
        no_resolve: true,
        src: true,
        logical: false,
    },
    RuleTypeDef {
        name: "AND",
        example: "((DOMAIN,example.com),(NETWORK,UDP))",
        no_resolve: false,
        src: false,
        logical: true,
    },
    RuleTypeDef {
        name: "OR",
        example: "((NETWORK,UDP),(DOMAIN,example.com))",
        no_resolve: false,
        src: false,
        logical: true,
    },
    RuleTypeDef {
        name: "NOT",
        example: "((DOMAIN,example.com))",
        no_resolve: false,
        src: false,
        logical: true,
    },
    RuleTypeDef {
        name: "MATCH",
        example: "MATCH",
        no_resolve: false,
        src: false,
        logical: false,
    },
];

const fn build_builtin_proxy_targets() -> [&'static str; crate::models::BUILTIN_OUTBOUNDS.len() + 1]
{
    let mut out = [""; crate::models::BUILTIN_OUTBOUNDS.len() + 1];
    let mut i = 0;
    while i < crate::models::BUILTIN_OUTBOUNDS.len() {
        out[i] = crate::models::BUILTIN_OUTBOUNDS[i];
        i += 1;
    }
    out[i] = "GLOBAL";
    out
}

const BUILTIN_PROXY_TARGETS_ARR: [&str; crate::models::BUILTIN_OUTBOUNDS.len() + 1] =
    build_builtin_proxy_targets();

pub const BUILTIN_PROXY_TARGETS: &[&str] = &BUILTIN_PROXY_TARGETS_ARR;

pub fn get_rule_def(rule_type: &str) -> Option<&'static RuleTypeDef> {
    let up = rule_type.trim().to_ascii_uppercase();
    RULE_DEFINITIONS.iter().find(|d| d.name == up)
}

pub fn supports_no_resolve(rule_type: &str) -> bool {
    get_rule_def(rule_type)
        .map(|d| d.no_resolve)
        .unwrap_or(false)
}

pub fn supports_src(rule_type: &str) -> bool {
    get_rule_def(rule_type).map(|d| d.src).unwrap_or(false)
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

impl VisualRuleItem {
    pub fn from_custom(ov: &crate::models::CustomRuleItem) -> Self {
        Self {
            id: ov.id.clone(),
            rule_type: ov.rule_type.clone(),
            payload: ov.payload.clone(),
            proxy: ov.proxy.clone(),
            additional_params: ov.additional_params.clone(),
            position: ov.position.clone().or_else(|| Some("top".to_string())),
            is_custom: true,
            is_deleted: ov.is_deleted,
            offset: ov.offset,
            source_rule: ov.source_rule.clone(),
            source_occurrence: ov.source_occurrence,
            is_moved: false,
            enabled: ov.enabled,
            validation_error: ov.validation_error.clone(),
        }
    }
}
