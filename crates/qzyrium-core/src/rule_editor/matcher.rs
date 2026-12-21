use super::parser::{get_logical_rule_clauses, split_rule_line};
use crate::models::RuleItem;
use regex::Regex;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

const MAX_LOGICAL_DEPTH: usize = 8;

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

struct NormalizedQuery<'a> {
    domain: String,
    target_ip: Option<IpAddr>,
    port: Option<u16>,
    network: Option<&'a str>,
    process: Option<&'a str>,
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

/// Evaluate `rules` top-to-bottom in Mihomo order and return the first matching rule.
///
/// Dynamic rule types (`RULE-SET`, `GEOSITE`, `GEOIP`, `IP-ASN`, `SUB-RULE`, `SRC-IP-ASN`)
/// cannot be resolved offline and are counted in `RuleMatchResult::skipped_dynamic_rules`.
pub fn match_rules(rules: &[RuleItem], query: &RuleMatchQuery) -> Option<RuleMatchResult> {
    let norm = NormalizedQuery::from_query(query);
    let mut skipped_dynamic_rules = 0usize;

    for (idx, rule) in rules.iter().enumerate() {
        let rt = rule.rule_type.trim().to_ascii_uppercase();
        if is_dynamic_rule(&rt) {
            skipped_dynamic_rules += 1;
            continue;
        }
        if eval_rule(&rt, &rule.payload, &norm, 0) == Some(true) {
            return Some(RuleMatchResult {
                rule_index: idx,
                rule_type: rule.rule_type.clone(),
                payload: rule.payload.clone(),
                proxy: rule.proxy.clone(),
                skipped_dynamic_rules,
            });
        }
    }

    None
}

fn is_dynamic_rule(rule_type: &str) -> bool {
    matches!(
        rule_type,
        "RULE-SET" | "GEOSITE" | "GEOIP" | "IP-ASN" | "SUB-RULE" | "SRC-IP-ASN"
    )
}

/// Evaluate a single rule clause using 3-valued logic:
/// - `Some(true)`: matched
/// - `Some(false)`: did not match
/// - `None`: dynamic/unknown locally (e.g. `RULE-SET`, `GEOSITE`, `GEOIP`)
fn eval_rule(
    rule_type: &str,
    payload: &str,
    q: &NormalizedQuery<'_>,
    depth: usize,
) -> Option<bool> {
    if is_dynamic_rule(rule_type) {
        return None;
    }

    let p = payload.trim();
    match rule_type {
        "MATCH" => Some(true),
        "DOMAIN" => {
            let pat = p.trim_end_matches('.').to_ascii_lowercase();
            Some(!pat.is_empty() && !q.domain.is_empty() && q.domain == pat)
        }
        "DOMAIN-SUFFIX" => {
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
        "DOMAIN-KEYWORD" => {
            let pat = p.to_ascii_lowercase();
            Some(!pat.is_empty() && !q.domain.is_empty() && q.domain.contains(&pat))
        }
        "DOMAIN-WILDCARD" => {
            let pat = p.trim_end_matches('.').to_ascii_lowercase();
            Some(!pat.is_empty() && !q.domain.is_empty() && wildcard_match(&pat, &q.domain))
        }
        "DOMAIN-REGEX" => Some(
            !p.is_empty()
                && !q.domain.is_empty()
                && Regex::new(p).is_ok_and(|re| re.is_match(&q.domain)),
        ),
        "IP-CIDR" => Some(q.target_ip.is_some_and(|ip| match_ipv4_cidr(ip, p))),
        "IP-CIDR6" => Some(q.target_ip.is_some_and(|ip| match_ipv6_cidr(ip, p))),
        "DST-PORT" => Some(q.port.is_some_and(|port| match_port_spec(port, p))),
        "NETWORK" => Some(q.network.is_some_and(|net| net.eq_ignore_ascii_case(p))),
        "PROCESS-NAME" => Some(
            q.process
                .is_some_and(|proc| process_basename(proc).eq_ignore_ascii_case(p)),
        ),
        "PROCESS-PATH" => Some(q.process.is_some_and(|proc| proc.eq_ignore_ascii_case(p))),
        "PROCESS-PATH-REGEX" => Some(
            !p.is_empty()
                && q.process
                    .is_some_and(|proc| Regex::new(p).is_ok_and(|re| re.is_match(proc))),
        ),
        "AND" => eval_logical_and(p, q, depth),
        "OR" => eval_logical_or(p, q, depth),
        "NOT" => eval_logical_not(p, q, depth),
        _ => Some(false),
    }
}

fn eval_logical_clause(clause: &str, q: &NormalizedQuery<'_>, depth: usize) -> Option<bool> {
    if depth >= MAX_LOGICAL_DEPTH {
        return Some(false);
    }
    let parts = split_rule_line(clause.trim());
    let clause_type = parts.first()?.trim().to_ascii_uppercase();
    if clause_type == "MATCH" {
        return Some(true);
    }
    if parts.len() < 2 {
        return Some(false);
    }
    eval_rule(&clause_type, parts[1].trim(), q, depth + 1)
}

fn eval_logical_and(payload: &str, q: &NormalizedQuery<'_>, depth: usize) -> Option<bool> {
    if depth >= MAX_LOGICAL_DEPTH {
        return Some(false);
    }
    let clauses = get_logical_rule_clauses(payload);
    if clauses.is_empty() {
        return Some(false);
    }
    let mut has_unknown = false;
    for clause in &clauses {
        match eval_logical_clause(clause, q, depth) {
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

fn eval_logical_or(payload: &str, q: &NormalizedQuery<'_>, depth: usize) -> Option<bool> {
    if depth >= MAX_LOGICAL_DEPTH {
        return Some(false);
    }
    let clauses = get_logical_rule_clauses(payload);
    if clauses.is_empty() {
        return Some(false);
    }
    let mut has_unknown = false;
    for clause in &clauses {
        match eval_logical_clause(clause, q, depth) {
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

fn eval_logical_not(payload: &str, q: &NormalizedQuery<'_>, depth: usize) -> Option<bool> {
    if depth >= MAX_LOGICAL_DEPTH {
        return Some(false);
    }
    let clauses = get_logical_rule_clauses(payload);
    if clauses.len() != 1 {
        return Some(false);
    }
    eval_logical_clause(&clauses[0], q, depth).map(|matched| !matched)
}

/// Glob matching supporting `*` (0+ characters, crossing dots per Mihomo `DOMAIN-WILDCARD`)
/// and `?` (any single character).
fn wildcard_match(pattern: &str, text: &str) -> bool {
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
            if let (Ok(start), Ok(end)) = (start_s.trim().parse::<u16>(), end_s.trim().parse::<u16>())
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
            match_rules(&rules, &RuleMatchQuery { port: Some(8042), ..Default::default() })
                .map(|r| r.proxy),
            Some("WEB".into())
        );
        assert_eq!(
            match_rules(&rules, &RuleMatchQuery { port: Some(443), ..Default::default() })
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
}
