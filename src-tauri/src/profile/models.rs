use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionUserinfo {
    pub upload: Option<u64>,
    pub download: Option<u64>,
    pub total: Option<u64>,
    pub expire: Option<u64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileItem {
    pub id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub profile_type: String, // "remote" | "local"
    pub url: Option<String>,
    pub updated_at: i64,
    #[serde(rename = "userInfo", alias = "extra")]
    pub extra: Option<SubscriptionUserinfo>,
    pub home_url: Option<String>,
    #[serde(rename = "interval", alias = "updateInterval")]
    pub update_interval: Option<u32>,
    pub send_hwid: Option<bool>,
    pub update_via_proxy: Option<bool>,
    #[serde(default)]
    pub name_source: Option<String>,
    #[serde(default)]
    pub last_fetched_at: Option<i64>,
    #[serde(default)]
    pub server_interval: Option<u32>,
    #[serde(default)]
    pub auto_update: Option<bool>,
    #[serde(default, rename = "customUA")]
    pub custom_ua: Option<String>,
    #[serde(default)]
    pub profile_logo: Option<String>,
    #[serde(default)]
    pub announce: Option<String>,
    #[serde(default)]
    pub support_url: Option<String>,
    #[serde(default)]
    pub device_status: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddProfileDto {
    pub name: Option<String>,
    pub url: Option<String>,
    #[serde(rename = "type")]
    pub profile_type: String,
    pub content: Option<String>,
    pub send_hwid: Option<bool>,
    pub update_via_proxy: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileInfoPatch {
    pub name: Option<String>,
    pub url: Option<String>,
    #[serde(default, rename = "interval", alias = "updateInterval", deserialize_with = "nullable_interval")]
    pub update_interval: Option<Option<u32>>,
    pub home_url: Option<String>,
    pub send_hwid: Option<bool>,
    pub update_via_proxy: Option<bool>,
    pub auto_update: Option<bool>,
    #[serde(rename = "customUA")]
    pub custom_ua: Option<String>,
}

fn nullable_interval<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<Option<u32>>, D::Error> {
    Option::<u32>::deserialize(deserializer).map(Some)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomRuleItem {
    pub id: String,
    #[serde(rename = "type", alias = "ruleType")]
    pub rule_type: String,
    #[serde(default)]
    pub payload: String,
    #[serde(rename = "proxy", alias = "target")]
    pub target: String,
    #[serde(default = "enabled_by_default")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub validation_error: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub additional_params: Vec<String>,
    #[serde(default)]
    pub is_deleted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_rule: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_occurrence: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replacement_rule: Option<String>,
}

fn enabled_by_default() -> bool { true }

impl Default for CustomRuleItem {
    fn default() -> Self {
        Self {
            id: String::new(), rule_type: String::new(), payload: String::new(), target: String::new(),
            enabled: true, position: None, validation_error: None, additional_params: Vec::new(),
            is_deleted: false, offset: None, source_rule: None, source_occurrence: None, replacement_rule: None,
        }
    }
}
