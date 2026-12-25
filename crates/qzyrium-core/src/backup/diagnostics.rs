use crate::models::LogMessage;
use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::io::Write;
use std::path::Path;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

/// Redacts sensitive credential values (`secret`, `password`, `uuid`, `private-key`, `psk`,
/// `auth-str`, `token`, `obfs-password`, etc.) in YAML config text while preserving valid YAML
/// structure, indentation, and diff readability for UI preview/diff dialogs.
pub fn redact_yaml_secrets(input: &str) -> String {
    static RE_YAML_SECRET: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = RE_YAML_SECRET.get_or_init(|| {
        regex::Regex::new(
            r#"(?i)(^|[\s{,\-])(secret|password|obfs-password|uuid|private-key|private_key|auth-str|auth_str|psk|token)(\s*:\s*)("(?:[^"\\]|\\.)*"|'(?:[^']|'')*'|[^,\}\]\r\n#]+)"#,
        )
        .unwrap()
    });
    let mut out = String::with_capacity(input.len());
    for (idx, line) in input.split('\n').enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        let replaced = re.replace_all(line, |caps: &regex::Captures| {
            let val = caps[4].trim();
            if val.is_empty() || val == "null" || val == "~" || val == "\"\"" || val == "''" {
                caps[0].to_string()
            } else {
                format!("{}{}{}\"[REDACTED]\"", &caps[1], &caps[2], &caps[3])
            }
        });
        out.push_str(&replaced);
    }
    out
}

/// Redact secrets, tokens, passwords, IPs, UUIDs, user home paths, and subscription URLs
/// before exporting diagnostics.
pub fn redact_diagnostic_text(input: &str) -> String {
    static RE_URL_QUERY: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static RE_URL_USERINFO: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static RE_PROXY_URI: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static RE_UUID: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static RE_WIN_USER: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static RE_UNIX_USER: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static RE_IPV4: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static RE_IPV6: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();

    let re_url_query = RE_URL_QUERY.get_or_init(|| {
        regex::Regex::new(r"https?://[^\s\x22'<>]+(?:\?[^\s\x22'<>]+|/[^\s\x22'<>]{16,})").unwrap()
    });
    let re_url_userinfo = RE_URL_USERINFO.get_or_init(|| {
        regex::Regex::new(r"([a-zA-Z][a-zA-Z0-9+.-]*://)[^\s/@\x22'<>]+@").unwrap()
    });
    let re_proxy_uri = RE_PROXY_URI.get_or_init(|| {
        regex::Regex::new(r"(?i)\b(?:vless|vmess|trojan|ss|ssr|hysteria2|hysteria|hy2|tuic|wireguard|wg|socks5|socks|snell)://[^\s\x22'<>]+").unwrap()
    });
    let re_uuid = RE_UUID.get_or_init(|| {
        regex::Regex::new(r"(?i)\b[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\b")
            .unwrap()
    });
    let re_win_user =
        RE_WIN_USER.get_or_init(|| regex::Regex::new(r"(?i)([A-Z]:\\Users\\)[^\\/\s]+").unwrap());
    let re_unix_user =
        RE_UNIX_USER.get_or_init(|| regex::Regex::new(r"(/(?:home|Users)/)[^/\s]+").unwrap());
    let re_ipv4 =
        RE_IPV4.get_or_init(|| regex::Regex::new(r"\b(?:\d{1,3}\.){3}\d{1,3}\b").unwrap());
    let re_ipv6 = RE_IPV6.get_or_init(|| {
        regex::Regex::new(
            r"(?i)(?P<pre>^|[^0-9a-zA-Z_:])(?P<ip>(?:[0-9a-f]{1,4}:){7}[0-9a-f]{1,4}\b|(?:[0-9a-f]{1,4}:){1,6}:(?:[0-9a-f]{1,4}(?::[0-9a-f]{1,4}){0,5}\b)?|::[0-9a-f]{1,4}(?::[0-9a-f]{1,4}){0,6}\b)",
        )
        .unwrap()
    });

    let mut out = String::with_capacity(input.len());
    for line in input.lines() {
        let lower = line.to_ascii_lowercase();
        if lower.contains("secret")
            || lower.contains("password")
            || lower.contains("token=")
            || lower.contains("\"token\":")
            || lower.contains("authorization:")
            || lower.contains("x-hwid")
            || lower.contains("x-device-id")
            || lower.contains("hwid=")
            || lower.contains("bearer ")
            || lower.contains("cookie:")
            || lower.contains("set-cookie:")
            || lower.contains("private-key")
            || lower.contains("private_key")
            || lower.contains("auth-str")
            || lower.contains("auth_str")
            || lower.contains("psk")
            || lower.contains("api_key")
            || lower.contains("api-key")
            || lower.contains("pwd=")
            || lower.contains("pass=")
            || lower.contains("session=")
        {
            out.push_str("[REDACTED LINE]\n");
        } else {
            let s = re_proxy_uri.replace_all(line, "[REDACTED_PROXY_URI]");
            let s = re_url_userinfo.replace_all(&s, "${1}[REDACTED]@");
            let s = re_url_query.replace_all(&s, "[REDACTED_URL]");
            let s = re_uuid.replace_all(&s, "[REDACTED_UUID]");
            let s = re_win_user.replace_all(&s, "${1}[USER]");
            let s = re_unix_user.replace_all(&s, "${1}[USER]");
            let s = re_ipv4.replace_all(&s, |caps: &regex::Captures| {
                let ip = &caps[0];
                if ip == "127.0.0.1" || ip == "0.0.0.0" || ip.starts_with("198.18.") {
                    ip.to_string()
                } else {
                    "[REDACTED_IP]".to_string()
                }
            });
            let s = re_ipv6.replace_all(&s, |caps: &regex::Captures| {
                let pre = &caps["pre"];
                let ip = &caps["ip"];
                if ip == "::1" || ip == "::" {
                    format!("{pre}{ip}")
                } else {
                    format!("{pre}[REDACTED_IPV6]")
                }
            });
            out.push_str(&s);
            out.push('\n');
        }
    }
    out
}

fn write_redacted_log_entry_with_limit<W: Write + std::io::Seek>(
    zip: &mut ZipWriter<W>,
    filename: &str,
    options: SimpleFileOptions,
    logs: &[LogMessage],
    max_bytes: usize,
) -> Result<()> {
    // Walk backwards first to find the starting index that fits within `max_bytes`,
    // then format & redact forward per entry to avoid triple buffering and keep multi-line order intact.
    let mut total_bytes: usize = 0;
    let mut start_idx = logs.len();
    for (idx, l) in logs.iter().enumerate().rev() {
        let entry_len = 1usize
            .saturating_add(l.time.len())
            .saturating_add(3)
            .saturating_add(l.log_type.len())
            .saturating_add(2)
            .saturating_add(l.payload.len())
            .saturating_add(1);
        if total_bytes.saturating_add(entry_len) > max_bytes {
            break;
        }
        total_bytes += entry_len;
        start_idx = idx;
    }

    zip.start_file(filename, options)?;
    let mut line = String::new();
    for l in &logs[start_idx..] {
        use std::fmt::Write as _;
        line.clear();
        let _ = writeln!(
            line,
            "[{}] [{}] {}",
            l.time,
            l.log_type.to_uppercase(),
            l.payload
        );
        let redacted = redact_diagnostic_text(&line);
        zip.write_all(redacted.as_bytes())?;
    }
    Ok(())
}

fn write_redacted_log_entry<W: Write + std::io::Seek>(
    zip: &mut ZipWriter<W>,
    filename: &str,
    options: SimpleFileOptions,
    logs: &[LogMessage],
) -> Result<()> {
    const MAX_EXPORT_LOG_BYTES: usize = 16 * 1024 * 1024;
    write_redacted_log_entry_with_limit(zip, filename, options, logs, MAX_EXPORT_LOG_BYTES)
}

fn redact_dns_value(val: &Value) -> Value {
    match val {
        Value::String(s) => {
            if s.contains("://") {
                json!("[REDACTED_URL]")
            } else {
                let redacted = redact_diagnostic_text(s);
                Value::String(redacted.trim_end_matches('\n').to_string())
            }
        }
        Value::Array(arr) => Value::Array(arr.iter().map(redact_dns_value).collect()),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, v)| (k.clone(), redact_dns_value(v)))
                .collect(),
        ),
        other => other.clone(),
    }
}

fn redact_diagnostic_settings(settings: &Value) -> Value {
    let mut redacted = settings.clone();
    if let Some(root) = redacted.as_object_mut() {
        if let Some(sel) = root.get("selectedGroupProxies").and_then(|v| v.as_object()) {
            if !sel.is_empty() {
                root.insert(
                    "selectedGroupProxies".to_string(),
                    json!(format!("[REDACTED: {} entries]", sel.len())),
                );
            }
        }
        if let Some(targets) = root.get("serviceCheckTargets").and_then(|v| v.as_array()) {
            if !targets.is_empty() {
                root.insert(
                    "serviceCheckTargets".to_string(),
                    json!(format!("[REDACTED: {} entries]", targets.len())),
                );
            }
        }
    }
    if let Some(g) = redacted.get_mut("general").and_then(|v| v.as_object_mut()) {
        for key in [
            "customBackgroundUrl",
            "customBackgroundPath",
            "subscriptionUserAgent",
            "userAgent",
        ] {
            if g.get(key)
                .and_then(|v| v.as_str())
                .is_some_and(|s| !s.trim().is_empty())
            {
                g.insert(key.to_string(), json!("[REDACTED]"));
            }
        }
        if g.get("delayTestUrl")
            .and_then(|v| v.as_str())
            .is_some_and(|s| {
                let t = s.trim();
                !t.is_empty() && t != crate::DEFAULT_DELAY_TEST_URL
            })
        {
            g.insert("delayTestUrl".to_string(), json!("[REDACTED]"));
        }
        if let Some(targets) = g.get("serviceCheckTargets").and_then(|v| v.as_array()) {
            if !targets.is_empty() {
                g.insert(
                    "serviceCheckTargets".to_string(),
                    json!(format!("[REDACTED: {} entries]", targets.len())),
                );
            }
        }
        if let Some(pinned) = g.get("pinnedProxies").and_then(|v| v.as_array()) {
            if !pinned.is_empty() {
                g.insert(
                    "pinnedProxies".to_string(),
                    json!(format!("[REDACTED: {} entries]", pinned.len())),
                );
            }
        }
    }
    if let Some(k) = redacted.get_mut("kernel").and_then(|v| v.as_object_mut()) {
        k.insert("controllerSecret".to_string(), json!("[REDACTED]"));
        for key in [
            "coreDownloadMirror",
            "coreCustomRepo",
            "coreCustomAssetPrefix",
            "coreCustomTag",
            "customCoreRepo",
            "customCoreAssetPrefix",
        ] {
            if k.get(key)
                .and_then(|v| v.as_str())
                .is_some_and(|s| !s.trim().is_empty())
            {
                k.insert(key.to_string(), json!("[REDACTED]"));
            }
        }
        if let Some(dns) = k.get("dns").filter(|v| !v.is_null()) {
            k.insert("dns".to_string(), redact_dns_value(dns));
        }
        if let Some(tun) = k.get_mut("tun").and_then(|v| v.as_object_mut()) {
            if let Some(fb) = tun.get("fallbackDns").filter(|v| !v.is_null()) {
                tun.insert("fallbackDns".to_string(), redact_dns_value(fb));
            }
            if tun.get("options").is_some_and(|v| !v.is_null()) {
                tun.insert("options".to_string(), json!("[REDACTED]"));
            }
        }
        if let Some(opts) = k.get_mut("options").and_then(|v| v.as_object_mut()) {
            for key in ["authentication", "secret", "tls"] {
                if opts.contains_key(key) {
                    opts.insert(key.to_string(), json!("[REDACTED]"));
                }
            }
        }
        if let Some(res) = k.get_mut("resources").and_then(|v| v.as_object_mut()) {
            for key in ["proxy-providers", "rule-providers", "geox-url"] {
                if res.contains_key(key) {
                    res.insert(key.to_string(), json!("[REDACTED]"));
                }
            }
        }
    }
    if let Some(sp) = redacted.get_mut("sysProxy").and_then(|v| v.as_object_mut()) {
        if sp
            .get("pacScript")
            .and_then(|v| v.as_str())
            .is_some_and(|s| !s.trim().is_empty())
        {
            sp.insert("pacScript".to_string(), json!("[REDACTED]"));
        }
        if let Some(bypass) = sp.get("bypass").and_then(|v| v.as_array()) {
            if !bypass.is_empty() {
                sp.insert(
                    "bypass".to_string(),
                    json!(format!("[REDACTED: {} entries]", bypass.len())),
                );
            }
        }
    }
    redacted
}

pub fn export_diagnostics_zip(
    dest_path: &Path,
    settings: &Value,
    app_version: &str,
    core_version: &str,
    is_elevated: bool,
    mihomo_logs: &[LogMessage],
    app_logs: &[LogMessage],
) -> Result<()> {
    let parent = dest_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;
    let mut staged = tempfile::NamedTempFile::new_in(parent)
        .with_context(|| format!("Failed to stage diagnostics archive in {:?}", parent))?;
    {
        let mut zip = ZipWriter::new(staged.as_file_mut());
        let options =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

        // 1. system-info.json
        let sys_info = json!({
            "appVersion": app_version,
            "coreVersion": core_version,
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "isElevated": is_elevated,
            "exportedAt": chrono::Utc::now().to_rfc3339(),
        });
        zip.start_file("system-info.json", options)?;
        zip.write_all(serde_json::to_string_pretty(&sys_info)?.as_bytes())?;

        // 2. settings-redacted.json
        let redacted_settings = redact_diagnostic_settings(settings);
        let settings_json = serde_json::to_string_pretty(&redacted_settings)?;
        zip.start_file("settings-redacted.json", options)?;
        zip.write_all(settings_json.as_bytes())?;

        // 3. mihomo-logs.txt & 4. app-logs.txt
        write_redacted_log_entry(&mut zip, "mihomo-logs.txt", options, mihomo_logs)?;
        write_redacted_log_entry(&mut zip, "app-logs.txt", options, app_logs)?;

        zip.finish()?;
    }
    staged.as_file().sync_all()?;
    crate::atomic::persist_with_retry(staged, dest_path)
        .with_context(|| format!("Failed to save diagnostics archive {:?}", dest_path))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::LogSource;
    use std::fs::File;
    use std::io::Read;

    #[test]
    fn diagnostics_zip_redacts_secrets_urls_paths_and_persists_atomically() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("diag.zip");
        let settings = json!({
            "general": {
                "language": "ru",
                "customBackgroundUrl": "https://private.example/img.png?token=abc",
                "customBackgroundPath": "C:\\Users\\Alice\\Pictures\\bg.png",
                "subscriptionUserAgent": "PrivateAgent/1.0"
            },
            "kernel": {
                "controllerSecret": "super-secret-value",
                "coreDownloadMirror": "https://mirror.private/secret",
                "customCoreRepo": "private-org/private-core",
                "options": {
                    "authentication": ["user:pass123"],
                    "secret": "opt-secret-value",
                    "tls": { "certificate": "/etc/ssl/private/cert.pem" }
                },
                "dns": {
                    "enable": true,
                    "nameserver": ["https://dns.private.example/doh", "185.12.34.56"]
                },
                "resources": {
                    "proxy-providers": { "p1": { "url": "https://sub.example/x" } },
                    "geox-url": { "geoip": "https://geo.private.example/geoip.dat" }
                }
            },
            "sysProxy": { "pacScript": "function FindProxyForURL() { return 'PROXY 1.2.3.4:80'; }" },
            "selectedGroupProxies": { "Proxy": "Private-Node-01" },
            "serviceCheckTargets": [{ "name": "Internal", "url": "https://corp.internal/ping" }]
        });
        let logs = vec![LogMessage {
            log_type: "info".into(),
            payload: r"Connecting vless://11111111-2222-3333-4444-555555555555@8.8.8.8:443 from C:\Users\Alice\app".into(),
            time: "12:00:00".into(),
            source: LogSource::App,
            timestamp_ms: 1,
        }];

        export_diagnostics_zip(&dest, &settings, "0.3.0", "mihomo v1", false, &[], &logs).unwrap();
        assert!(dest.is_file());

        let file = File::open(&dest).unwrap();
        let mut archive = zip::ZipArchive::new(file).unwrap();

        let mut settings_txt = String::new();
        archive
            .by_name("settings-redacted.json")
            .unwrap()
            .read_to_string(&mut settings_txt)
            .unwrap();
        for leaked in [
            "super-secret-value",
            "pass123",
            "opt-secret-value",
            "cert.pem",
            "dns.private.example",
            "185.12.34.56",
            "geo.private.example",
            "private.example",
            "Alice",
            "PrivateAgent",
            "mirror.private",
            "private-org",
            "Private-Node-01",
            "corp.internal",
            "1.2.3.4",
        ] {
            assert!(
                !settings_txt.contains(leaked),
                "settings-redacted.json leaked {leaked}: {settings_txt}"
            );
        }

        let mut app_log_txt = String::new();
        archive
            .by_name("app-logs.txt")
            .unwrap()
            .read_to_string(&mut app_log_txt)
            .unwrap();
        assert!(!app_log_txt.contains("Alice"));
        assert!(!app_log_txt.contains("8.8.8.8"));
        assert!(!app_log_txt.contains("vless://"));
        assert!(app_log_txt.contains("[REDACTED_PROXY_URI]"));
        assert!(app_log_txt.contains("[USER]"));
    }

    #[test]
    fn redact_diagnostic_settings_matches_default_app_config_keys() {
        let mut cfg = crate::settings::default_app_config_json();
        cfg["general"]["userAgent"] = json!("SENTINEL_UA/9.9");
        cfg["general"]["customBackgroundPath"] = json!(r"C:\Users\SentinelUser\bg.png");
        cfg["general"]["serviceCheckTargets"] = json!([{
            "id": "corp",
            "name": "Corp",
            "url": "https://sentinel.corp.internal/ping",
            "expected": "200"
        }]);
        cfg["general"]["pinnedProxies"] = json!(["Sentinel-Pinned-Node"]);
        cfg["kernel"]["controllerSecret"] = json!("SENTINEL_CTRL_SECRET");
        cfg["kernel"]["coreDownloadMirror"] = json!("https://sentinel-mirror.example");
        cfg["kernel"]["coreCustomRepo"] = json!("sentinel-org/sentinel-core");
        cfg["kernel"]["coreCustomAssetPrefix"] = json!("sentinel-prefix");
        cfg["kernel"]["coreCustomTag"] = json!("v9.9.9-sentinel-tag");
        cfg["sysProxy"]["pacScript"] = json!("PROXY sentinel.pac:8080");
        cfg["selectedGroupProxies"] = json!({ "PROXY": "Sentinel-Node" });

        let redacted = redact_diagnostic_settings(&cfg);
        let serialized = serde_json::to_string(&redacted).unwrap();
        for sentinel in [
            "SENTINEL_UA",
            "SentinelUser",
            "sentinel.corp.internal",
            "SENTINEL_CTRL_SECRET",
            "sentinel-mirror.example",
            "sentinel-org",
            "sentinel-prefix",
            "v9.9.9-sentinel-tag",
            "sentinel.pac",
            "Sentinel-Node",
            "Sentinel-Pinned-Node",
        ] {
            assert!(
                !serialized.contains(sentinel),
                "default_app_config_json redaction leaked {sentinel}: {serialized}"
            );
        }
    }

    #[test]
    fn redact_diagnostic_text_redacts_ipv6_variants_proxy_uris_and_secret_keywords() {
        let sample = [
            "[12:00:00] [INFO] connected to [::dead:beef]:443 and ::2001:1 and 2001:db8:: and 2001:0db8:85a3:0000:0000:8a2e:0370:7334 local ::1",
            "dialing hysteria://u:p@1.2.3.4:443 socks://a:b@5.6.7.8:1080 socks5://x@9.9.9.9:1080 snell://psk@4.4.4.4:1234",
            "private-key: AAAA-secret-key",
            "auth-str: my-hysteria-auth",
            "psk: my-snell-psk",
            r#"{"token":"eyJhbGciOi"}"#,
            "api_key=abc12345",
            "Set-Cookie: session=xyz987",
        ]
        .join("\n");

        let out = redact_diagnostic_text(&sample);
        for leaked in [
            "dead:beef",
            "::2001:1",
            "2001:db8::",
            "0370:7334",
            "hysteria://",
            "socks://",
            "socks5://",
            "snell://",
            "AAAA-secret-key",
            "my-hysteria-auth",
            "my-snell-psk",
            "eyJhbGciOi",
            "abc12345",
            "xyz987",
        ] {
            assert!(
                !out.contains(leaked),
                "redacted text leaked {leaked}: {out}"
            );
        }
        assert!(
            out.contains("[12:00:00]"),
            "timestamp should be preserved: {out}"
        );
        assert!(
            out.contains("::1"),
            "loopback ::1 should be preserved: {out}"
        );
    }

    #[test]
    fn write_redacted_log_entry_preserves_multiline_order_and_truncates_oldest() {
        let logs = vec![
            LogMessage {
                log_type: "info".into(),
                payload: "oldest entry dropped".into(),
                time: "10:00:00".into(),
                timestamp_ms: 0,
                source: crate::models::LogSource::App,
            },
            LogMessage {
                log_type: "error".into(),
                payload: "line1\nline2\nline3".into(),
                time: "10:00:01".into(),
                timestamp_ms: 1,
                source: crate::models::LogSource::App,
            },
        ];
        let mut cursor = std::io::Cursor::new(Vec::new());
        {
            let mut zip = ZipWriter::new(&mut cursor);
            write_redacted_log_entry_with_limit(
                &mut zip,
                "app.log",
                SimpleFileOptions::default(),
                &logs,
                40,
            )
            .unwrap();
            zip.finish().unwrap();
        }
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(cursor.into_inner())).unwrap();
        let mut content = String::new();
        std::io::Read::read_to_string(&mut archive.by_name("app.log").unwrap(), &mut content)
            .unwrap();
        assert!(!content.contains("oldest entry dropped"));
        assert!(
            content.contains("[10:00:01] [ERROR] line1\nline2\nline3"),
            "multi-line payload order was corrupted: {content:?}"
        );
    }

    #[test]
    fn redact_yaml_secrets_masks_controller_secret_and_proxy_credentials() {
        let yaml = "\
mixed-port: 7895
external-controller: 127.0.0.1:9095
secret: live-controller-secret-123
proxies:
  - name: US-VLESS
    type: vless
    uuid: 11111111-2222-3333-4444-555555555555
    private-key: wg-priv-key-abc
  - { name: Trojan, type: trojan, password: \"my-secret-pw\", obfs-password: 'obfs123' }
";
        let redacted = redact_yaml_secrets(yaml);
        for leaked in [
            "live-controller-secret-123",
            "11111111-2222-3333-4444-555555555555",
            "wg-priv-key-abc",
            "my-secret-pw",
            "obfs123",
        ] {
            assert!(
                !redacted.contains(leaked),
                "YAML preview leaked {leaked}: {redacted}"
            );
        }
        assert!(redacted.contains("mixed-port: 7895"));
        assert!(redacted.contains("secret: \"[REDACTED]\""));
        assert!(redacted.contains("name: US-VLESS"));
        assert!(redacted.contains("password: \"[REDACTED]\""));
    }
}
