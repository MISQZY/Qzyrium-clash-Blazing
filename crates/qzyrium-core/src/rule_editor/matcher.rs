use super::mrs::RuleProviderIndex;
use super::parser::{get_logical_rule_clauses, split_rule_line};
use crate::models::RuleItem;
use regex::{Regex, RegexBuilder};
use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::{Mutex, OnceLock};

const MAX_LOGICAL_DEPTH: usize = 8;
const MAX_RULE_REGEX_SIZE: usize = 256 * 1024;
const MAX_CACHED_REGEXES: usize = 128;

struct RegexCache {
    map: HashMap<String, Option<Regex>>,
    order: VecDeque<String>,
}

fn compile_rule_regex(pattern: &str) -> Option<Regex> {
    if pattern.is_empty() {
        return None;
    }
    static CACHE: OnceLock<Mutex<RegexCache>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| {
        Mutex::new(RegexCache {
            map: HashMap::new(),
            order: VecDeque::new(),
        })
    });
    if let Ok(guard) = cache.lock() {
        if let Some(cached) = guard.map.get(pattern) {
            return cached.clone();
        }
    }
    let compiled = RegexBuilder::new(pattern)
        .size_limit(MAX_RULE_REGEX_SIZE)
        .build()
        .ok();
    if let Ok(mut guard) = cache.lock() {
        if !guard.map.contains_key(pattern) {
            if guard.order.len() >= MAX_CACHED_REGEXES {
                if let Some(old) = guard.order.pop_front() {
                    guard.map.remove(&old);
                }
            }
            let key = pattern.to_string();
            guard.order.push_back(key.clone());
            guard.map.insert(key, compiled.clone());
        }
    }
    compiled
}

/// Normalize both YAML kebab-case (`DOMAIN-SUFFIX`, `PROCESS-NAME-REGEX`, `RULE-SET`) and
/// Mihomo `/rules` PascalCase (`DomainSuffix`, `ProcessNameRegex`, `RuleSet`, `IPCIDR`) into
/// a canonical uppercase token without `-` or `_`.
pub(super) fn normalize_rule_type(raw: &str) -> String {
    raw.chars()
        .filter(|c| *c != '-' && *c != '_' && !c.is_whitespace())
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

fn split_payload_and_no_resolve(raw: &str) -> (&str, bool) {
    let trimmed = raw.trim();
    if let Some((left, right)) = trimmed.rsplit_once(',') {
        let opt = right.trim().to_ascii_lowercase();
        if opt == "no-resolve" || opt == "noresolve" {
            return (left.trim(), true);
        }
    }
    (trimmed, false)
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RuleMatchQuery {
    pub target: String,
    pub port: Option<u16>,
    pub network: Option<String>,
    pub process: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleMatchResult {
    pub rule_index: usize,
    pub rule_type: String,
    pub payload: String,
    pub proxy: String,
    pub skipped_dynamic_rules: usize,
}

pub(super) struct NormalizedQuery<'a> {
    pub(super) domain: String,
    pub(super) target_ip: Option<IpAddr>,
    pub(super) port: Option<u16>,
    pub(super) network: Option<&'a str>,
    pub(super) process: Option<&'a str>,
}

impl<'a> NormalizedQuery<'a> {
    fn from_query(query: &'a RuleMatchQuery) -> Self {
        let raw_target = query.target.trim();
        let unbracketed = raw_target
            .strip_prefix('[')
            .and_then(|s| s.strip_suffix(']'))
            .unwrap_or(raw_target);
        let stripped = unbracketed.trim_end_matches('.');
        let target_ip = stripped.parse::<IpAddr>().ok();
        let domain = if target_ip.is_some() {
            String::new()
        } else {
            stripped.to_ascii_lowercase()
        };
        let network = query
            .network
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let process = query
            .process
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        Self {
            domain,
            target_ip,
            port: query.port,
            network,
            process,
        }
    }
}

/// Parse a user-entered target (domain, URL, `host:port`, `ip:port`, `[ipv6]:port`, or bare IPv6)
/// into a normalized `RuleMatchQuery`.
pub fn parse_match_target(raw: &str) -> RuleMatchQuery {
    let mut s = raw.trim();
    if s.is_empty() {
        return RuleMatchQuery::default();
    }

    // Strip any URI scheme prefix (`http://`, `https://`, `ws://`, etc.).
    if let Some(idx) = s.find("://") {
        s = &s[idx + 3..];
    }

    // Strip path, query, and fragment.
    if let Some(idx) = s.find(['/', '?', '#']) {
        s = &s[..idx];
    }

    // Strip optional userinfo (`user:pass@host`).
    if let Some(idx) = s.rfind('@') {
        s = &s[idx + 1..];
    }

    let (host, port) = if let Some(after_bracket) = s.strip_prefix('[') {
        if let Some(end) = after_bracket.find(']') {
            let inner = &after_bracket[..end];
            let rest = &after_bracket[end + 1..];
            let parsed_port = rest.strip_prefix(':').and_then(|p| {
                if p.is_empty() {
                    None
                } else {
                    p.parse::<u16>().ok()
                }
            });
            (inner, parsed_port)
        } else {
            (s, None)
        }
    } else if s.parse::<Ipv6Addr>().is_ok() {
        // Bare IPv6 address without brackets or port.
        (s, None)
    } else if let Some(colon) = s.rfind(':') {
        if s.find(':') == Some(colon) {
            let host_part = &s[..colon];
            let port_part = &s[colon + 1..];
            if port_part.is_empty() {
                (host_part, None)
            } else if let Ok(p) = port_part.parse::<u16>() {
                (host_part, Some(p))
            } else {
                (s, None)
            }
        } else {
            (s, None)
        }
    } else {
        (s, None)
    };

    let normalized = host.trim_end_matches('.').to_ascii_lowercase();
    RuleMatchQuery {
        target: normalized,
        port,
        network: None,
        process: None,
    }
}

/// Evaluate `rules` top-to-bottom in Mihomo order without external rule-providers.
///
/// Dynamic rule types (`RULE-SET`, `GEOSITE`, `GEOIP`, `IP-ASN`, `SUB-RULE`, `SRC-IP-ASN`)
/// cannot be resolved offline and are counted in `RuleMatchResult::skipped_dynamic_rules`.
pub fn match_rules(rules: &[RuleItem], query: &RuleMatchQuery) -> Option<RuleMatchResult> {
    match_rules_with_providers(rules, query, None)
}

/// Evaluate `rules` top-to-bottom in Mihomo order, resolving `RULE-SET` and `GEOIP` rules
/// against `providers` when available.
pub fn match_rules_with_providers(
    rules: &[RuleItem],
    query: &RuleMatchQuery,
    providers: Option<&RuleProviderIndex>,
) -> Option<RuleMatchResult> {
    let norm = NormalizedQuery::from_query(query);
    let mut skipped_dynamic_rules = 0usize;

    for (idx, rule) in rules.iter().enumerate() {
        let rt = normalize_rule_type(&rule.rule_type);
        match eval_rule_with_providers(&rt, &rule.payload, &norm, providers, 0) {
            Some(true) => {
                return Some(RuleMatchResult {
                    rule_index: idx,
                    rule_type: rule.rule_type.clone(),
                    payload: rule.payload.clone(),
                    proxy: rule.proxy.clone(),
                    skipped_dynamic_rules,
                });
            }
            Some(false) => {}
            None => skipped_dynamic_rules += 1,
        }
    }

    None
}

fn is_always_dynamic_rule(norm_type: &str) -> bool {
    matches!(
        norm_type,
        "GEOSITE" | "IPASN" | "SUBRULE" | "SRCIPASN" | "SRCGEOIP"
    )
}

/// Evaluate a single normalized rule clause using 3-valued logic:
/// - `Some(true)`: matched
/// - `Some(false)`: did not match
/// - `None`: dynamic/unknown locally (e.g. unloaded `RULE-SET`, `GEOSITE`, `GEOIP` without MMDB)
pub(super) fn eval_rule_with_providers(
    norm_type: &str,
    payload: &str,
    q: &NormalizedQuery<'_>,
    providers: Option<&RuleProviderIndex>,
    depth: usize,
) -> Option<bool> {
    if depth >= MAX_LOGICAL_DEPTH {
        return Some(false);
    }
    if is_always_dynamic_rule(norm_type) {
        return None;
    }

    let p = payload.trim();
    match norm_type {
        "MATCH" => Some(true),
        "DOMAIN" => {
            let pat = p.trim_end_matches('.').to_ascii_lowercase();
            Some(!pat.is_empty() && !q.domain.is_empty() && q.domain == pat)
        }
        "DOMAINSUFFIX" => {
            let pat = p
                .trim_start_matches('.')
                .trim_end_matches('.')
                .to_ascii_lowercase();
            Some(
                !pat.is_empty()
                    && !q.domain.is_empty()
                    && (q.domain == pat
                        || q.domain
                            .strip_suffix(pat.as_str())
                            .is_some_and(|prefix| prefix.ends_with('.'))),
            )
        }
        "DOMAINKEYWORD" => {
            let pat = p.to_ascii_lowercase();
            Some(!pat.is_empty() && !q.domain.is_empty() && q.domain.contains(&pat))
        }
        "DOMAINWILDCARD" => {
            let pat = p.trim_end_matches('.').to_ascii_lowercase();
            Some(!pat.is_empty() && !q.domain.is_empty() && wildcard_match(&pat, &q.domain))
        }
        "DOMAINREGEX" => Some(
            !p.is_empty()
                && !q.domain.is_empty()
                && compile_rule_regex(p).is_some_and(|re| re.is_match(&q.domain)),
        ),
        "IPCIDR" => {
            let (cidr, no_resolve) = split_payload_and_no_resolve(p);
            match q.target_ip {
                Some(ip) => Some(match_ip_cidr(ip, cidr)),
                None => {
                    let effective_no_resolve =
                        no_resolve || providers.is_some_and(|idx| idx.is_no_resolve_ipcidr(cidr));
                    if effective_no_resolve {
                        Some(false)
                    } else {
                        None
                    }
                }
            }
        }
        "IPCIDR6" => {
            let (cidr, no_resolve) = split_payload_and_no_resolve(p);
            match q.target_ip {
                Some(ip) => Some(match_ipv6_cidr(ip, cidr)),
                None => {
                    let effective_no_resolve =
                        no_resolve || providers.is_some_and(|idx| idx.is_no_resolve_ipcidr(cidr));
                    if effective_no_resolve {
                        Some(false)
                    } else {
                        None
                    }
                }
            }
        }
        "IPSUFFIX" => {
            let (spec, no_resolve) = split_payload_and_no_resolve(p);
            match q.target_ip {
                Some(ip) => Some(match_ip_suffix(ip, spec)),
                None => {
                    let effective_no_resolve =
                        no_resolve || providers.is_some_and(|idx| idx.is_no_resolve_ipcidr(spec));
                    if effective_no_resolve {
                        Some(false)
                    } else {
                        None
                    }
                }
            }
        }
        "RULESET" => {
            let (name, no_resolve) = split_payload_and_no_resolve(p);
            providers.and_then(|idx| idx.eval_rule_set(name, no_resolve, q, depth))
        }
        "GEOIP" => {
            let (code, no_resolve) = split_payload_and_no_resolve(p);
            if let Some(idx) = providers {
                idx.eval_geoip(code, no_resolve, q)
            } else {
                let target_code = code.trim();
                if target_code.is_empty() {
                    return Some(false);
                }
                match q.target_ip {
                    None => {
                        if no_resolve {
                            Some(false)
                        } else {
                            None
                        }
                    }
                    Some(ip) => {
                        if target_code.eq_ignore_ascii_case("LAN")
                            || target_code.eq_ignore_ascii_case("PRIVATE")
                        {
                            Some(crate::net::is_blocked_ip(ip))
                        } else {
                            None
                        }
                    }
                }
            }
        }
        "DSTPORT" => Some(q.port.is_some_and(|port| match_port_spec(port, p))),
        "NETWORK" => Some(q.network.is_some_and(|net| net.eq_ignore_ascii_case(p))),
        "PROCESSNAME" => Some(
            q.process
                .is_some_and(|proc| process_basename(proc).eq_ignore_ascii_case(p)),
        ),
        "PROCESSNAMEREGEX" => Some(
            !p.is_empty()
                && q.process.is_some_and(|proc| {
                    let base = process_basename(proc);
                    compile_rule_regex(p).is_some_and(|re| re.is_match(base))
                }),
        ),
        "PROCESSPATH" => Some(q.process.is_some_and(|proc| proc.eq_ignore_ascii_case(p))),
        "PROCESSPATHREGEX" => Some(
            !p.is_empty()
                && q.process
                    .is_some_and(|proc| compile_rule_regex(p).is_some_and(|re| re.is_match(proc))),
        ),
        "AND" => eval_logical_and(p, q, providers, depth),
        "OR" => eval_logical_or(p, q, providers, depth),
        "NOT" => eval_logical_not(p, q, providers, depth),
        _ => Some(false),
    }
}

fn eval_logical_clause(
    clause: &str,
    q: &NormalizedQuery<'_>,
    providers: Option<&RuleProviderIndex>,
    depth: usize,
) -> Option<bool> {
    if depth >= MAX_LOGICAL_DEPTH {
        return Some(false);
    }
    let parts = split_rule_line(clause.trim());
    let clause_type = normalize_rule_type(parts.first()?);
    if clause_type == "MATCH" {
        return Some(true);
    }
    if parts.len() < 2 {
        return Some(false);
    }
    // Preserve optional trailing `,no-resolve` inside logical clauses like
    // `(RULE-SET,discord_voiceips,no-resolve)`.
    let payload = if parts.len() >= 3 {
        parts[1..].join(",")
    } else {
        parts[1].trim().to_string()
    };
    eval_rule_with_providers(&clause_type, &payload, q, providers, depth + 1)
}

fn eval_logical_and(
    payload: &str,
    q: &NormalizedQuery<'_>,
    providers: Option<&RuleProviderIndex>,
    depth: usize,
) -> Option<bool> {
    if depth >= MAX_LOGICAL_DEPTH {
        return Some(false);
    }
    let clauses = get_logical_rule_clauses(payload);
    if clauses.is_empty() {
        return Some(false);
    }
    let mut has_unknown = false;
    for clause in &clauses {
        match eval_logical_clause(clause, q, providers, depth) {
            Some(true) => {}
            Some(false) => return Some(false),
            None => has_unknown = true,
        }
    }
    if has_unknown {
        None
    } else {
        Some(true)
    }
}

fn eval_logical_or(
    payload: &str,
    q: &NormalizedQuery<'_>,
    providers: Option<&RuleProviderIndex>,
    depth: usize,
) -> Option<bool> {
    if depth >= MAX_LOGICAL_DEPTH {
        return Some(false);
    }
    let clauses = get_logical_rule_clauses(payload);
    if clauses.is_empty() {
        return Some(false);
    }
    let mut has_unknown = false;
    for clause in &clauses {
        match eval_logical_clause(clause, q, providers, depth) {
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

fn eval_logical_not(
    payload: &str,
    q: &NormalizedQuery<'_>,
    providers: Option<&RuleProviderIndex>,
    depth: usize,
) -> Option<bool> {
    if depth >= MAX_LOGICAL_DEPTH {
        return Some(false);
    }
    let clauses = get_logical_rule_clauses(payload);
    if clauses.len() != 1 {
        return Some(false);
    }
    eval_logical_clause(&clauses[0], q, providers, depth).map(|matched| !matched)
}

/// Glob matching supporting `*` (0+ characters, crossing dots per Mihomo `DOMAIN-WILDCARD`)
/// and `?` (any single Unicode scalar value).
fn wildcard_match(pattern: &str, text: &str) -> bool {
    if pattern.is_ascii() && text.is_ascii() {
        let p = pattern.as_bytes();
        let t = text.as_bytes();
        let (mut pi, mut ti) = (0usize, 0usize);
        let (mut star_pi, mut star_ti) = (None, 0usize);

        while ti < t.len() {
            if pi < p.len() && (p[pi] == b'?' || p[pi] == t[ti]) {
                pi += 1;
                ti += 1;
            } else if pi < p.len() && p[pi] == b'*' {
                star_pi = Some(pi);
                star_ti = ti;
                pi += 1;
            } else if let Some(sp) = star_pi {
                pi = sp + 1;
                star_ti += 1;
                ti = star_ti;
            } else {
                return false;
            }
        }

        while pi < p.len() && p[pi] == b'*' {
            pi += 1;
        }
        return pi == p.len();
    }

    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star_pi, mut star_ti) = (None, 0usize);

    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_pi = Some(pi);
            star_ti = ti;
            pi += 1;
        } else if let Some(sp) = star_pi {
            pi = sp + 1;
            star_ti += 1;
            ti = star_ti;
        } else {
            return false;
        }
    }

    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

fn match_ip_cidr(target: IpAddr, cidr: &str) -> bool {
    match target {
        IpAddr::V4(_) => match_ipv4_cidr(target, cidr),
        IpAddr::V6(_) => match_ipv6_cidr(target, cidr),
    }
}

fn match_ip_suffix(target: IpAddr, spec: &str) -> bool {
    match target {
        IpAddr::V4(ip) => {
            let (addr_str, suffix_bits) = match spec.split_once('/') {
                Some((a, p)) => {
                    let Ok(bits) = p.trim().parse::<u8>() else {
                        return false;
                    };
                    if bits > 32 {
                        return false;
                    }
                    (a.trim(), bits)
                }
                None => (spec.trim(), 32),
            };
            let Ok(net) = addr_str.parse::<Ipv4Addr>() else {
                return false;
            };
            let mask = if suffix_bits == 0 {
                0u32
            } else {
                u32::MAX >> (32 - suffix_bits)
            };
            (u32::from(ip) & mask) == (u32::from(net) & mask)
        }
        IpAddr::V6(ip) => {
            let (addr_str, suffix_bits) = match spec.split_once('/') {
                Some((a, p)) => {
                    let Ok(bits) = p.trim().parse::<u8>() else {
                        return false;
                    };
                    if bits > 128 {
                        return false;
                    }
                    (a.trim(), bits)
                }
                None => (spec.trim(), 128),
            };
            let Ok(net) = addr_str.parse::<Ipv6Addr>() else {
                return false;
            };
            let mask = if suffix_bits == 0 {
                0u128
            } else {
                u128::MAX >> (128 - suffix_bits)
            };
            (u128::from(ip) & mask) == (u128::from(net) & mask)
        }
    }
}

fn match_ipv4_cidr(target: IpAddr, cidr: &str) -> bool {
    let IpAddr::V4(ip) = target else {
        return false;
    };
    let (addr_str, prefix) = match cidr.split_once('/') {
        Some((a, p)) => {
            let Ok(bits) = p.trim().parse::<u8>() else {
                return false;
            };
            if bits > 32 {
                return false;
            }
            (a.trim(), bits)
        }
        None => (cidr.trim(), 32),
    };
    let Ok(net) = addr_str.parse::<Ipv4Addr>() else {
        return false;
    };
    let mask = if prefix == 0 {
        0u32
    } else {
        u32::MAX << (32 - prefix)
    };
    (u32::from(ip) & mask) == (u32::from(net) & mask)
}

fn match_ipv6_cidr(target: IpAddr, cidr: &str) -> bool {
    let IpAddr::V6(ip) = target else {
        return false;
    };
    let (addr_str, prefix) = match cidr.split_once('/') {
        Some((a, p)) => {
            let Ok(bits) = p.trim().parse::<u8>() else {
                return false;
            };
            if bits > 128 {
                return false;
            }
            (a.trim(), bits)
        }
        None => (cidr.trim(), 128),
    };
    let Ok(net) = addr_str.parse::<Ipv6Addr>() else {
        return false;
    };
    let mask = if prefix == 0 {
        0u128
    } else {
        u128::MAX << (128 - prefix)
    };
    (u128::from(ip) & mask) == (u128::from(net) & mask)
}

fn match_port_spec(port: u16, spec: &str) -> bool {
    for raw in spec.split([',', '/']) {
        let tok = raw.trim();
        if tok.is_empty() {
            continue;
        }
        if let Some((start_s, end_s)) = tok.split_once('-') {
            if let (Ok(start), Ok(end)) =
                (start_s.trim().parse::<u16>(), end_s.trim().parse::<u16>())
            {
                if start <= end && (start..=end).contains(&port) {
                    return true;
                }
            }
        } else if let Ok(exact) = tok.parse::<u16>() {
            if exact == port {
                return true;
            }
        }
    }
    false
}

fn process_basename(process: &str) -> &str {
    process.rsplit(['\\', '/']).next().unwrap_or(process)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(rule_type: &str, payload: &str, proxy: &str) -> RuleItem {
        RuleItem {
            rule_type: rule_type.to_string(),
            payload: payload.to_string(),
            proxy: proxy.to_string(),
        }
    }

    #[test]
    fn parse_target_strips_scheme_path_query_fragment_and_trailing_dot() {
        assert_eq!(
            parse_match_target("  https://Sub.Example.COM:8443/a/b?c=1#top  "),
            RuleMatchQuery {
                target: "sub.example.com".into(),
                port: Some(8443),
                ..Default::default()
            }
        );
        assert_eq!(
            parse_match_target("http://example.com./foo"),
            RuleMatchQuery {
                target: "example.com".into(),
                port: None,
                ..Default::default()
            }
        );
        assert_eq!(
            parse_match_target("ws://user:pass@api.example.com:9000/stream"),
            RuleMatchQuery {
                target: "api.example.com".into(),
                port: Some(9000),
                ..Default::default()
            }
        );
        assert_eq!(parse_match_target("   "), RuleMatchQuery::default());
    }

    #[test]
    fn parse_target_handles_ipv4_and_ipv6() {
        assert_eq!(
            parse_match_target("1.1.1.1:443"),
            RuleMatchQuery {
                target: "1.1.1.1".into(),
                port: Some(443),
                ..Default::default()
            }
        );
        assert_eq!(
            parse_match_target("[2606:4700::1]:443"),
            RuleMatchQuery {
                target: "2606:4700::1".into(),
                port: Some(443),
                ..Default::default()
            }
        );
        assert_eq!(
            parse_match_target("https://[2606:4700::1]/dns-query"),
            RuleMatchQuery {
                target: "2606:4700::1".into(),
                port: None,
                ..Default::default()
            }
        );
        assert_eq!(
            parse_match_target("2606:4700::1"),
            RuleMatchQuery {
                target: "2606:4700::1".into(),
                port: None,
                ..Default::default()
            }
        );
        assert_eq!(
            parse_match_target("::1"),
            RuleMatchQuery {
                target: "::1".into(),
                port: None,
                ..Default::default()
            }
        );
    }

    #[test]
    fn matches_domain_rule_variants() {
        let rules = vec![
            rule("DOMAIN", "exact.example.com", "P1"),
            rule("DOMAIN-SUFFIX", "google.com", "P2"),
            rule("DOMAIN-KEYWORD", "telemetry", "REJECT"),
            rule("DOMAIN-WILDCARD", "*.cdn?.example.org", "P3"),
            rule("DOMAIN-REGEX", r"^api-\d+\.svc\.local$", "P4"),
            rule("MATCH", "", "DIRECT"),
        ];

        assert_eq!(
            match_rules(&rules, &parse_match_target("EXACT.example.com.")).map(|r| r.proxy),
            Some("P1".into())
        );
        assert_eq!(
            match_rules(&rules, &parse_match_target("www.google.com")).map(|r| r.proxy),
            Some("P2".into())
        );
        assert_eq!(
            match_rules(&rules, &parse_match_target("google.com")).map(|r| r.proxy),
            Some("P2".into())
        );
        // Must not match partial label suffix.
        assert_eq!(
            match_rules(&rules, &parse_match_target("notgoogle.com")).map(|r| r.proxy),
            Some("DIRECT".into())
        );
        assert_eq!(
            match_rules(&rules, &parse_match_target("app.telemetry.io")).map(|r| r.proxy),
            Some("REJECT".into())
        );
        assert_eq!(
            match_rules(&rules, &parse_match_target("a.b.cdn1.example.org")).map(|r| r.proxy),
            Some("P3".into())
        );
        assert_eq!(
            match_rules(&rules, &parse_match_target("api-42.svc.local")).map(|r| r.proxy),
            Some("P4".into())
        );
    }

    #[test]
    fn matches_ipv4_and_ipv6_cidrs_and_bare_ips() {
        let rules = vec![
            rule("IP-CIDR", "192.168.1.0/24", "LAN"),
            rule("IP-CIDR", "10.0.0.0/0", "ALL4"),
            rule("IP-CIDR6", "2606:4700::/32", "CF6"),
            rule("IP-CIDR6", "::1", "LOOP6"),
        ];

        assert_eq!(
            match_rules(&rules, &parse_match_target("192.168.1.55:80")).map(|r| r.proxy),
            Some("LAN".into())
        );
        assert_eq!(
            match_rules(&rules, &parse_match_target("8.8.8.8")).map(|r| r.proxy),
            Some("ALL4".into())
        );
        assert_eq!(
            match_rules(&rules, &parse_match_target("[2606:4700:4700::1111]:443")).map(|r| r.proxy),
            Some("CF6".into())
        );
        assert_eq!(
            match_rules(&rules, &parse_match_target("::1")).map(|r| r.proxy),
            Some("LOOP6".into())
        );
    }

    #[test]
    fn matches_ports_networks_and_processes() {
        let rules = vec![
            rule("DST-PORT", "80/443,8000-8080", "WEB"),
            rule("NETWORK", "udp", "QUIC"),
            rule("PROCESS-NAME", "chrome.exe", "BROWSER"),
            rule("PROCESS-PATH", r"C:\Apps\MyApp\app.exe", "APP"),
            rule("PROCESS-PATH-REGEX", r"\\steam\\.*\.exe$", "GAMES"),
        ];

        assert_eq!(
            match_rules(
                &rules,
                &RuleMatchQuery {
                    port: Some(8042),
                    ..Default::default()
                }
            )
            .map(|r| r.proxy),
            Some("WEB".into())
        );
        assert_eq!(
            match_rules(
                &rules,
                &RuleMatchQuery {
                    port: Some(443),
                    ..Default::default()
                }
            )
            .map(|r| r.proxy),
            Some("WEB".into())
        );
        assert_eq!(
            match_rules(
                &rules,
                &RuleMatchQuery {
                    network: Some("UDP".into()),
                    ..Default::default()
                }
            )
            .map(|r| r.proxy),
            Some("QUIC".into())
        );
        assert_eq!(
            match_rules(
                &rules,
                &RuleMatchQuery {
                    process: Some(r"C:\Program Files\Google\Chrome.exe".into()),
                    ..Default::default()
                }
            )
            .map(|r| r.proxy),
            Some("BROWSER".into())
        );
        assert_eq!(
            match_rules(
                &rules,
                &RuleMatchQuery {
                    process: Some(r"c:\apps\myapp\app.exe".into()),
                    ..Default::default()
                }
            )
            .map(|r| r.proxy),
            Some("APP".into())
        );
        assert_eq!(
            match_rules(
                &rules,
                &RuleMatchQuery {
                    process: Some(r"D:\steam\game.exe".into()),
                    ..Default::default()
                }
            )
            .map(|r| r.proxy),
            Some("GAMES".into())
        );
    }

    #[test]
    fn matches_logical_and_or_not_rules() {
        let rules = vec![
            rule(
                "AND",
                "((DOMAIN-SUFFIX,youtube.com),(NETWORK,UDP),(DST-PORT,443))",
                "REJECT",
            ),
            rule("OR", "((DOMAIN,a.test),(DOMAIN,b.test))", "OR_HIT"),
            rule("NOT", "((GEOSITE,cn))", "UNKNOWN_NOT"),
            rule("NOT", "((DOMAIN,blocked.test))", "NOT_HIT"),
        ];

        assert_eq!(
            match_rules(
                &rules,
                &RuleMatchQuery {
                    target: "www.youtube.com".into(),
                    port: Some(443),
                    network: Some("udp".into()),
                    ..Default::default()
                }
            )
            .map(|r| r.proxy),
            Some("REJECT".into())
        );
        assert_eq!(
            match_rules(&rules, &parse_match_target("b.test")).map(|r| r.proxy),
            Some("OR_HIT".into())
        );
        // `NOT((GEOSITE,cn))` must stay unknown (not falsely match) and fall through to NOT_HIT.
        assert_eq!(
            match_rules(&rules, &parse_match_target("other.test")).map(|r| r.proxy),
            Some("NOT_HIT".into())
        );
    }

    #[test]
    fn counts_skipped_dynamic_rules_before_match() {
        let rules = vec![
            rule("RULE-SET", "reject", "REJECT"),
            rule("GEOSITE", "cn", "DIRECT"),
            rule("GEOIP", "CN", "DIRECT"),
            rule("IP-ASN", "13335", "CF"),
            rule("SUB-RULE", "(NETWORK,TCP)", "SUB"),
            rule("SRC-IP-ASN", "15169", "G"),
            rule("DOMAIN-SUFFIX", "example.com", "PROXY"),
            rule("GEOSITE", "geolocation-!cn", "PROXY"),
        ];

        let res = match_rules(&rules, &parse_match_target("www.example.com")).expect("matched");
        assert_eq!(res.rule_index, 6);
        assert_eq!(res.proxy, "PROXY");
        assert_eq!(res.skipped_dynamic_rules, 6);
    }

    #[test]
    fn matches_mihomo_pascal_case_types_process_regex_and_providers() {
        let mut idx = RuleProviderIndex::default();
        idx.insert_inline_domain("youtube", vec!["+.youtube.com".into()]);
        idx.insert_inline_ipcidr("private-ips", vec!["10.0.0.0/8".into()]);
        idx.insert_inline_ipcidr("discord-voice", vec!["35.213.129.0/24".into()]);
        idx.insert_inline_classical(
            "torrent-clients",
            vec![("PROCESSNAME".into(), "qbittorrent.exe".into())],
        );

        let rules = vec![
            rule("RuleSet", "torrent-clients", "REJECT"),
            rule("RuleSet", "private-ips", "DIRECT"),
            rule("DomainSuffix", "ls.apple.com", "DIRECT"),
            rule("RuleSet", "youtube", "YouTube"),
            rule("ProcessNameRegex", r"(?i).*discord.*", "Discord"),
            rule("IPCIDR", "192.168.0.0/16,no-resolve", "LAN"),
            rule(
                "And",
                "((NETWORK,udp),(RULE-SET,discord-voice,no-resolve))",
                "DiscordVoice",
            ),
            rule("Match", "", "Прочие сервисы"),
        ];

        assert_eq!(
            match_rules_with_providers(&rules, &parse_match_target("www.youtube.com"), Some(&idx))
                .map(|r| (r.proxy, r.skipped_dynamic_rules)),
            Some(("YouTube".into(), 1)) // private-ips without no-resolve is skipped on domain query
        );
        assert_eq!(
            match_rules_with_providers(&rules, &parse_match_target("10.1.2.3"), Some(&idx))
                .map(|r| (r.proxy, r.skipped_dynamic_rules)),
            Some(("DIRECT".into(), 0))
        );
        assert_eq!(
            match_rules_with_providers(
                &rules,
                &RuleMatchQuery {
                    target: "35.213.129.10".into(),
                    network: Some("udp".into()),
                    ..Default::default()
                },
                Some(&idx)
            )
            .map(|r| r.proxy),
            Some("DiscordVoice".into())
        );
        assert_eq!(
            match_rules_with_providers(
                &rules,
                &RuleMatchQuery {
                    process: Some("qBittorrent.exe".into()),
                    ..Default::default()
                },
                Some(&idx)
            )
            .map(|r| r.proxy),
            Some("REJECT".into())
        );
        assert_eq!(
            match_rules_with_providers(
                &rules,
                &RuleMatchQuery {
                    process: Some(r"C:\Apps\Discord.exe".into()),
                    ..Default::default()
                },
                Some(&idx)
            )
            .map(|r| r.proxy),
            Some("Discord".into())
        );
        assert_eq!(
            match_rules_with_providers(&rules, &parse_match_target("ls.apple.com"), Some(&idx))
                .map(|r| r.proxy),
            Some("DIRECT".into())
        );
        assert_eq!(
            match_rules_with_providers(&rules, &parse_match_target("example.com"), Some(&idx))
                .map(|r| r.proxy),
            Some("Прочие сервисы".into())
        );
    }

    #[test]
    fn matches_ipv6_in_ipcidr_and_ip_suffix() {
        let rules = vec![
            rule("IP-CIDR", "2001:db8::/32", "V6_VIA_IPCIDR"),
            rule("IP-SUFFIX", "8.8.8.8/8", "SFX4"),
            rule("IP-SUFFIX", "::beef/16", "SFX6"),
            rule("IP-SUFFIX", "1.2.3.4/8,no-resolve", "SFX_NR"),
            rule("DOMAIN", "example.com", "FALLBACK"),
        ];

        assert_eq!(
            match_rules(&rules, &parse_match_target("2001:db8::42")).map(|r| r.proxy),
            Some("V6_VIA_IPCIDR".into())
        );
        assert_eq!(
            match_rules(&rules, &parse_match_target("1.2.3.8")).map(|r| r.proxy),
            Some("SFX4".into())
        );
        assert_eq!(
            match_rules(&rules, &parse_match_target("fe80::beef")).map(|r| r.proxy),
            Some("SFX6".into())
        );
        // IP-CIDR and the first two IP-SUFFIX rules lack no-resolve so are skipped on domain query;
        // the last IP-SUFFIX rule has no-resolve and evaluates to false.
        let res = match_rules(&rules, &parse_match_target("example.com")).expect("matched");
        assert_eq!(res.proxy, "FALLBACK");
        assert_eq!(res.skipped_dynamic_rules, 3);
    }

    #[test]
    fn src_geoip_is_dynamic_and_geoip_lan_or_no_resolve_works_without_providers() {
        let rules = vec![
            rule("SRC-GEOIP", "US", "SRC_US"),
            rule("GEOIP", "LAN", "DIRECT_LAN"),
            rule("GEOIP", "PRIVATE", "DIRECT_PRIV"),
            rule("GEOIP", "CN,no-resolve", "CN_NR"),
            rule("MATCH", "", "FALLBACK"),
        ];

        let lan_hit = match_rules(&rules, &parse_match_target("192.168.1.10")).expect("matched");
        assert_eq!(lan_hit.proxy, "DIRECT_LAN");
        assert_eq!(lan_hit.skipped_dynamic_rules, 1); // SRC-GEOIP

        let dom_hit = match_rules(&rules, &parse_match_target("example.com")).expect("matched");
        assert_eq!(dom_hit.proxy, "FALLBACK");
        // SRC-GEOIP + GEOIP,LAN + GEOIP,PRIVATE are unknown on domain query; GEOIP,CN,no-resolve is false.
        assert_eq!(dom_hit.skipped_dynamic_rules, 3);
    }

    #[test]
    fn oversized_regex_is_rejected() {
        assert!(compile_rule_regex("a{1000}{1000}").is_none());
        let rules = vec![
            rule("DOMAIN-REGEX", "a{1000}{1000}", "BAD"),
            rule("MATCH", "", "OK"),
        ];
        let res = match_rules(&rules, &parse_match_target("aaaa.example")).expect("fallback");
        assert_eq!(res.proxy, "OK");
    }

    #[test]
    fn wildcard_match_handles_unicode_question_mark() {
        assert!(wildcard_match("при?ер.рф", "пример.рф"));
        assert!(!wildcard_match("при??ер.рф", "пример.рф"));
        assert!(wildcard_match("*.рф", "пример.рф"));
    }
}
