//! Connection log cleaning and semantic syntax-highlighting parser.
//! Ported 1-to-1 from `QzyriumVPN/src/shared/logs.ts` and `lib/log-presentation.ts`.

use regex::Regex;
use std::borrow::Cow;
use std::sync::OnceLock;

/// Normalize CRLF/CR line endings to LF so line-based diffs never flag every unchanged
/// line on Windows profiles as deleted + inserted.
pub fn normalize_newlines(input: &str) -> Cow<'_, str> {
    if input.contains('\r') {
        Cow::Owned(input.replace("\r\n", "\n").replace('\r', "\n"))
    } else {
        Cow::Borrowed(input)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionLogPartKind {
    Source,
    Arrow,
    Destination,
    Rule,
    Proxy,
    Node,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogMessagePart {
    pub text: String,
    pub kind: Option<ConnectionLogPartKind>,
}

/// Remove ANSI terminal escapes and non-printable control characters while keeping newlines.
pub fn clean_log_message(message: &str) -> String {
    static ANSI_RE: OnceLock<Regex> = OnceLock::new();
    let ansi = ANSI_RE
        .get_or_init(|| Regex::new(r"\x1b\[[0-?]*[ -/]*[@-~]").expect("valid ANSI escape regex"));
    let stripped = ansi.replace_all(message, "");
    let normalized = stripped.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = String::with_capacity(normalized.len());
    for ch in normalized.chars() {
        let code = ch as u32;
        if matches!(code, 0x00..=0x08 | 0x0B | 0x0C | 0x0E..=0x1F | 0x7F) {
            continue;
        }
        out.push(ch);
    }
    out.trim_end().to_string()
}

/// Normalize a raw Mihomo/application log level name to `"debug" | "info" | "warning" | "error"`.
pub fn normalize_log_level(level: &str) -> &'static str {
    match level.to_ascii_lowercase().as_str() {
        "trace" | "debug" => "debug",
        "warn" | "warning" => "warning",
        "fatal" | "panic" | "error" => "error",
        _ => "info",
    }
}

/// Parse a raw Mihomo stdout/stderr line (`logfmt` or JSON) into `(detected_level, clean_payload)`.
/// Mirrors `QzyriumVPN/src/shared/logs.ts:parseMihomoLog`.
pub fn parse_mihomo_log_line(raw: &str) -> (Option<&'static str>, String) {
    static LOGFMT_RE: OnceLock<Regex> = OnceLock::new();
    let text = clean_log_message(raw);
    let text = text.trim();
    if text.is_empty() {
        return (None, String::new());
    }

    if text.starts_with('{') {
        if let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(text)
        {
            let level = map
                .get("level")
                .or_else(|| map.get("type"))
                .and_then(|v| v.as_str())
                .map(normalize_log_level);
            let msg = map
                .get("msg")
                .or_else(|| map.get("payload"))
                .and_then(|v| v.as_str())
                .map(|s| {
                    if s.bytes().any(|b| b < 0x20 || b == 0x7F) {
                        clean_log_message(s)
                    } else {
                        s.trim_end().to_string()
                    }
                })
                .unwrap_or_else(|| text.to_string());
            return (level, msg);
        }
    }

    let logfmt = LOGFMT_RE.get_or_init(|| {
        Regex::new(r#"^(?:time="([^"]+)"\s+)?level=(\w+)\s+msg=("(?:[^"\\]|\\.)*"|.*)$"#)
            .expect("valid Mihomo logfmt regex")
    });
    if let Some(caps) = logfmt.captures(text) {
        let level = caps.get(2).map(|m| normalize_log_level(m.as_str()));
        let raw_msg = caps.get(3).map_or("", |m| m.as_str());
        let unquoted = if raw_msg.starts_with('"') {
            serde_json::from_str::<String>(raw_msg)
                .unwrap_or_else(|_| raw_msg.trim_matches('"').to_string())
        } else {
            raw_msg.to_string()
        };
        let cleaned_unquoted = if unquoted.bytes().any(|b| b < 0x20 || b == 0x7F) {
            clean_log_message(&unquoted)
        } else {
            let trimmed_len = unquoted.trim_end().len();
            let mut s = unquoted;
            s.truncate(trimmed_len);
            s
        };
        return (level, cleaned_unquoted);
    }

    (None, text.to_string())
}

/// Heuristically detect a Mihomo/core log level from an unparsed stdout/stderr line.
pub fn detect_log_level(line: &str) -> String {
    let lower = line.to_ascii_lowercase();
    if lower.contains("level=error")
        || lower.contains("level=fatal")
        || lower.starts_with("erro[")
        || lower.starts_with("fata[")
        || lower.contains(" [error] ")
        || lower.contains(" fatal ")
    {
        "error".to_string()
    } else if lower.contains("level=warning")
        || lower.contains("level=warn")
        || lower.starts_with("warn[")
        || lower.contains(" [warn] ")
        || lower.contains(" [warning] ")
    {
        "warning".to_string()
    } else if lower.contains("level=debug") || lower.starts_with("debu[") {
        "debug".to_string()
    } else {
        "info".to_string()
    }
}

/// Parse a raw Mihomo stdout/stderr or JSON log line into a timestamped [`crate::models::LogMessage`].
/// Returns `None` if the trimmed payload is empty.
pub fn parse_mihomo_log_message(raw: &str) -> Option<crate::models::LogMessage> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (parsed_level, payload) = parse_mihomo_log_line(trimmed);
    let payload = payload.trim().to_string();
    if payload.is_empty() {
        return None;
    }
    let log_type = parsed_level
        .map(str::to_string)
        .unwrap_or_else(|| detect_log_level(trimmed));
    Some(crate::models::LogMessage {
        log_type,
        payload,
        time: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
        source: crate::models::LogSource::Mihomo,
        timestamp_ms: chrono::Utc::now().timestamp_millis(),
    })
}

/// Parse a Mihomo connection log line into semantic color parts with neutral brackets `()[]`.
/// Supports both routed connections and `dial ... error:` failure lines.
pub fn parse_connection_log_parts(message: &str) -> Option<Vec<LogMessagePart>> {
    static ROUTED_RE: OnceLock<Regex> = OnceLock::new();
    static FAILED_RE: OnceLock<Regex> = OnceLock::new();

    let routed = ROUTED_RE.get_or_init(|| {
        Regex::new(
            r"(?im)^\[(?:TCP|UDP)\] (?P<source>(?:mihomo|(?:\[[^\]\s]+\]|[^\s:()]+):\d+)(?:\([^\n]*?\))?) (?P<arrow>-->) (?P<destination>\S+)(?: match (?P<rule>[\w-]+(?:\([^\n]*?\))?))?(?: doesn't match any rule)? using(?: (?P<proxy>[^\n]+?)(?P<node>\[[^\n]+\])?)?$",
        )
        .expect("valid routed connection log regex")
    });
    let failed = FAILED_RE.get_or_init(|| {
        Regex::new(
            r"(?i)^\[(?:TCP|UDP)\] dial [^\n]+? (?:\(match (?P<rule>[^\n]+?)\) )?(?P<source>(?:mihomo|(?:\[[^\]\s]+\]|[^\s:()]+):\d+)(?:\([^\n]*?\))?) (?P<arrow>-->) (?P<destination>\S+) error: ",
        )
        .expect("valid failed connection log regex")
    });

    let caps = routed
        .captures(message)
        .or_else(|| failed.captures(message))?;

    let mut groups: Vec<(usize, usize, ConnectionLogPartKind)> = Vec::with_capacity(6);
    for (name, kind) in [
        ("rule", ConnectionLogPartKind::Rule),
        ("source", ConnectionLogPartKind::Source),
        ("arrow", ConnectionLogPartKind::Arrow),
        ("destination", ConnectionLogPartKind::Destination),
        ("proxy", ConnectionLogPartKind::Proxy),
        ("node", ConnectionLogPartKind::Node),
    ] {
        if let Some(m) = caps.name(name) {
            groups.push((m.start(), m.end(), kind));
        }
    }
    groups.sort_by_key(|(start, _, _)| *start);

    let mut parts: Vec<LogMessagePart> = Vec::with_capacity(groups.len() * 3 + 2);
    let mut offset = 0usize;

    for (start, end, kind) in groups {
        if start < offset || end > message.len() {
            continue;
        }
        if offset < start {
            parts.push(LogMessagePart {
                text: message[offset..start].to_string(),
                kind: None,
            });
        }
        if kind == ConnectionLogPartKind::Node {
            if let Some(prev) = message[..start].chars().next_back() {
                if !prev.is_whitespace() {
                    parts.push(LogMessagePart {
                        text: " ".to_string(),
                        kind: None,
                    });
                }
            }
        }
        if kind == ConnectionLogPartKind::Arrow {
            parts.push(LogMessagePart {
                text: "\u{2192}".to_string(),
                kind: Some(ConnectionLogPartKind::Arrow),
            });
        } else {
            let slice = &message[start..end];
            split_neutral_brackets(slice, kind, &mut parts);
        }
        offset = end;
    }

    if offset < message.len() {
        parts.push(LogMessagePart {
            text: message[offset..].to_string(),
            kind: None,
        });
    }

    Some(parts)
}

fn is_bracket(c: char) -> bool {
    matches!(c, '(' | ')' | '[' | ']')
}

fn split_neutral_brackets(slice: &str, kind: ConnectionLogPartKind, out: &mut Vec<LogMessagePart>) {
    let mut seg_start = 0usize;
    let mut in_bracket: Option<bool> = None;

    for (idx, ch) in slice.char_indices() {
        let b = is_bracket(ch);
        match in_bracket {
            None => {
                in_bracket = Some(b);
                seg_start = idx;
            }
            Some(prev_b) if prev_b != b => {
                out.push(LogMessagePart {
                    text: slice[seg_start..idx].to_string(),
                    kind: if prev_b { None } else { Some(kind) },
                });
                seg_start = idx;
                in_bracket = Some(b);
            }
            Some(_) => {}
        }
    }

    if let Some(prev_b) = in_bracket {
        if seg_start < slice.len() {
            out.push(LogMessagePart {
                text: slice[seg_start..].to_string(),
                kind: if prev_b { None } else { Some(kind) },
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routed_connection_keeps_brackets_neutral() {
        let line = "[TCP] 127.0.0.1:52341(chrome.exe) --> example.com:443 match DomainSuffix(example.com) using PROXY[🇩🇪 DE-1]";
        let parts = parse_connection_log_parts(line).expect("should match routed connection");

        // Prefix [TCP] must stay uncolored (None)
        assert_eq!(parts[0].text, "[TCP] ");
        assert_eq!(parts[0].kind, None);

        // No bracket character may ever carry a semantic highlight color
        for p in &parts {
            if p.text.chars().any(is_bracket) {
                assert_eq!(
                    p.kind, None,
                    "Bracket segment {:?} must stay neutral, got {:?}",
                    p.text, p.kind
                );
            }
        }

        // Verify key semantic tokens
        assert!(parts
            .iter()
            .any(|p| p.text == "127.0.0.1:52341" && p.kind == Some(ConnectionLogPartKind::Source)));
        assert!(parts
            .iter()
            .any(|p| p.text == "chrome.exe" && p.kind == Some(ConnectionLogPartKind::Source)));
        assert!(parts
            .iter()
            .any(|p| p.text == "→" && p.kind == Some(ConnectionLogPartKind::Arrow)));
        assert!(parts
            .iter()
            .any(|p| p.text == "example.com:443"
                && p.kind == Some(ConnectionLogPartKind::Destination)));
        assert!(parts
            .iter()
            .any(|p| p.text == "DomainSuffix" && p.kind == Some(ConnectionLogPartKind::Rule)));
        assert!(parts
            .iter()
            .any(|p| p.text == "example.com" && p.kind == Some(ConnectionLogPartKind::Rule)));
        assert!(parts
            .iter()
            .any(|p| p.text == "PROXY" && p.kind == Some(ConnectionLogPartKind::Proxy)));
        assert!(parts
            .iter()
            .any(|p| p.text == "🇩🇪 DE-1" && p.kind == Some(ConnectionLogPartKind::Node)));
    }

    #[test]
    fn failed_dial_connection_highlights_rule_and_endpoints() {
        let line = "[UDP] dial PROXY (match RuleSet(ads)) [::1]:54321 --> dns.google:443 error: i/o timeout";
        let parts = parse_connection_log_parts(line).expect("should match failed connection");
        for p in &parts {
            if p.text.chars().any(is_bracket) {
                assert_eq!(p.kind, None, "Bracket {:?} must stay neutral", p.text);
            }
        }
        assert!(parts
            .iter()
            .any(|p| p.text == "RuleSet" && p.kind == Some(ConnectionLogPartKind::Rule)));
        assert!(parts
            .iter()
            .any(|p| p.text == "::1" && p.kind == Some(ConnectionLogPartKind::Source)));
        assert!(parts
            .iter()
            .any(|p| p.text == "dns.google:443"
                && p.kind == Some(ConnectionLogPartKind::Destination)));
        assert!(parts
            .last()
            .is_some_and(|p| p.text.contains("error: i/o timeout") && p.kind.is_none()));
    }

    #[test]
    fn clean_log_message_strips_ansi_and_controls() {
        assert_eq!(
            clean_log_message("\x1b[32m[TCP]\x1b[0m hello\r\nworld\x07  "),
            "[TCP] hello\nworld"
        );
    }

    #[test]
    fn parses_mihomo_logfmt_and_highlights_connection() {
        let raw = r#"time="2026-12-18T21:20:49.807182900+03:00" level=info msg="[TCP] 127.0.0.1:60511(agy.exe) --> daily-cloudcode-pa.googleapis.com:443 match RuleSet(ai) using AI[🇩🇪 EU-2]""#;
        let (lvl, msg) = parse_mihomo_log_line(raw);
        assert_eq!(lvl, Some("info"));
        assert_eq!(
            msg,
            "[TCP] 127.0.0.1:60511(agy.exe) --> daily-cloudcode-pa.googleapis.com:443 match RuleSet(ai) using AI[🇩🇪 EU-2]"
        );
        let parts =
            parse_connection_log_parts(&msg).expect("extracted msg must parse as connection log");
        assert!(parts
            .iter()
            .any(|p| p.text == "agy.exe" && p.kind == Some(ConnectionLogPartKind::Source)));
        assert!(parts
            .iter()
            .any(|p| p.text == "→" && p.kind == Some(ConnectionLogPartKind::Arrow)));
        assert!(parts
            .iter()
            .any(|p| p.text == "daily-cloudcode-pa.googleapis.com:443"
                && p.kind == Some(ConnectionLogPartKind::Destination)));
        assert!(parts
            .iter()
            .any(|p| p.text == "RuleSet" && p.kind == Some(ConnectionLogPartKind::Rule)));
        assert!(parts
            .iter()
            .any(|p| p.text == "AI" && p.kind == Some(ConnectionLogPartKind::Proxy)));
        assert!(parts
            .iter()
            .any(|p| p.text == "🇩🇪 EU-2" && p.kind == Some(ConnectionLogPartKind::Node)));
    }

    #[test]
    fn parses_mihomo_json_log_line() {
        let raw = r#"{"time":"2026-12-18T21:20:40Z","level":"warning","msg":"[TCP] mihomo --> 8.8.8.8:443 using VPN[🇩🇪 EU-2]"}"#;
        let (lvl, msg) = parse_mihomo_log_line(raw);
        assert_eq!(lvl, Some("warning"));
        assert_eq!(msg, "[TCP] mihomo --> 8.8.8.8:443 using VPN[🇩🇪 EU-2]");
        assert!(parse_connection_log_parts(&msg).is_some());
    }

    #[test]
    fn parse_mihomo_log_message_handles_json_logfmt_and_empty() {
        assert!(parse_mihomo_log_message("   \n\t ").is_none());
        let json_msg = parse_mihomo_log_message(
            r#"{"type":"warn","payload":"[TCP] mihomo --> 1.1.1.1:443 using DIRECT"}"#,
        )
        .expect("json line should parse");
        assert_eq!(json_msg.log_type, "warning");
        assert_eq!(
            json_msg.payload,
            "[TCP] mihomo --> 1.1.1.1:443 using DIRECT"
        );
        assert_eq!(json_msg.source, crate::models::LogSource::Mihomo);

        let fallback = parse_mihomo_log_message("ERRO[0001] bind: address already in use")
            .expect("plain stderr line should parse");
        assert_eq!(fallback.log_type, "error");
        assert_eq!(fallback.payload, "ERRO[0001] bind: address already in use");
    }

    #[test]
    fn normalize_newlines_borrows_lf_and_normalizes_crlf_and_cr() {
        assert!(matches!(
            normalize_newlines("a\nb\n"),
            Cow::Borrowed("a\nb\n")
        ));
        assert_eq!(normalize_newlines("a\r\nb\rc\n").as_ref(), "a\nb\nc\n");
    }
}
