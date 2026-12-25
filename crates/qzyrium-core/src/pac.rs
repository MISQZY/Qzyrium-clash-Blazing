//! Proxy Auto-Config (PAC) script generation and template validation.

use crate::net::format_host_port;
use anyhow::{bail, Result};

fn sanitize_pac_host(host: &str) -> &str {
    let trimmed = host.trim();
    if !trimmed.is_empty()
        && trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | ':' | '-' | '_'))
    {
        trimmed
    } else {
        "127.0.0.1"
    }
}

/// Generate a default `FindProxyForURL` script that routes `host:port` through HTTP/SOCKS5
/// while bypassing plain hostnames and any configured wildcard patterns.
pub fn generate_default_pac_script(host: &str, port: u16, bypass: &[String]) -> String {
    let safe_host = sanitize_pac_host(host);
    let conditions: Vec<String> = bypass
        .iter()
        .filter(|b| !b.is_empty() && b.as_str() != "<local>")
        .map(|pattern| {
            let escaped = serde_json::to_string(pattern)
                .unwrap_or_else(|_| "\"\"".to_string())
                .replace('\u{2028}', "\\u2028")
                .replace('\u{2029}', "\\u2029");
            format!("shExpMatch(host, {})", escaped)
        })
        .collect();
    let bypass_expr = if conditions.is_empty() {
        "isPlainHostName(host)".to_string()
    } else {
        format!("isPlainHostName(host) || {}", conditions.join(" || "))
    };
    let endpoint = format_host_port(safe_host, port);
    format!(
        "function FindProxyForURL(url, host) {{\n  if ({}) {{\n    return \"DIRECT\";\n  }}\n  return \"PROXY {}; SOCKS5 {}\";\n}}\n",
        bypass_expr, endpoint, endpoint
    )
}

/// Render and validate a custom PAC script, substituting `{{host}}`, `{{port}}`, and `%mixed-port%`.
pub fn render_custom_pac_script(template: &str, host: &str, port: u16) -> Result<String> {
    static RE_FIND_PROXY: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let trimmed_host = host.trim();
    let unbracketed = trimmed_host
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(trimmed_host);
    if unbracketed.is_empty()
        || !unbracketed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | ':' | '-' | '_'))
    {
        bail!("PAC host contains invalid characters");
    }
    let formatted_host = if unbracketed.contains(':') {
        format!("[{unbracketed}]")
    } else {
        unbracketed.to_string()
    };
    let port_str = port.to_string();
    let rendered = template
        .replace("{{host}}", &formatted_host)
        .replace("{{port}}", &port_str)
        .replace("%mixed-port%", &port_str);
    let re = RE_FIND_PROXY.get_or_init(|| {
        regex::Regex::new(
            r"(?m)(?:^|[\s;{}])(?:function\s+FindProxyForURL\s*\(|(?:(?:var|let|const)\s+)?FindProxyForURL\s*=\s*function\s*\()",
        )
        .expect("valid FindProxyForURL regex")
    });
    if !re.is_match(&rendered) {
        bail!("Custom PAC script must define FindProxyForURL(url, host)");
    }
    Ok(rendered)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pac_script_escapes_bypass_patterns_and_validates_custom() {
        let script = generate_default_pac_script(
            "127.0.0.1",
            7895,
            &["localhost".into(), r#"evil");alert(1);//"#.into()],
        );
        assert!(script.contains("PROXY 127.0.0.1:7895; SOCKS5 127.0.0.1:7895"));
        assert!(script.contains(r#"shExpMatch(host, "evil\");alert(1);//")"#));
        assert!(render_custom_pac_script(
            "function FindProxyForURL(url, host) { return \"PROXY {{host}}:{{port}}\"; }",
            "127.0.0.1",
            7895
        )
        .unwrap()
        .contains("127.0.0.1:7895"));
        assert!(render_custom_pac_script("function nope() {}", "127.0.0.1", 7895).is_err());
        assert!(render_custom_pac_script(
            r#"var p="PROXY {{host}}:{{port}}"; function FindProxyForURL(url,host){return p;}"#,
            "127.0.0.1",
            7895
        )
        .is_ok());
        assert!(render_custom_pac_script(
            r#"var FindProxyForURL = function(url, host) { return "PROXY {{host}}:{{port}}"; };"#,
            "127.0.0.1",
            7895
        )
        .is_ok());
    }
}
