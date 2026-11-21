use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VpnMode {
    Rule,
    Global,
    Direct,
}

impl Default for VpnMode {
    fn default() -> Self {
        Self::Rule
    }
}

impl VpnMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Rule => "rule",
            Self::Global => "global",
            Self::Direct => "direct",
        }
    }

    pub fn from_str_loose(s: &str) -> Self {
        match s.to_ascii_lowercase().as_str() {
            "global" => Self::Global,
            "direct" => Self::Direct,
            _ => Self::Rule,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TrafficSample {
    pub up: u64,
    pub down: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProxyNode {
    pub name: String,
    pub node_type: String,
    pub delay: Option<u32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProxyGroup {
    pub name: String,
    pub group_type: String,
    pub now: String,
    pub all: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LogMessage {
    pub log_type: String,
    pub payload: String,
    pub time: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ConnectionItem {
    pub id: String,
    pub host: String,
    pub network: String,
    pub upload: u64,
    pub download: u64,
    pub destination: String,
    pub rule: String,
    pub chains: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RuleItem {
    pub rule_type: String,
    pub payload: String,
    pub proxy: String,
}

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
    pub auto_update: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddProfileDto {
    pub name: Option<String>,
    pub url: Option<String>,
    #[serde(rename = "type")]
    pub profile_type: String,
    pub content: Option<String>,
}
