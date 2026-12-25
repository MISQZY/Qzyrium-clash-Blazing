//! Platform-agnostic, host-testable mobile bridge backed by `qzyrium-core`.
//!
//! Android JNI ([`crate::android`]) delegates to these functions so all parsing,
//! validation, config rendering, and JSON serialization logic is shared and unit-testable
//! on host platforms.

mod config;
mod globe;
mod remote;
mod rules;
mod themes;
mod updater;

pub use config::{
    bridge_build_config, bridge_build_config_with_settings,
    bridge_build_config_with_settings_result, bridge_classify_service_check,
    bridge_convert_subscription, bridge_convert_subscription_with_options,
    bridge_parse_clash_deep_link, bridge_parse_offline_proxies, bridge_parse_subscription_metadata,
    bridge_run_service_checks, bridge_run_service_checks_result, bridge_sanitize_settings_json,
    bridge_service_check_presets, checked_ports,
};
pub use globe::bridge_resolve_globe_locations;
pub use remote::{
    bridge_download_and_sanitize_background, bridge_fetch_direct_origin, bridge_fetch_profile_logo,
    bridge_fetch_subscription, bridge_fetch_subscription_with_options,
};
pub use rules::{
    bridge_collect_proxy_groups_from_yaml, bridge_merge_rule_overrides,
    bridge_parse_base_rules_from_yaml, bridge_parse_yaml_to_visual_rules,
    bridge_resolve_effective_rules, bridge_resolve_effective_rules_checked,
    bridge_serialize_rules_to_yaml, bridge_to_custom_rules, bridge_validate_rule,
};
pub use themes::{
    bridge_resolve_theme_palette, bridge_sample_theme_template, bridge_validate_custom_theme,
    bridge_validate_custom_theme_result,
};
pub use updater::{
    bridge_check_app_update, bridge_check_app_update_ex, bridge_download_geo_file,
    bridge_download_geo_file_result,
};

use qzyrium_core::log_format::{
    parse_connection_log_parts, parse_mihomo_log_line, ConnectionLogPartKind,
};
use serde_json::{json, Value};
use std::sync::OnceLock;
use std::time::Duration;

pub(crate) fn shared_runtime() -> Result<&'static tokio::runtime::Runtime, String> {
    static SHARED_RUNTIME: OnceLock<Result<tokio::runtime::Runtime, String>> = OnceLock::new();
    match SHARED_RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("qzyrium-mobile-rt")
            .enable_all()
            .build()
            .map_err(|e| format!("Failed to initialize async runtime: {e}"))
    }) {
        Ok(rt) => Ok(rt),
        Err(e) => Err(e.clone()),
    }
}

pub(crate) fn run_blocking_async<F, T>(timeout: Duration, label: &str, fut: F) -> Result<T, String>
where
    F: std::future::Future<Output = T> + Send + 'static,
    T: Send + 'static,
{
    let rt = shared_runtime()?;
    let timeout_msg = format!("{label} timed out after {}s", timeout.as_secs());
    let run = move || -> Result<T, String> {
        rt.block_on(async move {
            tokio::time::timeout(timeout, fut)
                .await
                .map_err(|_| timeout_msg)
        })
    };

    if tokio::runtime::Handle::try_current().is_ok() {
        std::thread::spawn(run)
            .join()
            .map_err(|_| format!("{label} thread panicked"))?
    } else {
        run()
    }
}

pub(super) const SERIALIZATION_ERROR_JSON: &str = r#"{"ok":false,"error":"Serialization failed"}"#;

pub(crate) fn ok_json(field: &str, value: Value) -> String {
    serde_json::to_string(&json!({
        "ok": true,
        field: value,
    }))
    .unwrap_or_else(|_| SERIALIZATION_ERROR_JSON.to_string())
}

pub(crate) fn err_json(msg: impl AsRef<str>) -> String {
    serde_json::to_string(&json!({
        "ok": false,
        "error": msg.as_ref(),
    }))
    .unwrap_or_else(|_| SERIALIZATION_ERROR_JSON.to_string())
}

macro_rules! parse_optional_json_vec {
    ($raw:expr, $label:expr) => {{
        let raw: &str = $raw;
        if raw.trim().is_empty() {
            Ok(Vec::new())
        } else {
            serde_json::from_str(raw).map_err(|e| format!("Invalid {} JSON: {e}", $label))
        }
    }};
}

macro_rules! parse_json_vec {
    ($raw:expr, $label:expr) => {
        match parse_optional_json_vec!($raw, $label) {
            Ok(v) => v,
            Err(e) => return crate::bridge::err_json(e),
        }
    };
}

pub(super) use parse_json_vec;
pub(super) use parse_optional_json_vec;

pub fn bridge_core_version() -> &'static str {
    qzyrium_core::core_version()
}

pub fn bridge_localize_core_error(raw: &str, locale: &str) -> String {
    qzyrium_core::error_i18n::localize_core_error(raw, locale)
}

pub fn bridge_encrypt_backup_json(plaintext_json: &str, password: &str) -> String {
    match qzyrium_core::backup::encrypt_backup_json(plaintext_json, password) {
        Ok(payload) => ok_json("payload", Value::String(payload)),
        Err(e) => err_json(e.to_string()),
    }
}

pub fn bridge_decrypt_backup_json(raw_json: &str, password: &str) -> String {
    match qzyrium_core::backup::decrypt_backup_json(raw_json, password) {
        Ok(payload) => ok_json("payload", Value::String(payload)),
        Err(e) => err_json(e.to_string()),
    }
}

pub fn bridge_validate_external_url(url: &str, allow_http: bool) -> Result<String, String> {
    let trimmed = url.trim();
    let parsed = reqwest::Url::parse(trimmed).map_err(|e| format!("Invalid URL: {e}"))?;
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("URL must not contain embedded credentials".to_string());
    }
    qzyrium_core::net::validate_external_url(&parsed, allow_http).map_err(|e| e.to_string())?;
    Ok(parsed.to_string())
}

pub fn bridge_validate_external_url_result(url: &str, allow_http: bool) -> String {
    match bridge_validate_external_url(url, allow_http) {
        Ok(normalized) => ok_json("url", Value::String(normalized)),
        Err(e) => err_json(e),
    }
}

pub fn bridge_is_blocked_ip(ip: &str) -> bool {
    let cleaned = ip.trim().trim_matches(['[', ']']);
    cleaned
        .parse::<std::net::IpAddr>()
        .map(qzyrium_core::net::is_blocked_ip)
        .unwrap_or(true)
}

pub fn bridge_normalize_mobile_backup_json(raw_json: &str) -> Result<String, String> {
    qzyrium_core::backup::normalize_mobile_backup_json(raw_json).map_err(|e| e.to_string())
}

pub fn bridge_normalize_mobile_backup_json_result(raw_json: &str) -> String {
    match bridge_normalize_mobile_backup_json(raw_json) {
        Ok(payload) => ok_json("payload", Value::String(payload)),
        Err(e) => err_json(e),
    }
}

pub fn bridge_parse_mihomo_log_line(raw: &str) -> String {
    let (level, message) = parse_mihomo_log_line(raw);
    let parts_json: Vec<Value> = parse_connection_log_parts(&message)
        .unwrap_or_default()
        .into_iter()
        .map(|part| {
            let kind = part.kind.map(|k| match k {
                ConnectionLogPartKind::Source => "source",
                ConnectionLogPartKind::Arrow => "arrow",
                ConnectionLogPartKind::Destination => "destination",
                ConnectionLogPartKind::Rule => "rule",
                ConnectionLogPartKind::Proxy => "proxy",
                ConnectionLogPartKind::Node => "node",
            });
            json!({
                "text": part.text,
                "kind": kind,
            })
        })
        .collect();
    serde_json::to_string(&json!({
        "level": level,
        "message": message,
        "parts": parts_json,
    }))
    .unwrap_or_else(|_| r#"{"level":null,"message":"","parts":[]}"#.to_string())
}

#[cfg(test)]
mod tests {
    use super::updater::parse_preferred_abis_csv;
    use super::*;

    #[test]
    fn jni_port_range() {
        assert_eq!(checked_ports(1, 65535), Some((1, 65535)));
        for invalid in [-1, 0, 65536, 65537] {
            assert_eq!(checked_ports(invalid, 9095), None);
            assert_eq!(checked_ports(7890, invalid), None);
        }
    }

    #[test]
    fn android_bridge_helpers_roundtrip() {
        let yaml = "proxies:\n  - name: DE-1\n    type: ss\n    server: 1.1.1.1\n    port: 443\n    cipher: aes-256-gcm\n    password: test\nproxy-groups:\n  - name: PROXY\n    type: select\n    proxies:\n      - DE-1\nrules:\n  - MATCH,PROXY\n";
        let rendered = bridge_build_config(yaml, 7895, 9095).expect("build config");
        assert!(rendered.contains("mixed-port: 7895"));
        assert!(rendered.contains("127.0.0.1:9095"));

        let rendered_custom = bridge_build_config_with_settings(
            yaml,
            "",
            r#"[{"id":"r1","type":"DOMAIN-SUFFIX","payload":"example.com","proxy":"DIRECT","position":"top","enabled":true}]"#,
        )
        .expect("build with custom rules");
        assert!(rendered_custom.contains("DOMAIN-SUFFIX,example.com,DIRECT"));

        let offline: Value =
            serde_json::from_str(&bridge_parse_offline_proxies(yaml, "", "{}")).unwrap();
        let groups = offline["groups"].as_array().unwrap();
        assert!(groups.iter().any(|g| g["name"] == "PROXY"));

        let dl: Value = serde_json::from_str(&bridge_parse_clash_deep_link(
            "clash://install-config?url=https%3A%2F%2Fexample.com%2Fsub&name=MySub",
        ))
        .unwrap();
        assert_eq!(dl["ok"], true);
        assert_eq!(dl["url"], "https://example.com/sub");
        assert_eq!(dl["name"], "MySub");

        let ok_rule: Value =
            serde_json::from_str(&bridge_validate_rule("DOMAIN-SUFFIX", "google.com")).unwrap();
        assert_eq!(ok_rule["valid"], true);
        let bad_rule: Value =
            serde_json::from_str(&bridge_validate_rule("IP-CIDR", "not-a-cidr")).unwrap();
        assert_eq!(bad_rule["valid"], false);

        let eff: Vec<String> = serde_json::from_str(&bridge_resolve_effective_rules(
            r#"["MATCH,PROXY"]"#,
            r#"[{"id":"r2","type":"DOMAIN","payload":"a.com","proxy":"DIRECT","position":"top","enabled":true}]"#,
        ))
        .unwrap();
        assert_eq!(eff, vec!["DOMAIN,a.com,DIRECT", "MATCH,PROXY"]);
        assert!(!bridge_core_version().is_empty());

        let parsed_log: Value = serde_json::from_str(&bridge_parse_mihomo_log_line(
            r#"time="2026-12-18T21:20:49Z" level=info msg="[TCP] 127.0.0.1:52341(app) --> example.com:443 match RuleSet(ai) using PROXY[DE-1]""#,
        ))
        .unwrap();
        assert_eq!(parsed_log["level"], "info");
        assert_eq!(
            parsed_log["message"],
            "[TCP] 127.0.0.1:52341(app) --> example.com:443 match RuleSet(ai) using PROXY[DE-1]"
        );
        let parts = parsed_log["parts"].as_array().unwrap();
        assert!(parts
            .iter()
            .any(|p| p["kind"] == "arrow" && p["text"] == "→"));
        assert!(parts
            .iter()
            .any(|p| p["kind"] == "destination" && p["text"] == "example.com:443"));
        assert!(parts
            .iter()
            .any(|p| p["kind"] == "node" && p["text"] == "DE-1"));

        let globe_raw = bridge_resolve_globe_locations(
            yaml,
            "",
            r#"[{"name":"PROXY","type":"Selector","now":"DE-1","all":["DE-1"],"hidden":false}]"#,
            r#"{"DE-1":{"name":"DE-1","type":"Shadowsocks","delay":42,"udp":true}}"#,
            r#"[{"chains":["DE-1","PROXY"]}]"#,
            "",
            "RU",
            "rule",
            true,
        );
        let globe: Value = serde_json::from_str(&globe_raw).unwrap();
        assert_eq!(globe["origin"]["countryCode"], "RU");
        let routes = globe["routes"].as_array().unwrap();
        assert_eq!(routes.len(), 1);
        assert_eq!(routes[0]["to"]["countryCode"], "DE");
        assert_eq!(routes[0]["delay"], 42);
    }

    #[test]
    fn check_app_update_ex_parses_options_and_validates_target() {
        assert_eq!(
            parse_preferred_abis_csv(" arm64-v8a , , armeabi-v7a,x86_64 "),
            vec!["arm64-v8a", "armeabi-v7a", "x86_64"]
        );
        assert!(parse_preferred_abis_csv(" , ").is_empty());

        let ex_raw = bridge_check_app_update_ex(
            "unsupported",
            "0.2.0",
            "arm64-v8a,armeabi-v7a",
            "http://127.0.0.1:7895",
        );
        let ex_json: Value = serde_json::from_str(&ex_raw).unwrap();
        assert_eq!(ex_json["ok"], false);
        assert!(ex_json["error"]
            .as_str()
            .unwrap()
            .contains("Unsupported update target: unsupported"));

        // Legacy wrapper delegates cleanly to bridge_check_app_update_ex
        assert_eq!(bridge_check_app_update("unsupported", "0.2.0"), ex_raw);

        // Non-empty invalid fallback_proxy must fail closed before network I/O
        for bad_proxy in [
            "https://127.0.0.1:7895",
            "http://evil.example:8080",
            "http://user:pass@127.0.0.1:7895",
            "0",
        ] {
            let bad_upd: Value = serde_json::from_str(&bridge_check_app_update_ex(
                "android",
                "0.2.0",
                "arm64-v8a",
                bad_proxy,
            ))
            .unwrap();
            assert_eq!(
                bad_upd["ok"], false,
                "expected proxy rejection for {bad_proxy}"
            );
        }
    }

    #[test]
    fn parse_subscription_metadata_handles_headers_and_yaml_fallback() {
        // Full header set: case-insensitive names, userinfo, base64 title & announce, logo, supportUrl, interval, flags.
        let headers_json = serde_json::to_string(&json!({
            "Subscription-Userinfo": "upload=1048576; download=2097152; total=10737418240; expire=1893456000",
            "Profile-Title": "base64:UXp5cml1bSBWUE4=",
            "Profile-Update-Interval": "12",
            "Profile-Logo": "https://cdn.example.com/logo.png",
            "Announce": "base64:SGVsbG8gVXNlcnMh",
            "Support-Url": "https://t.me/qzyrium_support",
            "Display-Mode": "single",
            "Protocols-Hidden": "true",
            "X-Hwid-Max-Devices-Reached": "1"
        }))
        .unwrap();
        let yaml_with_comment = "#profile-title: FallbackName\nproxies: []\n";

        let parsed: Value = serde_json::from_str(&bridge_parse_subscription_metadata(
            &headers_json,
            yaml_with_comment,
        ))
        .unwrap();
        assert_eq!(parsed["title"], "Qzyrium VPN");
        assert_eq!(parsed["commentTitle"], "FallbackName");
        assert_eq!(parsed["upload"], 1_048_576);
        assert_eq!(parsed["download"], 2_097_152);
        assert_eq!(parsed["total"], 10_737_418_240u64);
        assert_eq!(parsed["expire"], 1_893_456_000u64);
        assert_eq!(parsed["updateInterval"], 720);
        assert_eq!(parsed["profileLogo"], "https://cdn.example.com/logo.png");
        assert_eq!(parsed["announce"], "Hello Users!");
        assert_eq!(parsed["supportUrl"], "https://t.me/qzyrium_support");
        assert_eq!(parsed["displayMode"], "single");
        assert_eq!(parsed["protocolsHidden"], true);
        assert_eq!(parsed["deviceStatus"], "limit");

        // YAML comment fallback when headers are empty or invalid JSON.
        let fallback: Value = serde_json::from_str(&bridge_parse_subscription_metadata(
            "not-valid-json",
            "# profile-title: base64:Q29tbWVudCBUaXRsZQ==\nproxies: []\n",
        ))
        .unwrap();
        assert_eq!(fallback["title"], "Comment Title");
        assert_eq!(fallback["commentTitle"], "Comment Title");
        assert!(fallback["upload"].is_null());
        assert!(fallback["profileLogo"].is_null());
        assert!(fallback["announce"].is_null());

        // Empty inputs stay valid JSON with null fields.
        let empty: Value =
            serde_json::from_str(&bridge_parse_subscription_metadata("", "")).unwrap();
        assert!(empty["title"].is_null());
        assert!(empty["commentTitle"].is_null());

        // Counters exceeding i64::MAX are clamped to i64::MAX so Kotlin Long never overflows.
        let huge_headers = serde_json::to_string(&json!({
            "Subscription-Userinfo": "upload=18446744073709551615; download=9223372036854775808; total=18446744073709551615; expire=10000000000000000000"
        }))
        .unwrap();
        let clamped: Value =
            serde_json::from_str(&bridge_parse_subscription_metadata(&huge_headers, "")).unwrap();
        assert_eq!(clamped["upload"], i64::MAX);
        assert_eq!(clamped["download"], i64::MAX);
        assert_eq!(clamped["total"], i64::MAX);
        assert_eq!(clamped["expire"], i64::MAX);
    }

    #[test]
    fn convert_subscription_with_options_roundtrips_manual_and_capped_auto() {
        let uris = "vless://b0e00810-7212-4f36-a3ec-fec0b021d7b3@node1.com:443?type=tcp#A\n\
                    vless://b0e00810-7212-4f36-a3ec-fec0b021d7b3@node2.com:443?type=tcp#B\n\
                    vless://b0e00810-7212-4f36-a3ec-fec0b021d7b3@node3.com:443?type=tcp#C";
        let manual = bridge_convert_subscription_with_options(uris, false, 600, 0).unwrap();
        assert!(!manual.contains("url-test"));
        assert!(manual.contains("PROXY"));

        let auto = bridge_convert_subscription_with_options(uris, true, 1800, 2).unwrap();
        assert!(auto.contains("url-test"));
        assert!(auto.contains("interval: 1800"));
        assert!(auto.contains("lazy: true"));
    }

    #[test]
    fn service_check_presets_returns_geocheck_and_default_targets() {
        let raw = bridge_service_check_presets();
        let parsed: Value = serde_json::from_str(&raw).unwrap();

        let geocheck = parsed["geocheck"].as_array().expect("geocheck array");
        assert_eq!(geocheck.len(), 10);
        assert_eq!(geocheck[0]["id"], "netflix");
        assert_eq!(geocheck[0]["kind"], "regional");
        assert_eq!(geocheck[0]["preset"], "netflix");
        assert!(geocheck.iter().any(|t| t["id"] == "chatgpt"));
        assert!(geocheck
            .iter()
            .any(|t| t["id"] == "telegram" && t["kind"] == "http"));

        let default = parsed["default"].as_array().expect("default array");
        assert_eq!(default.len(), 7);
        assert_eq!(default[0]["id"], "cloudflare");
        assert_eq!(default[0]["expected"], "204");
        assert!(default.iter().any(|t| t["id"] == "github"));
    }

    #[test]
    fn custom_theme_validation_and_template_roundtrip() {
        let template = bridge_sample_theme_template();
        let validated = bridge_validate_custom_theme(&template).expect("sample template is valid");
        let parsed: Value = serde_json::from_str(&validated).unwrap();
        assert_eq!(parsed["id"], "arctic-ocean");
        assert_eq!(parsed["mode"], "dark");
        assert_eq!(parsed["colors"]["--primary"], "#38bdf8");

        // Legacy desktop `base` / `tokens` format and Android's extra `builtIn` field normalize cleanly.
        let legacy_raw = serde_json::to_string(&json!({
            "id": "sunset-light",
            "name": "Sunset Light",
            "base": "light",
            "tokens": { "--primary": "#ff6600" },
            "builtIn": false
        }))
        .unwrap();
        let res_raw = bridge_validate_custom_theme_result(&legacy_raw);
        let res: Value = serde_json::from_str(&res_raw).unwrap();
        assert_eq!(res["ok"], true);
        assert_eq!(res["theme"]["id"], "sunset-light");
        assert_eq!(res["theme"]["mode"], "light");
        assert_eq!(res["theme"]["colors"]["--primary"], "#ff6600");

        // Built-in ID conflict is rejected.
        let builtin_err = bridge_validate_custom_theme(
            r##"{"id":"dark","name":"Override","mode":"dark","colors":{"--primary":"#fff"}}"##,
        )
        .unwrap_err();
        assert!(builtin_err.contains("built-in"));

        // Invalid CSS values (CSS injection vectors) are rejected by qzyrium-core.
        for bad_css in [
            "url(https://evil.example/x.png)",
            "expression(alert(1))",
            "#fff; background: red",
            "image-set(url(a) 1x)",
            "/* comment */ #fff",
            "@import 'a.css'",
            "#fff !important",
        ] {
            let payload = serde_json::to_string(&json!({
                "id": "bad-css",
                "name": "Bad CSS",
                "mode": "dark",
                "colors": { "--primary": bad_css }
            }))
            .unwrap();
            assert!(
                bridge_validate_custom_theme(&payload).is_err(),
                "expected CSS rejection for: {bad_css}"
            );
            let wrapped: Value =
                serde_json::from_str(&bridge_validate_custom_theme_result(&payload)).unwrap();
            assert_eq!(wrapped["ok"], false);
            assert!(wrapped["error"]
                .as_str()
                .unwrap()
                .contains("Unsafe or invalid CSS value"));
        }

        // Invalid token key, invalid mode, malformed JSON, and oversized payload fail cleanly.
        assert!(bridge_validate_custom_theme(
            r##"{"id":"ok-id","name":"Ok","mode":"dark","colors":{"primary":"#fff"}}"##
        )
        .is_err());
        assert!(bridge_validate_custom_theme(
            r##"{"id":"ok-id","name":"Ok","mode":"neon","colors":{"--primary":"#fff"}}"##
        )
        .is_err());
        assert!(bridge_validate_custom_theme("not-json").is_err());

        let oversized = " ".repeat(256 * 1024 + 1);
        let size_err = bridge_validate_custom_theme(&oversized).unwrap_err();
        assert!(size_err.contains("256 KiB"));
    }

    #[test]
    fn service_check_classification_bridge_handles_regional_and_content() {
        let nf_target = r#"{"id":"netflix","name":"Netflix","url":"https://www.netflix.com/title/70143836","expected":"200","kind":"regional","preset":"netflix"}"#;
        let nf_res: Value = serde_json::from_str(&bridge_classify_service_check(
            nf_target,
            404,
            "",
            "https://www.netflix.com/title/70143836",
            "US",
        ))
        .expect("valid json");
        assert_eq!(nf_res["needsNetflixOriginalsProbe"], true);
        assert_eq!(nf_res["status"], "blocked");
        assert_eq!(nf_res["region"], "US");

        let yt_target = r#"{"id":"youtube-premium","name":"YouTube","url":"https://www.youtube.com/premium","expected":"200","kind":"regional","preset":"youtube-premium"}"#;
        let yt_res: Value = serde_json::from_str(&bridge_classify_service_check(
            yt_target,
            200,
            r#"{"countryCode":"nl"} YouTube Premium ad-free"#,
            "https://www.youtube.com/premium",
            "",
        ))
        .expect("valid json");
        assert_eq!(yt_res["status"], "available");
        assert_eq!(yt_res["region"], "NL");
        assert_eq!(yt_res["needsNetflixOriginalsProbe"], false);
    }

    #[test]
    fn encrypted_backup_bridge_roundtrip_and_wrong_password() {
        let plain = r#"{"format":"qzyrium-backup","version":1,"settings":{},"profiles":[]}"#;
        let enc_res: Value =
            serde_json::from_str(&bridge_encrypt_backup_json(plain, "secret-pass")).unwrap();
        assert_eq!(enc_res["ok"], true);
        let encrypted = enc_res["payload"].as_str().unwrap();

        let dec_res: Value =
            serde_json::from_str(&bridge_decrypt_backup_json(encrypted, "secret-pass")).unwrap();
        assert_eq!(dec_res["ok"], true);
        assert_eq!(dec_res["payload"].as_str().unwrap(), plain);

        let bad_res: Value =
            serde_json::from_str(&bridge_decrypt_backup_json(encrypted, "wrong")).unwrap();
        assert_eq!(bad_res["ok"], false);
        assert!(bad_res["error"]
            .as_str()
            .unwrap()
            .contains("Incorrect backup password"));
    }

    #[test]
    fn ssrf_url_and_ip_bridge_enforces_core_policy() {
        assert!(bridge_validate_external_url("https://example.com/sub", false).is_ok());
        assert!(bridge_validate_external_url("http://example.com/sub", false).is_err());
        assert!(bridge_validate_external_url("http://example.com/sub", true).is_ok());
        assert!(bridge_validate_external_url("https://127.0.0.1/secret", false).is_err());
        assert!(bridge_validate_external_url("https://localhost./secret", false).is_err());
        assert!(bridge_validate_external_url("https://user:pass@example.com/sub", false).is_err());

        let url_ok: Value = serde_json::from_str(&bridge_validate_external_url_result(
            "https://example.com/",
            false,
        ))
        .unwrap();
        assert_eq!(url_ok["ok"], true);
        assert_eq!(url_ok["url"], "https://example.com/");

        for blocked in [
            "127.0.0.1",
            "10.0.0.1",
            "198.18.0.1",
            "::1",
            "[::1]",
            "::ffff:0:127.0.0.1",
            "2002:7f00:1::1",
            "2001:0000:4136:e378:8000:63bf:3fff:fdd2",
            "64:ff9b:1::1",
            "not-an-ip",
            "",
        ] {
            assert!(
                bridge_is_blocked_ip(blocked),
                "expected blocked IP: {blocked}"
            );
        }
        assert!(!bridge_is_blocked_ip("1.1.1.1"));
        assert!(!bridge_is_blocked_ip("2606:4700:4700::1111"));
    }

    #[test]
    fn geo_backup_and_service_check_bridges_validate_inputs_synchronously() {
        // Geo download bridge rejects unsupported file, SSRF mirrors, and invalid proxy before touching network
        assert!(bridge_download_geo_file("../etc/passwd", "/tmp", "", "").is_err());
        assert!(bridge_download_geo_file("country.mmdb", "", "", "").is_err());
        assert!(bridge_download_geo_file(
            "country.mmdb",
            "/tmp/qzyrium-test-unused",
            "",
            "http://evil.example:8080"
        )
        .is_err());
        let bad_geo_proxy: Value = serde_json::from_str(&bridge_download_geo_file_result(
            "country.mmdb",
            "/tmp/qzyrium-test-unused",
            "",
            "socks5://127.0.0.1:7895",
        ))
        .unwrap();
        assert_eq!(bad_geo_proxy["ok"], false);
        assert_eq!(bad_geo_proxy["blocked"], false);
        let blocked_geo: Value = serde_json::from_str(&bridge_download_geo_file_result(
            "country.mmdb",
            "/tmp/qzyrium-test-unused",
            "https://127.0.0.1/?url={url}",
            "",
        ))
        .unwrap();
        assert_eq!(blocked_geo["ok"], false);
        assert_eq!(blocked_geo["blocked"], true);

        // Mobile backup normalization bridge converts Desktop minutes to hours
        let desktop_json = serde_json::to_string(&json!({
            "format": "qzyrium-backup",
            "version": 1,
            "settings": {},
            "profiles": [{
                "id": "p1",
                "name": "Desk",
                "updateInterval": 720
            }]
        }))
        .unwrap();
        let norm_raw = bridge_normalize_mobile_backup_json(&desktop_json).unwrap();
        let norm: Value = serde_json::from_str(&norm_raw).unwrap();
        assert_eq!(norm["format"], "qzyrium-android-backup");
        assert_eq!(norm["profiles"][0]["updateIntervalHours"], 12);
        assert!(bridge_normalize_mobile_backup_json("{}").is_err());

        // Service check bridge rejects port 0, malformed JSON, and SSRF targets synchronously
        assert!(bridge_run_service_checks(0, "", "[]").is_err());
        assert!(bridge_run_service_checks(7895, "", "not-json").is_err());
        let ssrf_targets =
            r#"[{"id":"bad","name":"Bad","url":"https://127.0.0.1/admin","expected":"200"}]"#;
        let ssrf_res: Value =
            serde_json::from_str(&bridge_run_service_checks_result(7895, "", ssrf_targets))
                .unwrap();
        assert_eq!(ssrf_res["ok"], false);
    }

    #[test]
    fn localize_core_error_translates_ru_and_passes_through_en() {
        let raw = "Profile not found";
        let ru = bridge_localize_core_error(raw, "ru");
        assert_ne!(ru, raw);
        assert!(ru.contains("Профиль"));
        assert_eq!(bridge_localize_core_error(raw, "en"), raw);
        assert_eq!(
            bridge_localize_core_error("Custom unknown error", "ru"),
            "Custom unknown error"
        );
    }

    #[test]
    fn resolve_theme_palette_handles_builtin_custom_and_invalid_json() {
        let dark: Value =
            serde_json::from_str(&bridge_resolve_theme_palette("dark", false, "")).unwrap();
        assert_eq!(dark["ok"], true);
        assert_eq!(dark["palette"]["id"], "dark");
        assert_eq!(dark["palette"]["mode"], "dark");
        let dark_routes = dark["palette"]["globeRoutes"].as_array().unwrap();
        assert!(dark_routes.len() >= 6 && dark_routes.len() < 12);
        let raw_green = qzyrium_core::themes::palette::globe_route_color(0, true).to_argb_u32();
        assert!(!dark_routes
            .iter()
            .any(|v| v.as_u64() == Some(raw_green as u64)));

        let light: Value =
            serde_json::from_str(&bridge_resolve_theme_palette("light", true, "")).unwrap();
        assert_eq!(light["ok"], true);
        assert_eq!(light["palette"]["id"], "light");
        assert_eq!(light["palette"]["mode"], "light");

        let sys_light: Value =
            serde_json::from_str(&bridge_resolve_theme_palette("system", false, "")).unwrap();
        assert_eq!(sys_light["palette"]["mode"], "light");
        let sys_dark: Value =
            serde_json::from_str(&bridge_resolve_theme_palette("system", true, "")).unwrap();
        assert_eq!(sys_dark["palette"]["mode"], "dark");

        let template = bridge_sample_theme_template();
        let custom: Value = serde_json::from_str(&bridge_resolve_theme_palette(
            "arctic-ocean",
            true,
            &template,
        ))
        .unwrap();
        assert_eq!(custom["ok"], true);
        assert_eq!(custom["palette"]["id"], "arctic-ocean");
        assert_eq!(custom["palette"]["mode"], "dark");

        // Invalid custom pack JSON safely falls back to built-in dark palette.
        let fallback: Value = serde_json::from_str(&bridge_resolve_theme_palette(
            "arctic-ocean",
            false,
            "not-json",
        ))
        .unwrap();
        assert_eq!(fallback["ok"], true);
        assert_eq!(fallback["palette"]["id"], "dark");
    }

    #[test]
    fn sanitize_settings_json_normalizes_and_validates() {
        let ok: Value = serde_json::from_str(&bridge_sanitize_settings_json(
            r#"{"kernel":{"mixedPort":7899}}"#,
        ))
        .unwrap();
        assert_eq!(ok["ok"], true);
        assert_eq!(ok["settings"]["kernel"]["mixedPort"], 7899);
        assert!(ok["settings"]["kernel"]["controllerPort"].is_u64());

        let bad_json: Value =
            serde_json::from_str(&bridge_sanitize_settings_json("{not-json")).unwrap();
        assert_eq!(bad_json["ok"], false);
        assert!(bad_json["error"]
            .as_str()
            .unwrap()
            .contains("Invalid settings JSON"));

        let bad_mirror: Value = serde_json::from_str(&bridge_sanitize_settings_json(
            r#"{"kernel":{"coreDownloadMirror":"http://127.0.0.1/mirror"}}"#,
        ))
        .unwrap();
        assert_eq!(bad_mirror["ok"], false);
        assert!(bad_mirror["error"]
            .as_str()
            .unwrap()
            .contains("coreDownloadMirror"));
    }

    #[test]
    fn remote_bridges_validate_inputs_synchronously() {
        // Subscription validation: empty, SSRF, bad proxy URL
        let empty_sub: Value =
            serde_json::from_str(&bridge_fetch_subscription("", "", "", "")).unwrap();
        assert_eq!(empty_sub["ok"], false);

        let ssrf_sub: Value = serde_json::from_str(&bridge_fetch_subscription(
            "https://127.0.0.1/sub",
            "",
            "",
            "",
        ))
        .unwrap();
        assert_eq!(ssrf_sub["ok"], false);
        assert_eq!(ssrf_sub["securityPolicy"], true);

        let http_sub: Value = serde_json::from_str(&bridge_fetch_subscription(
            "http://example.com/sub",
            "",
            "",
            "",
        ))
        .unwrap();
        assert_eq!(http_sub["ok"], false);
        assert_eq!(http_sub["securityPolicy"], true);

        let localhost_sub: Value = serde_json::from_str(&bridge_fetch_subscription(
            "http://localhost/sub",
            "",
            "",
            "",
        ))
        .unwrap();
        assert_eq!(localhost_sub["ok"], false);
        assert_eq!(localhost_sub["securityPolicy"], true);

        let bad_proxy: Value = serde_json::from_str(&bridge_fetch_subscription(
            "https://example.com/sub",
            "",
            "",
            "https://evil.example:8080",
        ))
        .unwrap();
        assert_eq!(bad_proxy["ok"], false);

        // Logo validation: empty URL, empty cache dir, plain HTTP, SSRF
        for (url, dir) in [
            ("", "/tmp/qzyrium-logo-test"),
            ("https://example.com/logo.png", ""),
            ("http://example.com/logo.png", "/tmp/qzyrium-logo-test"),
            ("https://127.0.0.1/logo.png", "/tmp/qzyrium-logo-test"),
        ] {
            let res: Value = serde_json::from_str(&bridge_fetch_profile_logo(url, dir)).unwrap();
            assert_eq!(res["ok"], false, "expected error for logo ({url}, {dir})");
        }

        // Background validation: empty URL, empty cache dir, plain HTTP, SVG, SSRF, bad proxy
        for (url, dir, proxy) in [
            ("", "/tmp/qzyrium-bg-test", ""),
            ("https://example.com/bg.png", "", ""),
            ("http://example.com/bg.png", "/tmp/qzyrium-bg-test", ""),
            ("https://example.com/bg.svg", "/tmp/qzyrium-bg-test", ""),
            ("https://127.0.0.1/bg.png", "/tmp/qzyrium-bg-test", ""),
            (
                "https://example.com/bg.png",
                "/tmp/qzyrium-bg-test",
                "http://evil.example:8080",
            ),
            (
                "https://example.com/bg.png",
                "/tmp/qzyrium-bg-test",
                "http://user:pass@127.0.0.1:7895",
            ),
        ] {
            let res: Value =
                serde_json::from_str(&bridge_download_and_sanitize_background(url, dir, proxy))
                    .unwrap();
            assert_eq!(
                res["ok"], false,
                "expected error for bg ({url}, {dir}, {proxy})"
            );
        }
    }
}
