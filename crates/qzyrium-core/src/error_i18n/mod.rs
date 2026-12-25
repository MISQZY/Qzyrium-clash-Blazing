//! Shared backend, validation, and lifecycle error classification & localization.
//!
//! Covers every desktop GPUI error pattern (via [`match_error_spec`] and [`localize_with`])
//! plus built-in Russian translations for headless/mobile callers (via [`localize_core_error`]),
//! including extra Android/JNI error strings from `CoreErrorLocalizer.kt`.

mod android_extra_ru;
mod builtin_ru;
mod matcher;

use android_extra_ru::try_localize_android_extra_ru;
#[cfg(test)]
use builtin_ru::ru_builtin_template;
use builtin_ru::translate_ru_builtin;
use matcher::match_error_kind;
use serde::Serialize;

/// Returns true when a raw error string indicates missing Administrator/elevation privileges.
pub fn is_admin_required_error(raw: &str) -> bool {
    let lower = raw.to_lowercase();
    lower.contains("administrator")
        || lower.contains("elevation")
        || lower.contains("cancelled uac")
        || lower.contains("access is denied")
        || lower.contains("администратор")
        || lower.contains("отказано в доступе")
}

/// Structured localization descriptor matching a known core/validation error string.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ErrorSpec {
    pub namespace: &'static str,
    pub key: &'static str,
    pub args: Vec<(&'static str, String)>,
}

pub(super) enum MatchKind<'a> {
    Exact(&'static str, &'static str),
    OptionalDetail {
        ns: &'static str,
        key: &'static str,
        detail: Option<&'a str>,
    },
    Args(&'static str, &'static str, Vec<(&'static str, String)>),
    Rollback {
        key: &'static str,
        error: &'a str,
        rollback: &'a str,
    },
}

pub(super) fn match_optional_detail<'a>(
    trimmed: &'a str,
    prefix: &str,
    ns: &'static str,
    key: &'static str,
) -> Option<MatchKind<'a>> {
    if trimmed == prefix {
        return Some(MatchKind::OptionalDetail {
            ns,
            key,
            detail: None,
        });
    }
    if let Some(rest) = trimmed.strip_prefix(prefix) {
        let rest = rest.trim_start();
        if let Some(detail) = rest.strip_prefix(':') {
            let detail = detail.trim();
            return Some(MatchKind::OptionalDetail {
                ns,
                key,
                detail: if detail.is_empty() {
                    None
                } else {
                    Some(detail)
                },
            });
        }
    }
    None
}

/// Match a raw error string into a structured [`ErrorSpec`] for external/JSON consumers.
pub fn match_error_spec(raw: &str) -> Option<ErrorSpec> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    match match_error_kind(trimmed)? {
        MatchKind::Exact(namespace, key) => Some(ErrorSpec {
            namespace,
            key,
            args: Vec::new(),
        }),
        MatchKind::OptionalDetail { ns, key, detail } => Some(ErrorSpec {
            namespace: ns,
            key,
            args: match detail {
                Some(d) => vec![("detail", d.to_string())],
                None => Vec::new(),
            },
        }),
        MatchKind::Args(namespace, key, args) => Some(ErrorSpec {
            namespace,
            key,
            args,
        }),
        MatchKind::Rollback {
            key,
            error,
            rollback,
        } => Some(ErrorSpec {
            namespace: "networksettings",
            key,
            args: vec![
                ("error", error.to_string()),
                ("rollback", rollback.to_string()),
            ],
        }),
    }
}

fn try_localize_with<F>(trimmed: &str, translate: &mut F, depth: usize) -> Option<String>
where
    F: FnMut(&'static str, &'static str, &[(&'static str, &str)]) -> String,
{
    match match_error_kind(trimmed)? {
        MatchKind::Exact(ns, key) => Some(translate(ns, key, &[])),
        MatchKind::OptionalDetail { ns, key, detail } => {
            let base = translate(ns, key, &[]);
            Some(match detail {
                None => base,
                Some(detail) => {
                    let base = base.strip_suffix('.').unwrap_or(&base);
                    format!("{base}: {detail}")
                }
            })
        }
        MatchKind::Args(ns, key, args) => {
            let refs: Vec<(&'static str, &str)> =
                args.iter().map(|(k, v)| (*k, v.as_str())).collect();
            Some(translate(ns, key, &refs))
        }
        MatchKind::Rollback {
            key,
            error,
            rollback,
        } => {
            let err_loc = localize_with_ref_depth(error, translate, depth + 1);
            let rb_loc = localize_with_ref_depth(rollback, translate, depth + 1);
            Some(translate(
                "networksettings",
                key,
                &[("error", &err_loc), ("rollback", &rb_loc)],
            ))
        }
    }
}

fn localize_with_ref_depth<F>(raw: &str, translate: &mut F, depth: usize) -> String
where
    F: FnMut(&'static str, &'static str, &[(&'static str, &str)]) -> String,
{
    const MAX_ROLLBACK_RECURSION_DEPTH: usize = 4;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if depth >= MAX_ROLLBACK_RECURSION_DEPTH {
        return raw.to_string();
    }
    try_localize_with(trimmed, translate, depth).unwrap_or_else(|| raw.to_string())
}

/// Translate known backend, validation, and lifecycle error messages using a caller-supplied
/// `(namespace, key, args) -> String` lookup callback (handles recursion for rollback markers).
/// Unknown or already-localized strings pass through unchanged.
pub fn localize_with<F>(raw: &str, mut translate: F) -> String
where
    F: FnMut(&'static str, &'static str, &[(&'static str, &str)]) -> String,
{
    localize_with_ref_depth(raw, &mut translate, 0)
}

/// Translate known core/validation/lifecycle error messages into Russian when `locale` starts
/// with `"ru"` (case-insensitive). Other locales, unknown strings, and already-localized messages
/// pass through unchanged.
pub fn localize_core_error(raw: &str, locale: &str) -> String {
    if !locale.trim().to_ascii_lowercase().starts_with("ru") {
        return raw.to_string();
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return raw.to_string();
    }
    try_localize_with(trimmed, &mut translate_ru_builtin, 0)
        .or_else(|| try_localize_android_extra_ru(trimmed))
        .unwrap_or_else(|| raw.to_string())
}

pub(super) fn interpolate_args(template: &str, args: &[(&str, &str)]) -> String {
    let mut out = template.to_string();
    for (k, v) in args {
        let placeholder = format!("{{{k}}}");
        out = out.replace(&placeholder, v);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_exact_args_and_optional_detail_specs() {
        assert_eq!(
            match_error_spec("Payload is required"),
            Some(ErrorSpec {
                namespace: "rules",
                key: "errPayloadRequired",
                args: vec![],
            })
        );
        assert_eq!(
            match_error_spec(
                "Configured port is already in use by another application: bind: 7890"
            ),
            Some(ErrorSpec {
                namespace: "app",
                key: "errPortInUse",
                args: vec![("detail", "bind: 7890".into())],
            })
        );
        assert_eq!(
            match_error_spec("Invalid expected HTTP status code 'abc' for Google"),
            Some(ErrorSpec {
                namespace: "networksettings",
                key: "errInvalidServiceStatus",
                args: vec![("code", "abc".into()), ("name", "Google".into())],
            })
        );
        assert_eq!(match_error_spec("Some unknown error"), None);
        assert_eq!(match_error_spec("   "), None);
    }

    #[test]
    fn localizes_core_errors_in_ru_with_detail_and_rollback_recursion() {
        assert_eq!(
            localize_core_error(
                "Configured port is already in use by another application: bind: 7890",
                "ru"
            ),
            "Указанный порт уже используется другим приложением: bind: 7890"
        );
        assert_eq!(
            localize_core_error(
                "Mihomo core failed to start: bad config. Settings rollback: Mihomo is not running",
                "ru-RU"
            ),
            "Не удалось запустить ядро: bad config. Ошибка отката настроек: Ядро VPN не запущено."
        );
        assert_eq!(
            localize_core_error("Payload cannot be empty", "ru"),
            "Укажите значение правила"
        );
        assert_eq!(
            localize_core_error("Invalid port range", "ru"),
            "Некорректный диапазон портов"
        );
        assert_eq!(
            localize_core_error("Invalid settings JSON: EOF", "ru"),
            "Некорректный JSON настроек: EOF"
        );
        assert_eq!(
            localize_core_error("Invalid customRules JSON: bad", "ru"),
            "Некорректный JSON пользовательских правил: bad"
        );
        assert_eq!(
            localize_core_error("Rule type is required", "ru"),
            "Укажите тип правила"
        );
        assert_eq!(
            localize_core_error(
                "Subscription blocked by security policy: Blocked host: 127.0.0.1",
                "ru"
            ),
            "Подписка заблокирована политикой безопасности: Хост заблокирован политикой безопасности: 127.0.0.1"
        );
        assert_eq!(localize_core_error("HTTP 503", "ru"), "Ошибка HTTP 503");
        assert_eq!(
            localize_core_error("delayTestUrl must be a valid URL", "ru"),
            "URL проверки задержки должен начинаться с http:// или https://."
        );
        assert_eq!(
            localize_core_error(
                "delayTestUrl must be a valid http:// or https:// URL without credentials",
                "ru"
            ),
            "URL проверки задержки должен начинаться с http:// или https://."
        );
    }

    #[test]
    fn passes_through_non_ru_and_already_localized_strings() {
        assert_eq!(
            localize_core_error("Payload is required", "en"),
            "Payload is required"
        );
        assert_eq!(
            localize_core_error("Payload is required", "en-US"),
            "Payload is required"
        );
        assert_eq!(
            localize_core_error("Изменения сохранены.", "ru"),
            "Изменения сохранены."
        );
        assert_eq!(
            localize_core_error("Unmapped internal error 42", "ru"),
            "Unmapped internal error 42"
        );
    }

    #[test]
    fn admin_required_error_detection_matches_en_and_ru() {
        assert!(is_admin_required_error(
            "TUN mode requires Administrator privileges"
        ));
        assert!(is_admin_required_error("User cancelled UAC"));
        assert!(is_admin_required_error("Требуются права администратора"));
        assert!(is_admin_required_error("Отказано в доступе"));
        assert!(!is_admin_required_error("Payload is required"));
    }

    #[test]
    fn every_matched_key_exists_in_builtin_ru_table() {
        let samples = [
            "Administrator privileges are required to register an elevated startup task",
            "Administrator privileges are required to remove the existing elevated startup task",
            "Failed to create elevated startup task: denied",
            "HOME environment variable not set",
            "TUN mode requires Administrator privileges",
            "TUN mode requires Qzyrium TUN Service (qzyrium-service.exe) or Administrator privileges on Windows",
            "Failed to initialize TUN network interface: tun0",
            "Configured port is already in use by another application: 7890",
            "Mihomo configuration validation failed: err",
            "Mihomo core failed to start: err",
            "Mihomo binary not found at /tmp/mihomo",
            "Mihomo is not running",
            "Mihomo process exited unexpectedly during startup",
            "Timed out waiting for Mihomo controller API",
            "Application is shutting down",
            "Invalid Mihomo version",
            "Core installation unavailable",
            "Custom PAC script must define FindProxyForURL(url, host)",
            "Administrator privileges are required to install Qzyrium TUN Service",
            "Qzyrium TUN Service installed but did not respond on IPC pipe",
            "Qzyrium TUN Service installed but failed to start: err",
            "Timed out waiting for qzyrium-service installer",
            "qzyrium-service setup failed with exit code 1",
            "Restart as administrator is only supported on Windows",
            "Windows did not return a replacement process",
            "Path does not exist: C:\\x",
            "No downloadable installer asset found for this platform in v1.0.0",
            "err. Settings rollback: rb",
            "err. Routing rollback: rb",
            "err. Profile rollback: rb",
            "err. Core rollback: rb",
            "App installer download must use HTTPS",
            "Untrusted app installer host: evil.example",
            "Payload is required",
            "Profile not found",
            "Unsupported backup format or version",
        ];
        for s in samples {
            let spec = match_error_spec(s).expect("sample should match");
            assert!(
                ru_builtin_template(spec.namespace, spec.key).is_some(),
                "missing builtin RU key ({}, {}) for {:?}",
                spec.namespace,
                spec.key,
                s
            );
        }
    }
}
