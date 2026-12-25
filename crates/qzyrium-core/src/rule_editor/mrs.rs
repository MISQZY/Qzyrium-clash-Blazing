//! Offline Mihomo rule-provider loader supporting `.mrs` v1 (zstd-compressed DomainSet LOUDS trie
//! and IPCIDR range set), YAML/text classical/domain/ipcidr files, inline `rule-providers:`,
//! and optional local `Country.mmdb` GeoIP lookup.

use super::matcher::{eval_rule_with_providers, NormalizedQuery};
use super::parser::{split_rule_fields, split_rule_line};
use crate::atomic::resolve_safe_provider_path;
use crate::config_builder::parse_yaml_to_json;
use serde_json::Value as JsonValue;
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::Path;

const MRS_MAGIC: &[u8; 4] = b"MRS\x01";
const MRS_BEHAVIOR_DOMAIN: u8 = 0;
const MRS_BEHAVIOR_IPCIDR: u8 = 1;
const MRS_INNER_VERSION: u8 = 1;
const MAX_MRS_DECOMPRESSED_BYTES: usize = 32 * 1024 * 1024;
const MAX_TEXT_PROVIDER_BYTES: usize = 16 * 1024 * 1024;
const MAX_TOTAL_PROVIDER_BYTES: usize = 64 * 1024 * 1024;

/// Succinct LOUDS trie backing a Mihomo `.mrs` domain rule-set (`behavior == 0`).
#[derive(Debug, Clone)]
pub struct MrsDomainSet {
    leaves: Vec<u64>,
    label_bitmap: Vec<u64>,
    lb_rank: Vec<u32>,
    labels: Vec<u8>,
}

impl MrsDomainSet {
    fn from_payload(data: &[u8], pos: &mut usize) -> Option<Self> {
        let ver = *data.get(*pos)?;
        *pos += 1;
        if ver != MRS_INNER_VERSION {
            return None;
        }
        let leaves_len = usize::try_from(read_i64_be(data, pos)?).ok()?;
        let leaves = read_u64_be_vec(data, pos, leaves_len)?;
        let lb_len = usize::try_from(read_i64_be(data, pos)?).ok()?;
        let label_bitmap = read_u64_be_vec(data, pos, lb_len)?;
        let labels_len = usize::try_from(read_i64_be(data, pos)?).ok()?;
        if labels_len > data.len().saturating_sub(*pos) {
            return None;
        }
        let labels = data[*pos..*pos + labels_len].to_vec();
        *pos += labels_len;

        let mut lb_rank = Vec::with_capacity(label_bitmap.len() + 1);
        lb_rank.push(0);
        let mut acc = 0u32;
        for &word in &label_bitmap {
            acc = acc.saturating_add(word.count_ones());
            lb_rank.push(acc);
        }

        Some(Self {
            leaves,
            label_bitmap,
            lb_rank,
            labels,
        })
    }

    #[inline]
    fn get_leaf(&self, node_id: usize) -> bool {
        let w = node_id >> 6;
        self.leaves
            .get(w)
            .is_some_and(|word| (word & (1u64 << (node_id & 63))) != 0)
    }

    fn select1_lb(&self, k: usize) -> Option<usize> {
        let target = u32::try_from(k.checked_add(1)?).ok()?;
        let (mut lo, mut hi) = (0usize, self.label_bitmap.len().checked_sub(1)?);
        while lo < hi {
            let mid = (lo + hi) / 2;
            if self.lb_rank[mid + 1] < target {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        let mut rem = target.checked_sub(self.lb_rank[lo])?;
        if rem == 0 {
            return None;
        }
        let word = self.label_bitmap[lo];
        for bit in 0..64usize {
            if (word & (1u64 << bit)) != 0 {
                rem -= 1;
                if rem == 0 {
                    return Some((lo << 6) + bit);
                }
            }
        }
        None
    }

    fn children_range(&self, node_id: usize) -> Option<(usize, usize)> {
        let start = if node_id == 0 {
            0
        } else {
            self.select1_lb(node_id - 1)?
                .checked_add(1)?
                .checked_sub(node_id)?
        };
        let end = self.select1_lb(node_id)?.checked_sub(node_id)?;
        if start > end || end > self.labels.len() {
            return None;
        }
        Some((start, end))
    }

    fn find_child(&self, node_id: usize, byte_val: u8) -> Option<usize> {
        let (mut lo, mut hi) = self.children_range(node_id)?;
        while lo < hi {
            let mid = (lo + hi) / 2;
            let c = self.labels[mid];
            if c < byte_val {
                lo = mid + 1;
            } else if c > byte_val {
                hi = mid;
            } else {
                return Some(mid + 1);
            }
        }
        None
    }

    fn match_rev(&self, nid: usize, rev: &[u8], pos: usize) -> bool {
        if pos == rev.len() {
            if self.get_leaf(nid) {
                return true;
            }
            if let Some(dot) = self.find_child(nid, b'.') {
                if let Some(plus) = self.find_child(dot, b'+') {
                    if self.get_leaf(plus) {
                        return true;
                    }
                }
            }
            return false;
        }
        let ch = rev[pos];
        if ch == b'.' {
            if let Some(dot) = self.find_child(nid, b'.') {
                if let Some(plus) = self.find_child(dot, b'+') {
                    if self.get_leaf(plus) {
                        return true;
                    }
                }
                if let Some(star) = self.find_child(dot, b'*') {
                    match rev[pos + 1..].iter().position(|&b| b == b'.') {
                        None => {
                            if self.get_leaf(star) {
                                return true;
                            }
                        }
                        Some(rel) => {
                            if self.match_rev(star, rev, pos + 1 + rel) {
                                return true;
                            }
                        }
                    }
                }
                if self.match_rev(dot, rev, pos + 1) {
                    return true;
                }
            }
            return false;
        }
        self.find_child(nid, ch)
            .is_some_and(|nxt| self.match_rev(nxt, rev, pos + 1))
    }

    /// Returns true if `domain` (case-insensitive, trailing `.` ignored) matches this trie.
    pub fn matches(&self, domain: &str) -> bool {
        let trimmed = domain.trim().trim_end_matches('.');
        if trimmed.is_empty() || trimmed.len() > 253 || !trimmed.is_ascii() {
            return false;
        }
        let mut rev = trimmed.as_bytes().to_vec();
        rev.reverse();
        for b in &mut rev {
            *b = b.to_ascii_lowercase();
        }
        self.match_rev(0, &rev, 0)
    }
}

/// Sorted inclusive 128-bit IPv6-mapped range set backing a Mihomo `.mrs` IPCIDR rule-set (`behavior == 1`).
#[derive(Debug, Clone)]
pub struct MrsIpCidrSet {
    ranges: Vec<(u128, u128)>,
}

impl MrsIpCidrSet {
    fn normalize_ranges(mut ranges: Vec<(u128, u128)>) -> Vec<(u128, u128)> {
        ranges.retain(|&(from, to)| from <= to);
        if ranges.len() <= 1 {
            return ranges;
        }
        ranges.sort_unstable_by_key(|&(from, to)| (from, to));
        let mut merged: Vec<(u128, u128)> = Vec::with_capacity(ranges.len());
        for (from, to) in ranges {
            if let Some(last) = merged.last_mut() {
                if from <= last.1.saturating_add(1) {
                    if to > last.1 {
                        last.1 = to;
                    }
                    continue;
                }
            }
            merged.push((from, to));
        }
        merged
    }

    fn from_payload(data: &[u8], pos: &mut usize) -> Option<Self> {
        let ver = *data.get(*pos)?;
        *pos += 1;
        if ver != MRS_INNER_VERSION {
            return None;
        }
        let len = usize::try_from(read_i64_be(data, pos)?).ok()?;
        let bytes_needed = len.checked_mul(32)?;
        if bytes_needed > data.len().saturating_sub(*pos) {
            return None;
        }
        let mut ranges = Vec::with_capacity(len);
        for _ in 0..len {
            let from = u128::from_be_bytes(data[*pos..*pos + 16].try_into().ok()?);
            let to = u128::from_be_bytes(data[*pos + 16..*pos + 32].try_into().ok()?);
            *pos += 32;
            ranges.push((from, to));
        }
        Some(Self {
            ranges: Self::normalize_ranges(ranges),
        })
    }

    fn from_cidrs(cidrs: &[String]) -> Self {
        let mut ranges = Vec::with_capacity(cidrs.len());
        for raw in cidrs {
            if let Some(pair) = parse_cidr_to_u128_range(raw) {
                ranges.push(pair);
            }
        }
        Self {
            ranges: Self::normalize_ranges(ranges),
        }
    }

    pub fn matches(&self, ip: IpAddr) -> bool {
        let key = ip_to_u128_mapped(ip);
        let idx = self.ranges.partition_point(|r| r.0 <= key);
        idx > 0 && key <= self.ranges[idx - 1].1
    }
}

#[derive(Debug, Clone)]
enum DomainProvider {
    Mrs(MrsDomainSet),
    Patterns(Vec<String>),
}

impl DomainProvider {
    fn matches(&self, domain: &str) -> bool {
        match self {
            Self::Mrs(trie) => trie.matches(domain),
            Self::Patterns(list) => list.iter().any(|pat| match_domain_pattern(domain, pat)),
        }
    }
}

#[derive(Debug, Clone)]
enum RuleProviderSet {
    Domain(DomainProvider),
    IpCidr(MrsIpCidrSet),
    Classical(Vec<(String, String)>),
}

/// Index of loaded Mihomo rule-providers (`.mrs`, `.yaml`, `.txt`, and `inline`) plus optional
/// local `Country.mmdb` for offline `GEOIP` matching.
#[derive(Default)]
pub struct RuleProviderIndex {
    providers: HashMap<String, RuleProviderSet>,
    no_resolve_rule_sets: HashSet<String>,
    no_resolve_geoip: HashSet<String>,
    no_resolve_ipcidrs: HashSet<String>,
    #[cfg(feature = "geo-mmdb")]
    geoip: Option<std::sync::Arc<crate::geo::LocalGeoIp>>,
}

impl RuleProviderIndex {
    /// Load all `rule-providers:` referenced by `run_dir/config.yaml` (or `fallback_profile_yaml`
    /// if `config.yaml` does not exist yet), plus optional `Country.mmdb` in `run_dir`.
    pub fn load_from_run_dir(run_dir: &Path, fallback_profile_yaml: Option<&str>) -> Self {
        Self::load_from_run_dir_with_mode(run_dir, fallback_profile_yaml, true)
    }

    /// Same as [`load_from_run_dir`], but skips stale `run_dir/config.yaml` when `use_run_config` is `false`.
    pub fn load_from_run_dir_with_mode(
        run_dir: &Path,
        fallback_profile_yaml: Option<&str>,
        use_run_config: bool,
    ) -> Self {
        let mut index = Self::default();

        #[cfg(feature = "geo-mmdb")]
        {
            let mmdb = run_dir.join("Country.mmdb");
            let alt = run_dir.join("country.mmdb");
            let path = if mmdb.is_file() {
                Some(mmdb)
            } else if alt.is_file() {
                Some(alt)
            } else {
                None
            };
            if let Some(p) = path {
                let geo = crate::geo::LocalGeoIp::open_cached(&p);
                if geo.is_available() {
                    index.geoip = Some(geo);
                }
            }
        }

        let yaml_text = if use_run_config {
            let cfg_path = run_dir.join("config.yaml");
            std::fs::read_to_string(&cfg_path)
                .ok()
                .or_else(|| fallback_profile_yaml.map(ToOwned::to_owned))
        } else {
            fallback_profile_yaml.map(ToOwned::to_owned)
        };
        let Some(yaml) = yaml_text else {
            return index;
        };
        index.load_providers_from_yaml(&yaml, run_dir);
        index
    }

    /// Parse `rule-providers:` and `no-resolve` flags from `rules:` in `yaml`,
    /// loading referenced local files relative to `base_dir` within an aggregate memory budget.
    pub fn load_providers_from_yaml(&mut self, yaml: &str, base_dir: &Path) {
        let Ok(doc) = parse_yaml_to_json(yaml) else {
            return;
        };
        let mut total_bytes = 0usize;
        if let Some(map) = doc.get("rule-providers").and_then(|v| v.as_object()) {
            for (k, spec) in map {
                if total_bytes >= MAX_TOTAL_PROVIDER_BYTES {
                    break;
                }
                let Some(spec_map) = spec.as_object() else {
                    continue;
                };
                if let Some((provider, used_bytes)) = load_single_provider_budgeted(
                    spec_map,
                    base_dir,
                    MAX_TOTAL_PROVIDER_BYTES - total_bytes,
                ) {
                    total_bytes = total_bytes.saturating_add(used_bytes);
                    self.providers.insert(k.to_string(), provider);
                }
            }
        }
        if let Some(rules_seq) = doc.get("rules").and_then(|v| v.as_array()) {
            for entry in rules_seq {
                let Some(line) = entry.as_str() else {
                    continue;
                };
                let parts = split_rule_fields(line.trim());
                if parts.len() >= 4
                    && parts[3..]
                        .iter()
                        .any(|p| p.trim().eq_ignore_ascii_case("no-resolve"))
                {
                    let rt = super::matcher::normalize_rule_type(parts[0].trim());
                    let payload = parts[1].trim();
                    match rt.as_str() {
                        "RULESET" => {
                            self.no_resolve_rule_sets.insert(payload.to_string());
                        }
                        "GEOIP" => {
                            self.no_resolve_geoip.insert(payload.to_ascii_lowercase());
                        }
                        "IPCIDR" | "IPCIDR6" => {
                            self.no_resolve_ipcidrs.insert(payload.to_string());
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    pub(super) fn is_no_resolve_ipcidr(&self, cidr: &str) -> bool {
        self.no_resolve_ipcidrs.contains(cidr.trim())
    }

    /// Number of successfully loaded rule-providers.
    pub fn provider_count(&self) -> usize {
        self.providers.len()
    }

    /// Test-friendly helper to register an inline provider directly without touching disk.
    #[cfg(test)]
    pub(crate) fn insert_inline_domain(&mut self, name: impl Into<String>, patterns: Vec<String>) {
        self.providers.insert(
            name.into(),
            RuleProviderSet::Domain(DomainProvider::Patterns(patterns)),
        );
    }

    #[cfg(test)]
    pub(crate) fn insert_inline_ipcidr(&mut self, name: impl Into<String>, cidrs: Vec<String>) {
        self.providers.insert(
            name.into(),
            RuleProviderSet::IpCidr(MrsIpCidrSet::from_cidrs(&cidrs)),
        );
    }

    #[cfg(test)]
    pub(crate) fn insert_inline_classical(
        &mut self,
        name: impl Into<String>,
        entries: Vec<(String, String)>,
    ) {
        self.providers
            .insert(name.into(), RuleProviderSet::Classical(entries));
    }

    /// Evaluate a `RULE-SET` against `query`.
    /// Returns `Some(true|false)` when the provider is loaded, or `None` if unavailable.
    pub(super) fn eval_rule_set(
        &self,
        name: &str,
        no_resolve: bool,
        query: &NormalizedQuery<'_>,
        depth: usize,
    ) -> Option<bool> {
        let provider = self.providers.get(name.trim())?;
        match provider {
            RuleProviderSet::Domain(dom) => {
                if query.domain.is_empty() {
                    Some(false)
                } else {
                    Some(dom.matches(&query.domain))
                }
            }
            RuleProviderSet::IpCidr(set) => match query.target_ip {
                Some(ip) => Some(set.matches(ip)),
                None => {
                    let effective_no_resolve =
                        no_resolve || self.no_resolve_rule_sets.contains(name.trim());
                    if effective_no_resolve {
                        Some(false)
                    } else {
                        // Without DNS resolution, an IP-CIDR set cannot confirm a domain match.
                        // Return `None` only when not `no-resolve` so users see the note on
                        // domain-only queries.
                        None
                    }
                }
            },
            RuleProviderSet::Classical(entries) => {
                let mut has_unknown = false;
                for (rt, payload) in entries {
                    match eval_rule_with_providers(rt, payload, query, Some(self), depth + 1) {
                        Some(true) => return Some(true),
                        Some(false) => {}
                        None => has_unknown = true,
                    }
                }
                if has_unknown {
                    None
                } else {
                    Some(false)
                }
            }
        }
    }

    /// Evaluate a `GEOIP` rule against `query.target_ip` using local `Country.mmdb` if available.
    pub(super) fn eval_geoip(
        &self,
        code: &str,
        no_resolve: bool,
        query: &NormalizedQuery<'_>,
    ) -> Option<bool> {
        let target_code = code.trim();
        if target_code.is_empty() {
            return Some(false);
        }
        let Some(ip) = query.target_ip else {
            let effective_no_resolve = no_resolve
                || self
                    .no_resolve_geoip
                    .contains(&target_code.to_ascii_lowercase());
            return if effective_no_resolve {
                Some(false)
            } else {
                None
            };
        };
        if target_code.eq_ignore_ascii_case("LAN") || target_code.eq_ignore_ascii_case("PRIVATE") {
            return Some(crate::net::is_blocked_ip(ip));
        }
        #[cfg(feature = "geo-mmdb")]
        {
            if let Some(ref geo) = self.geoip {
                return Some(
                    geo.lookup_country_code(ip)
                        .is_some_and(|cc| cc.eq_ignore_ascii_case(target_code)),
                );
            }
        }
        None
    }
}

/// Parse a raw zstd-compressed Mihomo `.mrs` v1 rule-set from bytes, returning the decoded
/// behavior, rule data, and decompressed byte length.
pub fn parse_mrs_bytes_with_limit(
    compressed: &[u8],
    max_decompressed: usize,
) -> Option<(MrsBehavior, MrsRuleData, usize)> {
    let mut decoder = ruzstd::decoding::StreamingDecoder::new(compressed).ok()?;
    let mut raw = Vec::new();
    let mut buf = [0u8; 32 * 1024];
    loop {
        let n = decoder.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        if raw.len().saturating_add(n) > max_decompressed {
            return None;
        }
        raw.extend_from_slice(&buf[..n]);
    }
    let decompressed_len = raw.len();
    if raw.len() < 22 || &raw[..4] != MRS_MAGIC {
        return None;
    }
    let mut pos = 4usize;
    let behavior_byte = raw[pos];
    pos += 1;
    let _count = read_i64_be(&raw, &mut pos)?;
    let extra_len = usize::try_from(read_i64_be(&raw, &mut pos)?).ok()?;
    if extra_len > raw.len().saturating_sub(pos) {
        return None;
    }
    pos += extra_len;

    match behavior_byte {
        MRS_BEHAVIOR_DOMAIN => {
            let trie = MrsDomainSet::from_payload(&raw, &mut pos)?;
            Some((
                MrsBehavior::Domain,
                MrsRuleData::Domain(trie),
                decompressed_len,
            ))
        }
        MRS_BEHAVIOR_IPCIDR => {
            let set = MrsIpCidrSet::from_payload(&raw, &mut pos)?;
            Some((
                MrsBehavior::IpCidr,
                MrsRuleData::IpCidr(set),
                decompressed_len,
            ))
        }
        _ => None,
    }
}

/// Parse a raw zstd-compressed Mihomo `.mrs` v1 rule-set from bytes.
pub fn parse_mrs_bytes(compressed: &[u8]) -> Option<(MrsBehavior, MrsRuleData)> {
    let (behavior, data, _) = parse_mrs_bytes_with_limit(compressed, MAX_MRS_DECOMPRESSED_BYTES)?;
    Some((behavior, data))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MrsBehavior {
    Domain,
    IpCidr,
}

#[derive(Debug, Clone)]
pub enum MrsRuleData {
    Domain(MrsDomainSet),
    IpCidr(MrsIpCidrSet),
}

fn read_file_bounded(path: &Path, max_bytes: usize) -> Option<Vec<u8>> {
    let file = std::fs::File::open(path).ok()?;
    let limit = (max_bytes as u64).saturating_add(1);
    let mut buf = Vec::new();
    file.take(limit).read_to_end(&mut buf).ok()?;
    if buf.len() > max_bytes {
        return None;
    }
    Some(buf)
}

fn load_single_provider_budgeted(
    spec: &serde_json::Map<String, JsonValue>,
    base_dir: &Path,
    remaining_budget: usize,
) -> Option<(RuleProviderSet, usize)> {
    let ptype = spec
        .get("type")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let behavior = spec
        .get("behavior")
        .and_then(|v| v.as_str())
        .unwrap_or("classical")
        .to_ascii_lowercase();

    if ptype == "inline" {
        let seq = spec.get("payload")?.as_array()?;
        let items: Vec<String> = seq
            .iter()
            .filter_map(|v| v.as_str().map(str::trim).filter(|s| !s.is_empty()))
            .map(ToOwned::to_owned)
            .collect();
        let approx_bytes: usize = items.iter().map(|s| s.len() + 24).sum();
        if approx_bytes > remaining_budget {
            return None;
        }
        return Some((build_text_provider(&behavior, items), approx_bytes));
    }

    let raw_path = spec.get("path").and_then(|v| v.as_str())?;
    let resolved = resolve_safe_provider_path(base_dir, raw_path)?;
    if !resolved.is_file() {
        return None;
    }

    let format = spec
        .get("format")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let is_mrs = format == "mrs"
        || resolved
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("mrs"));

    if is_mrs {
        let cap = MAX_MRS_DECOMPRESSED_BYTES.min(remaining_budget);
        let bytes = read_file_bounded(&resolved, cap)?;
        let (_, parsed, decompressed_len) = parse_mrs_bytes_with_limit(&bytes, cap)?;
        let set = match parsed {
            MrsRuleData::Domain(trie) => RuleProviderSet::Domain(DomainProvider::Mrs(trie)),
            MrsRuleData::IpCidr(set) => RuleProviderSet::IpCidr(set),
        };
        return Some((set, decompressed_len.max(bytes.len())));
    }

    let cap = MAX_TEXT_PROVIDER_BYTES.min(remaining_budget);
    let raw_bytes = read_file_bounded(&resolved, cap)?;
    let used = raw_bytes.len();
    let text = String::from_utf8(raw_bytes).ok()?;
    let is_text_fmt = format == "text"
        || resolved
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("txt"));
    let items = if is_text_fmt {
        text.lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(ToOwned::to_owned)
            .collect()
    } else if let Ok(JsonValue::Object(m)) = parse_yaml_to_json(&text) {
        let seq = m.get("payload")?.as_array()?;
        seq.iter()
            .filter_map(|v| v.as_str().map(str::trim).filter(|s| !s.is_empty()))
            .map(ToOwned::to_owned)
            .collect()
    } else {
        return None;
    };

    Some((build_text_provider(&behavior, items), used))
}

fn build_text_provider(behavior: &str, items: Vec<String>) -> RuleProviderSet {
    match behavior {
        "domain" => RuleProviderSet::Domain(DomainProvider::Patterns(items)),
        "ipcidr" => RuleProviderSet::IpCidr(MrsIpCidrSet::from_cidrs(&items)),
        _ => {
            let parsed = items
                .into_iter()
                .filter_map(|line| {
                    let parts = split_rule_line(&line);
                    if parts.len() < 2 {
                        return None;
                    }
                    let rt = super::matcher::normalize_rule_type(parts[0].trim());
                    let mut payload = parts[1].trim().to_string();
                    if parts[2..]
                        .iter()
                        .any(|p| p.trim().eq_ignore_ascii_case("no-resolve"))
                    {
                        payload.push_str(",no-resolve");
                    }
                    Some((rt, payload))
                })
                .collect();
            RuleProviderSet::Classical(parsed)
        }
    }
}

fn match_domain_pattern(domain: &str, raw_pattern: &str) -> bool {
    let pat = raw_pattern
        .trim()
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if pat.is_empty() || domain.is_empty() {
        return false;
    }
    if let Some(suffix) = pat.strip_prefix("+.") {
        return domain == suffix
            || domain
                .strip_suffix(suffix)
                .is_some_and(|pre| pre.ends_with('.'));
    }
    if let Some(rest) = pat.strip_prefix("*.") {
        if let Some(pre) = domain.strip_suffix(rest).and_then(|s| s.strip_suffix('.')) {
            return !pre.is_empty() && !pre.contains('.');
        }
        return false;
    }
    if let Some(suffix) = pat.strip_prefix('.') {
        return domain
            .strip_suffix(suffix)
            .is_some_and(|pre| !pre.is_empty() && pre.ends_with('.'));
    }
    domain == pat
}

#[inline]
fn ip_to_u128_mapped(ip: IpAddr) -> u128 {
    match ip {
        IpAddr::V4(v4) => u128::from(v4.to_ipv6_mapped()),
        IpAddr::V6(v6) => u128::from(v6),
    }
}

fn parse_cidr_to_u128_range(raw: &str) -> Option<(u128, u128)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (addr_s, prefix_opt) = match trimmed.split_once('/') {
        Some((a, p)) => (a.trim(), Some(p.trim())),
        None => (trimmed, None),
    };
    if let Ok(v4) = addr_s.parse::<Ipv4Addr>() {
        let bits = match prefix_opt {
            Some(p) => p.parse::<u8>().ok()?,
            None => 32,
        };
        if bits > 32 {
            return None;
        }
        let mask = if bits == 0 {
            0u32
        } else {
            u32::MAX << (32 - bits)
        };
        let start = u32::from(v4) & mask;
        let end = start | !mask;
        return Some((
            ip_to_u128_mapped(IpAddr::V4(Ipv4Addr::from(start))),
            ip_to_u128_mapped(IpAddr::V4(Ipv4Addr::from(end))),
        ));
    }
    if let Ok(v6) = addr_s.parse::<Ipv6Addr>() {
        let bits = match prefix_opt {
            Some(p) => p.parse::<u8>().ok()?,
            None => 128,
        };
        if bits > 128 {
            return None;
        }
        let mask = if bits == 0 {
            0u128
        } else {
            u128::MAX << (128 - bits)
        };
        let start = u128::from(v6) & mask;
        let end = start | !mask;
        return Some((start, end));
    }
    None
}

fn read_i64_be(data: &[u8], pos: &mut usize) -> Option<i64> {
    let bytes: [u8; 8] = data.get(*pos..*pos + 8)?.try_into().ok()?;
    *pos += 8;
    let v = i64::from_be_bytes(bytes);
    (v >= 0).then_some(v)
}

fn read_u64_be_vec(data: &[u8], pos: &mut usize, count: usize) -> Option<Vec<u64>> {
    let bytes_needed = count.checked_mul(8)?;
    if bytes_needed > data.len().saturating_sub(*pos) {
        return None;
    }
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let word = u64::from_be_bytes(data[*pos..*pos + 8].try_into().ok()?);
        *pos += 8;
        out.push(word);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rule_editor::{match_rules_with_providers, parse_match_target};
    use crate::RuleItem;

    #[test]
    fn inherits_no_resolve_from_yaml_for_live_rules_without_suffix() {
        let yaml = r#"
rule-providers:
  private-ips:
    type: inline
    behavior: ipcidr
    payload:
      - 10.0.0.0/8
      - 192.168.0.0/16
rules:
  - RULE-SET,private-ips,DIRECT,no-resolve
  - GEOIP,LAN,DIRECT,no-resolve
  - IP-CIDR,172.16.0.0/12,DIRECT,no-resolve
  - DOMAIN-SUFFIX,telegram.com,VPN
"#;
        let mut index = RuleProviderIndex::default();
        index.load_providers_from_yaml(yaml, Path::new("."));

        // Live Mihomo `/rules` omits `,no-resolve` from rule payloads.
        let live_rules = vec![
            RuleItem {
                rule_type: "RuleSet".to_string(),
                payload: "private-ips".to_string(),
                proxy: "DIRECT".to_string(),
            },
            RuleItem {
                rule_type: "GeoIP".to_string(),
                payload: "LAN".to_string(),
                proxy: "DIRECT".to_string(),
            },
            RuleItem {
                rule_type: "IPCIDR".to_string(),
                payload: "172.16.0.0/12".to_string(),
                proxy: "DIRECT".to_string(),
            },
            RuleItem {
                rule_type: "DomainSuffix".to_string(),
                payload: "telegram.com".to_string(),
                proxy: "VPN".to_string(),
            },
        ];

        let query = parse_match_target("telegram.com");
        let res = match_rules_with_providers(&live_rules, &query, Some(&index))
            .expect("should match DOMAIN-SUFFIX rule");
        assert_eq!(res.rule_index, 3);
        assert_eq!(res.proxy, "VPN");
        assert_eq!(res.skipped_dynamic_rules, 0);
    }

    #[test]
    fn ipcidr_merges_overlapping_ipv6_and_adjacent_ranges_without_cutoff() {
        let set = MrsIpCidrSet::from_cidrs(&[
            "2000::/3".into(),
            "2400:1234::/64".into(),
            "2606:4700::/32".into(),
            "2800::/16".into(),
            "10.0.0.0/25".into(),
            "10.0.0.128/25".into(),
            "ffff:ffff:ffff:ffff:ffff:ffff:ffff:fffe/128".into(),
            "ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff/128".into(),
        ]);
        // Overlapping IPv6 ranges merge to 1, adjacent IPv4 /25s merge to 1,
        // adjacent u128::MAX boundary IPv6 /128s merge to 1.
        assert_eq!(set.ranges.len(), 3);
        // Far past any narrower range inside 2000::/3 (distance >> 1 << 48).
        assert!(set.matches("3ffe:abcd::1".parse().unwrap()));
        assert!(set.matches("2400:1234::5".parse().unwrap()));
        assert!(set.matches("2606:4700::1111".parse().unwrap()));
        assert!(!set.matches("1fff::1".parse().unwrap()));
        assert!(!set.matches("4000::1".parse().unwrap()));
        assert!(set.matches("10.0.0.127".parse().unwrap()));
        assert!(set.matches("10.0.0.128".parse().unwrap()));
        assert!(set.matches("ffff:ffff:ffff:ffff:ffff:ffff:ffff:fffe".parse().unwrap()));
        assert!(set.matches("ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff".parse().unwrap()));
    }

    #[test]
    fn inherits_no_resolve_before_src_and_preserves_classical_no_resolve() {
        let yaml = r#"
rule-providers:
  classical-mixed:
    type: inline
    behavior: classical
    payload:
      - IP-CIDR,198.51.100.0/24,no-resolve,src
      - PROCESS-NAME-REGEX,(?i)myproc
rules:
  - IP-CIDR,172.16.0.0/12,DIRECT,no-resolve,src
  - DOMAIN-SUFFIX,example.org,VPN
"#;
        let mut index = RuleProviderIndex::default();
        index.load_providers_from_yaml(yaml, Path::new("."));
        assert!(index.is_no_resolve_ipcidr("172.16.0.0/12"));

        let rules = vec![
            RuleItem {
                rule_type: "RuleSet".to_string(),
                payload: "classical-mixed".to_string(),
                proxy: "MIX".to_string(),
            },
            RuleItem {
                rule_type: "IPCIDR".to_string(),
                payload: "172.16.0.0/12".to_string(),
                proxy: "DIRECT".to_string(),
            },
            RuleItem {
                rule_type: "DomainSuffix".to_string(),
                payload: "example.org".to_string(),
                proxy: "VPN".to_string(),
            },
        ];

        let query = parse_match_target("example.org");
        let res = match_rules_with_providers(&rules, &query, Some(&index))
            .expect("should match DOMAIN-SUFFIX");
        assert_eq!(res.rule_index, 2);
        assert_eq!(res.skipped_dynamic_rules, 0);
    }

    #[test]
    fn load_single_provider_rejects_invalid_yaml_or_missing_payload() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("bad.yaml"), "payload: [unclosed").unwrap();
        std::fs::write(dir.path().join("missing.yaml"), "other: []\n").unwrap();
        std::fs::write(dir.path().join("not_seq.yaml"), "payload: oops\n").unwrap();

        let yaml = r#"
rule-providers:
  bad:
    type: file
    behavior: domain
    path: bad.yaml
  missing:
    type: file
    behavior: domain
    path: missing.yaml
  not_seq:
    type: file
    behavior: domain
    path: not_seq.yaml
  inline_missing:
    type: inline
    behavior: domain
"#;
        let mut index = RuleProviderIndex::default();
        index.load_providers_from_yaml(yaml, dir.path());
        assert_eq!(index.provider_count(), 0);
    }

    #[test]
    fn domain_set_rejects_overlong_domains() {
        let set = MrsDomainSet {
            leaves: vec![1],
            label_bitmap: vec![0],
            lb_rank: vec![0],
            labels: Vec::new(),
        };
        let huge = format!("{}.com", "a".repeat(300));
        assert!(!set.matches(&huge));
    }

    #[cfg(unix)]
    #[test]
    fn resolve_safe_provider_path_rejects_symlinks() {
        let outside = tempfile::tempdir().unwrap();
        let target = outside.path().join("secret.txt");
        std::fs::write(&target, "secret").unwrap();
        let base = tempfile::tempdir().unwrap();
        let link = base.path().join("escape.txt");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(resolve_safe_provider_path(base.path(), "escape.txt").is_none());
    }
}
