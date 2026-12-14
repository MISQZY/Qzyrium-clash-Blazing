use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VpnMode {
    #[default]
    Rule,
    Global,
    Direct,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VpnStatusKind {
    Disconnected,
    Starting,
    Tun,
    SysProxy,
    CoreOnly,
    Error,
}

pub fn resolve_vpn_status(
    running: bool,
    pending: bool,
    has_error: bool,
    tun_enabled: bool,
    sys_proxy_enabled: bool,
) -> VpnStatusKind {
    if pending {
        return VpnStatusKind::Starting;
    }
    if has_error && !running {
        return VpnStatusKind::Error;
    }
    if !running {
        return VpnStatusKind::Disconnected;
    }
    if tun_enabled {
        VpnStatusKind::Tun
    } else if sys_proxy_enabled {
        VpnStatusKind::SysProxy
    } else {
        VpnStatusKind::CoreOnly
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TrafficSample {
    pub up: u64,
    pub down: u64,
}

/// Tracks total vs VPN-only (non-DIRECT) traffic across active connections.
#[derive(Debug, Clone, Default)]
pub struct TrafficAccounting {
    pub total_up: u64,
    pub total_down: u64,
    pub vpn_up: u64,
    pub vpn_down: u64,
    prev_conns: HashMap<String, (u64, u64, bool)>,
}

impl TrafficAccounting {
    pub fn reset(&mut self) {
        self.total_up = 0;
        self.total_down = 0;
        self.vpn_up = 0;
        self.vpn_down = 0;
        self.prev_conns.clear();
    }

    /// Update accounting from a fresh connections snapshot.
    pub fn update_from_connections(&mut self, conns: &[ConnectionItem]) {
        let mut active_ids = std::collections::HashSet::with_capacity(conns.len());
        for c in conns {
            active_ids.insert(c.id.clone());
            let is_direct = c
                .chains
                .first()
                .map(|ch| {
                    let up = ch.to_ascii_uppercase();
                    up == "DIRECT" || up == "REJECT" || up == "REJECT-DROP" || up == "PASS"
                })
                .unwrap_or(false);
            let is_vpn = !is_direct;

            let (prev_up, prev_down, _) = self.prev_conns.get(&c.id).copied().unwrap_or((0, 0, is_vpn));
            let du = c.upload.saturating_sub(prev_up);
            let dd = c.download.saturating_sub(prev_down);
            self.total_up = self.total_up.saturating_add(du);
            self.total_down = self.total_down.saturating_add(dd);
            if is_vpn {
                self.vpn_up = self.vpn_up.saturating_add(du);
                self.vpn_down = self.vpn_down.saturating_add(dd);
            }
            self.prev_conns.insert(c.id.clone(), (c.upload, c.download, is_vpn));
        }
        self.prev_conns.retain(|id, _| active_ids.contains(id));
    }

    pub fn runtime_vpn_delta(&self) -> u64 {
        self.vpn_up.saturating_add(self.vpn_down)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProxyNode {
    pub name: String,
    pub node_type: String,
    pub delay: Option<u32>,
    #[serde(default)]
    pub udp: bool,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub hidden: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProxyGroup {
    pub name: String,
    pub group_type: String,
    pub now: String,
    pub all: Vec<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub hidden: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogSource {
    #[default]
    Mihomo,
    App,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LogMessage {
    pub log_type: String,
    pub payload: String,
    pub time: String,
    #[serde(default)]
    pub source: LogSource,
    #[serde(default)]
    pub timestamp_ms: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionItem {
    pub id: String,
    pub host: String,
    pub network: String,
    pub upload: u64,
    pub download: u64,
    pub destination: String,
    pub rule: String,
    pub chains: Vec<String>,
    #[serde(default)]
    pub rule_payload: String,
    #[serde(default)]
    pub start: String,
    #[serde(default)]
    pub conn_type: String,
    #[serde(default)]
    pub sniff_host: String,
    #[serde(default)]
    pub destination_ip: String,
    #[serde(default)]
    pub destination_port: String,
    #[serde(default)]
    pub remote_destination: String,
    #[serde(default)]
    pub destination_ip_asn: String,
    #[serde(default)]
    pub destination_geoip: Vec<String>,
    #[serde(default)]
    pub source_ip: String,
    #[serde(default)]
    pub source_port: String,
    #[serde(default)]
    pub inbound_ip: String,
    #[serde(default)]
    pub inbound_port: String,
    #[serde(default)]
    pub inbound_name: String,
    #[serde(default)]
    pub inbound_user: String,
    #[serde(default)]
    pub process: String,
    #[serde(default)]
    pub process_path: String,
    #[serde(default)]
    pub dns_mode: String,
}

impl ConnectionItem {
    pub fn display_host(&self) -> &str {
        if !self.host.is_empty() {
            &self.host
        } else if !self.sniff_host.is_empty() {
            &self.sniff_host
        } else if !self.destination_ip.is_empty() {
            &self.destination_ip
        } else {
            &self.destination
        }
    }

    pub fn display_process(&self) -> &str {
        if !self.process.is_empty() {
            &self.process
        } else if !self.process_path.is_empty() {
            std::path::Path::new(&self.process_path)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("Unknown")
        } else {
            "System / Unknown"
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionsSnapshot {
    pub download_total: u64,
    pub upload_total: u64,
    pub connections: Vec<ConnectionItem>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RuleItem {
    pub rule_type: String,
    pub payload: String,
    pub proxy: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CustomRuleItem {
    pub id: String,
    #[serde(rename = "type")]
    pub rule_type: String,
    #[serde(default)]
    pub payload: String,
    #[serde(default)]
    pub proxy: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub additional_params: Vec<String>,
    #[serde(default)]
    pub position: Option<String>, // "top" | "bottom"
    #[serde(default)]
    pub offset: Option<usize>,
    #[serde(default)]
    pub source_rule: Option<String>,
    #[serde(default)]
    pub source_occurrence: Option<usize>,
    #[serde(default)]
    pub replacement_rule: Option<String>,
    #[serde(default)]
    pub is_deleted: bool,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub validation_error: Option<String>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionUserinfo {
    pub upload: Option<u64>,
    pub download: Option<u64>,
    pub total: Option<u64>,
    pub expire: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum QuotaHealth {
    Normal,
    Near,
    Exhausted,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionHealth {
    pub used: u64,
    pub total: u64,
    pub remaining: u64,
    pub percent: f64,
    pub quota_state: Option<QuotaHealth>,
    pub days_remaining: Option<i64>,
    pub is_expired: bool,
    pub is_expiring_soon: bool,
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
    #[serde(default)]
    pub server_interval: Option<u32>,
    pub send_hwid: Option<bool>,
    pub update_via_proxy: Option<bool>,
    pub auto_update: Option<bool>,
    #[serde(default)]
    pub custom_ua: Option<String>,
    #[serde(default, alias = "profileLogo")]
    pub logo: Option<String>,
    #[serde(default)]
    pub announce: Option<String>,
    #[serde(default)]
    pub support_url: Option<String>,
    #[serde(default)]
    pub display_mode: Option<String>, // "full" | "single"
    #[serde(default)]
    pub protocols_hidden: Option<bool>,
    #[serde(default)]
    pub device_status: Option<String>, // "limit" | "hwid"
    #[serde(default)]
    pub custom_rules: Vec<CustomRuleItem>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddProfileDto {
    pub name: Option<String>,
    pub url: Option<String>,
    #[serde(rename = "type")]
    pub profile_type: String,
    pub content: Option<String>,
    #[serde(default)]
    pub send_hwid: Option<bool>,
    #[serde(default)]
    pub update_via_proxy: Option<bool>,
    #[serde(default)]
    pub custom_ua: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceCheckContentMatcher {
    pub source: String, // "text" | "json"
    #[serde(default)]
    pub path: Option<String>,
    pub available: String,
    #[serde(default)]
    pub blocked: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceCheckTarget {
    pub id: String,
    pub name: String,
    pub url: String,
    pub expected: String,
    #[serde(default)]
    pub kind: Option<String>, // "http" | "content" | "regional"
    #[serde(default)]
    pub preset: Option<String>,
    #[serde(default)]
    pub content: Option<ServiceCheckContentMatcher>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyIpInfo {
    pub ip: String,
    #[serde(default)]
    pub country: Option<String>,
    #[serde(default)]
    pub country_code: Option<String>,
    #[serde(default)]
    pub city: Option<String>,
    #[serde(default)]
    pub region: Option<String>,
    #[serde(default)]
    pub asn: Option<String>,
    #[serde(default)]
    pub isp: Option<String>,
    #[serde(default)]
    pub org: Option<String>,
    #[serde(default)]
    pub ip_type: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceCheckResult {
    pub id: String,
    pub name: String,
    pub status: String, // "available" | "rejected" | "unreachable" | "unknown" | "blocked" | "challenged" | "restricted"
    #[serde(default)]
    pub delay: Option<u32>,
    #[serde(default)]
    pub region: Option<String>,
    #[serde(default)]
    pub http_status: Option<u16>,
    #[serde(default)]
    pub details: Option<String>,
    #[serde(default)]
    pub ip_info: Option<ProxyIpInfo>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GlobePoint {
    pub lat: f32,
    pub lon: f32,
    pub label: String,
    pub country_code: Option<String>,
    pub city: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GlobeRoute {
    pub id: String,
    pub name: String,
    pub color_index: usize,
    pub from: GlobePoint,
    pub to: GlobePoint,
    pub hops: Vec<GlobePoint>,
    pub delay: Option<u32>,
    pub active_connections: usize,
    pub is_chain_segment: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GlobeLocations {
    pub origin: Option<GlobePoint>,
    pub routes: Vec<GlobeRoute>,
    #[serde(default)]
    pub pending_nodes: Vec<String>,
    pub status_note: Option<String>, // "locating" | "originUnavailable" | "geoipUnavailable" | "direct"
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EffectiveCoreSummary {
    pub mixed_port: u16,
    pub mixed_port_source: String, // "profile" | "override" | "default"
    pub controller_port: u16,
    pub log_level: String,
    pub log_level_source: String, // "profile" | "override" | "default"
    pub mode: String,
    pub tun_enabled: bool,
    pub allow_lan: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CoreVersionInfo {
    pub installed_version: String,
    pub channel: String, // "stable" | "alpha"
    pub latest_version: Option<String>,
    pub update_available: bool,
    pub download_url: Option<String>,
    pub binary_path: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WhatsNewRelease {
    pub version: String,
    pub title: String,
    pub date: String,
    pub body: String,
    pub url: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomLocalizationPack {
    pub id: String,
    pub name: String,
    pub base_language: String, // "en" | "ru"
    pub overrides: HashMap<String, HashMap<String, String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum KernelFailureKind {
    MissingBinary,
    InvalidConfig,
    PortInUse,
    TunElevationRequired,
    TunDriverError,
    ProcessExited,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KernelFailure {
    pub kind: KernelFailureKind,
    pub message: String,
    pub details: Option<String>,
}
