//! Proxy Auto-Config (PAC) script generation and template validation.

use crate::net::format_host_port;
use anyhow::{bail, Result};

/// Generate a default `FindProxyForURL` script that routes `host:port` through HTTP/SOCKS5
/// while bypassing plain hostnames and any configured wildcard patterns.
pub fn generate_default_pac_script(host: &str, port: u16, bypass: &[String]) -> String {
    let safe_host = host
        .trim()
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | ':' | '-' | '_'))
        .then(|| host.trim())
        .filter(|h| !h.is_empty())
        .unwrap_or("127.0.0.1");
    let conditions: Vec<String> = bypass
        .iter()
        .filter(|b| !b.is_empty() && b.as_str() != "<local>")
        .map(|pattern| {
            let escaped = serde_json::to_string(pattern).unwrap_or_else(|_| "\"\"".to_string());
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
    let port_str = port.to_string();
    let rendered = template
        .replace("{{host}}", host.trim())
        .replace("{{port}}", &port_str)
        .replace("%mixed-port%", &port_str);
    if !rendered.contains("FindProxyForURL") {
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
    }
}
