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

/// Returns true only when VPN traffic is actively routed through proxies
/// (running with TUN or SysProxy, and not in Direct mode), matching classic Qzyrium-clash.
pub fn is_vpn_actively_routed(status: VpnStatusKind, mode: VpnMode) -> bool {
    matches!(status, VpnStatusKind::Tun | VpnStatusKind::SysProxy) && mode != VpnMode::Direct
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
    prev_conns: HashMap<String, (u64, u64, u64)>,
    epoch: u64,
    last_snap_up: u64,
    last_snap_down: u64,
}

/// Built-in Mihomo/Clash outbound names.
pub const BUILTIN_OUTBOUNDS: &[&str] = &["DIRECT", "REJECT", "REJECT-DROP", "PASS", "COMPATIBLE"];

/// Returns `true` if `name` matches a built-in Mihomo outbound (case-insensitively).
pub fn is_builtin_outbound(name: &str) -> bool {
    BUILTIN_OUTBOUNDS
        .iter()
        .any(|builtin| name.eq_ignore_ascii_case(builtin))
}

fn is_non_vpn_outbound(name: &str) -> bool {
    is_builtin_outbound(name) && !name.eq_ignore_ascii_case("COMPATIBLE")
}

impl TrafficAccounting {
    pub fn reset(&mut self) {
        self.total_up = 0;
        self.total_down = 0;
        self.vpn_up = 0;
        self.vpn_down = 0;
        self.prev_conns = HashMap::new();
        self.epoch = 0;
        self.last_snap_up = 0;
        self.last_snap_down = 0;
    }

    fn apply_snapshot(
        &mut self,
        upload_total: u64,
        download_total: u64,
        update_fn: impl FnOnce(&mut Self),
    ) {
        if upload_total < self.last_snap_up || download_total < self.last_snap_down {
            self.reset();
        }
        self.last_snap_up = upload_total;
        self.last_snap_down = download_total;
        update_fn(self);
        self.vpn_up = self.vpn_up.min(self.total_up);
        self.vpn_down = self.vpn_down.min(self.total_down);
    }

    pub fn update_from_snapshot(&mut self, snap: &ConnectionsSnapshot) {
        self.apply_snapshot(snap.upload_total, snap.download_total, |this| {
            this.update_from_connections(&snap.connections);
        });
    }

    pub fn update_from_usage_snapshot(&mut self, snap: &UsageSnapshot) {
        self.apply_snapshot(snap.upload_total, snap.download_total, |this| {
            if let Some(conns) = snap.connections.as_deref() {
                this.update_from_usage(conns);
            }
        });
    }

    pub fn update_from_connections(&mut self, conns: &[ConnectionItem]) {
        self.update(conns.iter().map(|c| {
            (
                c.id.as_str(),
                c.upload,
                c.download,
                c.chains.as_slice(),
                c.rule.as_str(),
            )
        }));
    }

    pub fn update_from_usage(&mut self, conns: &[ConnectionUsage]) {
        self.update(conns.iter().map(|c| {
            (
                c.id.as_str(),
                c.upload,
                c.download,
                c.chains.as_deref().unwrap_or_default(),
                c.rule.as_deref().unwrap_or_default(),
            )
        }));
    }

    fn update<'a>(
        &mut self,
        rows: impl ExactSizeIterator<Item = (&'a str, u64, u64, &'a [String], &'a str)>,
    ) {
        self.epoch = self.epoch.wrapping_add(1);
        let epoch = self.epoch;
        let row_count = rows.len();
        for (id, upload, download, chains, rule) in rows {
            let is_vpn = !chains.is_empty()
                && !is_non_vpn_outbound(rule)
                && !chains.iter().any(|ch| is_non_vpn_outbound(ch));
            let prev = match self.prev_conns.get_mut(id) {
                Some(entry) => entry,
                None => self.prev_conns.entry(id.to_owned()).or_default(),
            };
            let du = upload.saturating_sub(prev.0);
            let dd = download.saturating_sub(prev.1);
            *prev = (upload, download, epoch);
            self.total_up = self.total_up.saturating_add(du);
            self.total_down = self.total_down.saturating_add(dd);
            if is_vpn {
                self.vpn_up = self.vpn_up.saturating_add(du);
                self.vpn_down = self.vpn_down.saturating_add(dd);
            }
        }
        self.prev_conns.retain(|_, v| v.2 == epoch);
        if self.prev_conns.capacity() > 4 * row_count.max(256) {
            self.prev_conns.shrink_to_fit();
        }
    }

    pub fn runtime_vpn_delta(&self) -> u64 {
        self.vpn_up.saturating_add(self.vpn_down)
    }
}

fn opt_u32_lossy<'de, D>(deserializer: D) -> std::result::Result<Option<u32>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(Option::<i64>::deserialize(deserializer)?.and_then(|v| u32::try_from(v).ok()))
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ProxyNode {
    #[serde(deserialize_with = "null_to_default")]
    pub name: String,
    #[serde(alias = "type", deserialize_with = "null_to_default")]
    pub node_type: String,
    #[serde(deserialize_with = "opt_u32_lossy")]
    pub delay: Option<u32>,
    #[serde(deserialize_with = "null_to_default")]
    pub udp: bool,
    pub icon: Option<String>,
    #[serde(deserialize_with = "null_to_default")]
    pub hidden: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ProxyGroup {
    #[serde(deserialize_with = "null_to_default")]
    pub name: String,
    #[serde(alias = "type", deserialize_with = "null_to_default")]
    pub group_type: String,
    #[serde(deserialize_with = "null_to_default")]
    pub now: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fixed: Option<String>,
    #[serde(deserialize_with = "null_to_default")]
    pub all: Vec<String>,
    pub icon: Option<String>,
    #[serde(deserialize_with = "null_to_default")]
    pub hidden: bool,
}

/// Returns `true` for manual `Selector` proxy groups (`Selector` / `select`).
pub fn is_selector_group(group_type: &str) -> bool {
    matches!(
        group_type.trim().to_ascii_lowercase().as_str(),
        "selector" | "select"
    )
}

/// Returns `true` for automatic groups that support Mihomo's manual `fixed` override
/// (`PUT /proxies/{group}` to pin, `DELETE /proxies/{group}` to return to auto).
pub fn is_manual_override_group(group_type: &str) -> bool {
    matches!(
        group_type.trim().to_ascii_lowercase().as_str(),
        "fallback" | "urltest" | "url-test"
    )
}

/// Returns `true` if the user can manually select a node in this proxy group
/// (`Selector` switches directly; `Fallback` and `URLTest` set Mihomo's `fixed` override).
pub fn is_manually_selectable_group(group_type: &str) -> bool {
    is_selector_group(group_type) || is_manual_override_group(group_type)
}

/// Stable priority tier for ordering and resolving primary proxy groups:
/// `Selector` (0) > `Fallback` (1) > `URLTest`/auto/other (2) > `GLOBAL` (3).
pub fn proxy_group_priority_tier(group: &ProxyGroup) -> u8 {
    if group.name.eq_ignore_ascii_case("GLOBAL") {
        return 3;
    }
    if is_selector_group(&group.group_type) {
        0
    } else if group.group_type.trim().eq_ignore_ascii_case("fallback") {
        1
    } else {
        2
    }
}

/// Reorder proxy groups to match the exact `proxy-groups:` declaration order from the active
/// profile YAML, preserving relative order for any groups not listed (such as synthetic `GLOBAL`).
pub fn order_proxy_groups_by_profile(groups: &mut [ProxyGroup], profile_order: &[String]) {
    if profile_order.is_empty() || groups.len() <= 1 {
        return;
    }
    let mut index_by_name: HashMap<&str, usize> = HashMap::with_capacity(profile_order.len());
    for (idx, name) in profile_order.iter().enumerate() {
        index_by_name.entry(name.as_str()).or_insert(idx);
    }
    groups.sort_by_key(|g| {
        if g.name.eq_ignore_ascii_case("GLOBAL") {
            usize::MAX
        } else {
            index_by_name
                .get(g.name.as_str())
                .copied()
                .unwrap_or(usize::MAX - 1)
        }
    });
}

/// Resolve the primary proxy group for the current routing mode:
/// - In `Global` mode, prefers `GLOBAL`.
/// - Otherwise picks the first visible non-builtin group with the highest priority tier
///   (`Selector` > `Fallback` > `URLTest`/auto), falling back to the first available group.
pub fn resolve_primary_proxy_group(groups: &[ProxyGroup], mode: VpnMode) -> Option<&ProxyGroup> {
    if mode == VpnMode::Global {
        if let Some(global) = groups
            .iter()
            .find(|g| g.name.eq_ignore_ascii_case("GLOBAL"))
        {
            return Some(global);
        }
    }
    groups
        .iter()
        .filter(|g| {
            !g.hidden
                && !g.name.eq_ignore_ascii_case("GLOBAL")
                && !g.name.eq_ignore_ascii_case("DIRECT")
                && !g.name.eq_ignore_ascii_case("REJECT")
        })
        .min_by_key(|g| proxy_group_priority_tier(g))
        .or_else(|| groups.iter().find(|g| !g.hidden))
        .or_else(|| groups.first())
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

/// Dashboard polling skips process, endpoint, rule and other detail fields.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct UsageSnapshot {
    pub download_total: u64,
    pub upload_total: u64,
    pub connections: Option<Vec<ConnectionUsage>>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct ConnectionUsage {
    pub id: String,
    pub upload: u64,
    pub download: u64,
    pub chains: Option<Vec<String>>,
    pub rule: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionsSnapshot {
    pub download_total: u64,
    pub upload_total: u64,
    pub connections: Vec<ConnectionItem>,
}

pub(crate) fn null_to_default<'de, D, T>(deserializer: D) -> std::result::Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RuleItem {
    #[serde(alias = "type", deserialize_with = "null_to_default")]
    pub rule_type: String,
    #[serde(deserialize_with = "null_to_default")]
    pub payload: String,
    #[serde(deserialize_with = "null_to_default")]
    pub proxy: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CustomRuleItem {
    #[serde(default)]
    pub id: String,
    #[serde(rename = "type", alias = "ruleType")]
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_source: Option<String>, // "manual" | "subscription" | "fallback"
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
    #[serde(
        default,
        alias = "profileBackground",
        skip_serializing_if = "Option::is_none"
    )]
    pub background: Option<String>,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>, // "http" | "content" | "regional"
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<ServiceCheckContentMatcher>,
}

impl ServiceCheckTarget {
    pub fn http(id: &str, name: &str, url: &str, expected: &str) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            url: url.into(),
            expected: expected.into(),
            kind: Some("http".into()),
            preset: None,
            content: None,
        }
    }

    pub fn regional(id: &str, name: &str, url: &str, expected: &str) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            url: url.into(),
            expected: expected.into(),
            kind: Some("regional".into()),
            preset: Some(id.into()),
            content: None,
        }
    }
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

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GlobePoint {
    #[serde(default)]
    pub lat: f32,
    #[serde(default)]
    pub lon: f32,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub country_code: Option<String>,
    #[serde(default)]
    pub city: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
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

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direct_probe_port: Option<u16>,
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
    pub previous_version: Option<String>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomLocalizationPack {
    pub id: String,
    pub name: String,
    pub base_language: String, // "en" | "ru"
    #[serde(default)]
    pub locale: String,
    #[serde(rename = "messages", alias = "overrides")]
    pub overrides: HashMap<String, HashMap<String, LocalizationMessage>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum LocalizationMessage {
    Text(String),
    Plural(HashMap<String, String>),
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

#[cfg(test)]
mod accounting_tests {
    use super::*;

    #[test]
    fn traffic_accounting_epoch_handles_disappearing_and_reappearing_ids() {
        let mut acc = TrafficAccounting::default();
        let vpn_chain = vec!["PROXY".to_string(), "US-Node".to_string()];

        acc.update_from_usage(&[ConnectionUsage {
            id: "c1".into(),
            upload: 100,
            download: 200,
            chains: Some(vpn_chain.clone()),
            rule: Some("MATCH".into()),
        }]);
        assert_eq!(
            (acc.total_up, acc.total_down, acc.vpn_up, acc.vpn_down),
            (100, 200, 100, 200)
        );

        // Disappear
        acc.update_from_usage(&[]);
        assert!(acc.prev_conns.is_empty());

        // Reappear with smaller counter -> treated as fresh connection (full delta counted)
        acc.update_from_usage(&[ConnectionUsage {
            id: "c1".into(),
            upload: 30,
            download: 40,
            chains: Some(vpn_chain),
            rule: Some("MATCH".into()),
        }]);
        assert_eq!(
            (acc.total_up, acc.total_down, acc.vpn_up, acc.vpn_down),
            (130, 240, 130, 240)
        );
    }
}
