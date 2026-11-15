use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionUserinfo {
    pub upload: Option<u64>,
    pub download: Option<u64>,
    pub total: Option<u64>,
    pub expire: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileItem {
    pub id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub profile_type: String, // "remote" | "local"
    pub url: Option<String>,
    pub updated_at: i64,
    pub extra: Option<SubscriptionUserinfo>,
    pub home_url: Option<String>,
    pub update_interval: Option<u32>,
    pub send_hwid: Option<bool>,
    pub update_via_proxy: Option<bool>,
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
    pub update_interval: Option<u32>,
    pub home_url: Option<String>,
    pub send_hwid: Option<bool>,
    pub update_via_proxy: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomRuleItem {
    pub id: String,
    pub rule_type: String,
    pub payload: String,
    pub target: String,
    pub enabled: bool,
}
