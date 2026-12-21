//! Shared backend, validation, and lifecycle error classification & localization.
//!
//! Covers every desktop GPUI error pattern (via [`match_error_spec`] and [`localize_with`])
//! plus built-in Russian translations for headless/mobile callers (via [`localize_core_error`]),
//! including extra Android/JNI error strings from `CoreErrorLocalizer.kt`.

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

enum MatchKind<'a> {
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

fn match_optional_detail<'a>(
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

fn match_error_kind(trimmed: &str) -> Option<MatchKind<'_>> {
    // Check composite rollback markers first so optional-detail prefixes don't swallow them.
    for (marker, key) in [
        (". Settings rollback: ", "settingsRollbackError"),
        (". Routing rollback: ", "routingRollbackError"),
        (". Profile rollback: ", "profileRollbackError"),
        (". Core rollback: ", "coreRollbackError"),
    ] {
        if let Some((err_part, rb_part)) = trimmed.split_once(marker) {
            return Some(MatchKind::Rollback {
                key,
                error: err_part,
                rollback: rb_part,
            });
        }
    }

    // --- Autostart / Startup ---
    if trimmed == "Administrator privileges are required to register an elevated startup task" {
        return Some(MatchKind::Exact("app", "errAutoStartAdminRequired"));
    }
    if trimmed
        == "Administrator privileges are required to remove the existing elevated startup task"
    {
        return Some(MatchKind::Exact("app", "errAutoStartRemoveAdminRequired"));
    }
    if let Some(detail) = trimmed.strip_prefix("Failed to create elevated startup task:") {
        return Some(MatchKind::Args(
            "app",
            "errAutoStartTaskFailed",
            vec![("detail", detail.trim().to_string())],
        ));
    }
    if trimmed == "HOME environment variable not set" {
        return Some(MatchKind::Exact("app", "errHomeNotSet"));
    }

    // --- Core / TUN / Service / Elevation ---
    if let Some(m) = match_optional_detail(
        trimmed,
        "TUN mode requires Administrator privileges",
        "app",
        "errTunRequiresAdmin",
    ) {
        return Some(m);
    }
    if trimmed
        == "TUN mode requires Qzyrium TUN Service (qzyrium-service.exe) or Administrator privileges on Windows"
    {
        return Some(MatchKind::Exact("app", "errTunServiceOrAdminRequired"));
    }
    if let Some(m) = match_optional_detail(
        trimmed,
        "Failed to initialize TUN network interface",
        "app",
        "errTunInitFailed",
    ) {
        return Some(m);
    }
    if let Some(m) = match_optional_detail(
        trimmed,
        "Configured port is already in use by another application",
        "app",
        "errPortInUse",
    ) {
        return Some(m);
    }
    if let Some(m) = match_optional_detail(
        trimmed,
        "Mihomo configuration validation failed",
        "app",
        "errConfigValidationFailed",
    ) {
        return Some(m);
    }
    if let Some(m) = match_optional_detail(
        trimmed,
        "Mihomo core failed to start",
        "app",
        "coreStartupFailed",
    ) {
        return Some(m);
    }
    if let Some(path) = trimmed.strip_prefix("Mihomo binary not found at ") {
        return Some(MatchKind::Args(
            "app",
            "errCoreBinaryNotFound",
            vec![("path", path.trim().to_string())],
        ));
    }
    if trimmed == "Mihomo is not running" {
        return Some(MatchKind::Exact("app", "errCoreNotRunning"));
    }
    if trimmed == "Mihomo process exited unexpectedly during startup" {
        return Some(MatchKind::Exact("app", "errCoreExitedDuringStartup"));
    }
    if trimmed == "Timed out waiting for Mihomo controller API"
        || trimmed == "Timed out waiting for Mihomo controller to become ready"
    {
        return Some(MatchKind::Exact("app", "errCoreControllerTimeout"));
    }
    if trimmed == "Application is shutting down" {
        return Some(MatchKind::Exact("app", "errAppShuttingDown"));
    }
    if trimmed == "Invalid Mihomo version" {
        return Some(MatchKind::Exact("app", "errInvalidCoreVersion"));
    }
    if trimmed == "Core installation unavailable" {
        return Some(MatchKind::Exact("app", "errCoreInstallUnavailable"));
    }
    if trimmed == "Custom PAC script must define FindProxyForURL(url, host)" {
        return Some(MatchKind::Exact("app", "errInvalidPacScript"));
    }
    if trimmed == "Administrator privileges are required to install Qzyrium TUN Service" {
        return Some(MatchKind::Exact("app", "errTunServiceInstallAdmin"));
    }
    if trimmed == "Qzyrium TUN Service installed but did not respond on IPC pipe" {
        return Some(MatchKind::Exact("app", "errTunServiceNoResponse"));
    }
    if let Some(detail) =
        trimmed.strip_prefix("Qzyrium TUN Service installed but failed to start:")
    {
        return Some(MatchKind::Args(
            "app",
            "errTunServiceStartFailed",
            vec![("detail", detail.trim().to_string())],
        ));
    }
    if trimmed == "Timed out waiting for qzyrium-service installer" {
        return Some(MatchKind::Exact("app", "errTunServiceInstallTimeout"));
    }
    if let Some(code) = trimmed.strip_prefix("qzyrium-service setup failed with exit code ") {
        return Some(MatchKind::Args(
            "app",
            "errTunServiceSetupFailed",
            vec![("code", code.trim().to_string())],
        ));
    }
    if trimmed == "Restart as administrator is only supported on Windows" {
        return Some(MatchKind::Exact("app", "errAdminRestartWindowsOnly"));
    }
    if trimmed == "Windows did not return a replacement process" {
        return Some(MatchKind::Exact("app", "errUacNoProcess"));
    }
    if let Some(path) = trimmed.strip_prefix("Path does not exist:") {
        return Some(MatchKind::Args(
            "app",
            "errPathNotFound",
            vec![("path", path.trim().to_string())],
        ));
    }
    if let Some(ver) =
        trimmed.strip_prefix("No downloadable installer asset found for this platform in v")
    {
        return Some(MatchKind::Args(
            "networksettings",
            "noInstallerForPlatform",
            vec![("version", ver.trim().to_string())],
        ));
    }
    if trimmed == "App installer download must use HTTPS" {
        return Some(MatchKind::Exact("app", "errUpdaterHttpsOnly"));
    }
    if let Some(host) = trimmed.strip_prefix("Untrusted app installer host:") {
        return Some(MatchKind::Args(
            "app",
            "errUpdaterUntrustedHost",
            vec![("host", host.trim().to_string())],
        ));
    }

    // --- Rule editor & YAML validation ---
    let exact_rule = match trimmed {
        "Payload is required" => Some("errPayloadRequired"),
        "Payload cannot contain newlines or control characters" => Some("errPayloadControlChars"),
        "Expected valid IP or CIDR suffix (e.g. 8.8.8.8/24)" => Some("errExpectedIpOrCidrSuffix"),
        "Expected CIDR notation (e.g. 192.168.1.0/24)" => Some("errExpectedCidr"),
        "Invalid CIDR prefix length" => Some("errInvalidCidrPrefix"),
        "Expected IPv6 CIDR (e.g. 2620:0:2d0:200::7/32)" => Some("errExpectedIpv6Cidr"),
        "Expected valid IPv4/IPv6 CIDR (e.g. 192.168.1.0/24)" => Some("errExpectedValidCidr"),
        "Expected numeric ASN (e.g. 13335)" => Some("errExpectedAsn"),
        "Expected 'tcp' or 'udp'" => Some("errExpectedNetwork"),
        "Expected country code (e.g. RU, US, CN)" => Some("errExpectedCountryCode"),
        "Logical rules must be wrapped in parentheses, e.g. ((DOMAIN,example.com),(NETWORK,UDP))" => {
            Some("errLogicalParens")
        }
        "Logical rule must contain at least one clause" => Some("errLogicalEmpty"),
        "NOT rule expects exactly 1 clause" => Some("errLogicalNotCount"),
        "Enter a hostname without protocol, slashes, commas, or spaces (e.g. example.com)" => {
            Some("errInvalidHostname")
        }
        "Domain keyword cannot contain spaces or commas" => Some("errInvalidDomainKeyword"),
        "Regex payload cannot contain commas" => Some("errRegexComma"),
        "Rule payload cannot contain commas" => Some("errPayloadComma"),
        "YAML must contain a 'rules:' sequence" => Some("errYamlMissingRules"),
        "Proxy target is required" => Some("errProxyRequired"),
        "Proxy target cannot contain commas or control characters" => Some("errProxyInvalidChars"),
        "Logical rule clause must be formatted as (TYPE,PAYLOAD)" => Some("errLogicalClauseFormat"),
        "Logical rule nesting is too deep" => Some("errLogicalNestingTooDeep"),
        _ => None,
    };
    if let Some(key) = exact_rule {
        return Some(MatchKind::Exact("rules", key));
    }
    if let Some(rt) = trimmed.strip_prefix("Unsupported rule type:") {
        return Some(MatchKind::Args(
            "rules",
            "errUnsupportedRuleType",
            vec![("ruleType", rt.trim().to_string())],
        ));
    }
    if let Some(param) = trimmed.strip_prefix("Unsupported rule parameter:") {
        return Some(MatchKind::Args(
            "rules",
            "errUnsupportedRuleParam",
            vec![("param", param.trim().to_string())],
        ));
    }
    if let Some(rt) = trimmed.strip_suffix(" rule expects at least 2 clauses") {
        return Some(MatchKind::Args(
            "rules",
            "errLogicalMinCount",
            vec![("ruleType", rt.trim().to_string())],
        ));
    }
    if let Some(detail) = trimmed.strip_prefix("Invalid regular expression:") {
        return Some(MatchKind::Args(
            "rules",
            "errInvalidRegex",
            vec![("detail", detail.trim().to_string())],
        ));
    }
    if let Some(rest) = trimmed.strip_prefix("Expected integer or range (") {
        if let Some(range) = rest.strip_suffix(')') {
            return Some(MatchKind::Args(
                "rules",
                "errExpectedRange",
                vec![("range", range.to_string())],
            ));
        }
    }
    if let Some(val) = trimmed.strip_prefix("Invalid range start:") {
        return Some(MatchKind::Args(
            "rules",
            "errInvalidRangeStart",
            vec![("value", val.trim().to_string())],
        ));
    }
    if let Some(val) = trimmed.strip_prefix("Invalid range end:") {
        return Some(MatchKind::Args(
            "rules",
            "errInvalidRangeEnd",
            vec![("value", val.trim().to_string())],
        ));
    }
    if let Some(range) = trimmed.strip_prefix("Range must be within ") {
        return Some(MatchKind::Args(
            "rules",
            "errRangeOutOfBounds",
            vec![("range", range.trim().to_string())],
        ));
    }
    if let Some(val) = trimmed.strip_prefix("Invalid number:") {
        return Some(MatchKind::Args(
            "rules",
            "errInvalidNumber",
            vec![("value", val.trim().to_string())],
        ));
    }
    if let Some(range) = trimmed.strip_prefix("Value must be within ") {
        return Some(MatchKind::Args(
            "rules",
            "errValueOutOfBounds",
            vec![("range", range.trim().to_string())],
        ));
    }
    if let Some(detail) = trimmed.strip_prefix("Invalid YAML:") {
        return Some(MatchKind::Args(
            "rules",
            "errInvalidYaml",
            vec![("detail", detail.trim().to_string())],
        ));
    }

    // --- Service check target validation ---
    if let Some(rest) = trimmed.strip_prefix("Too many service check targets (max ") {
        if let Some(max) = rest.strip_suffix(')') {
            return Some(MatchKind::Args(
                "networksettings",
                "errTooManyServiceTargets",
                vec![("max", max.to_string())],
            ));
        }
    }
    if let Some(id) = trimmed.strip_prefix("Invalid or duplicate service id:") {
        return Some(MatchKind::Args(
            "networksettings",
            "errInvalidServiceId",
            vec![("id", id.trim().to_string())],
        ));
    }
    if trimmed == "Service name must contain 1-80 characters" {
        return Some(MatchKind::Exact("networksettings", "errInvalidServiceName"));
    }
    if let Some(name) = trimmed.strip_prefix("Service URL is too long (max 2048 chars):") {
        return Some(MatchKind::Args(
            "networksettings",
            "errServiceUrlTooLong",
            vec![("name", name.trim().to_string())],
        ));
    }
    if let Some(url) =
        trimmed.strip_prefix("Service URL must use HTTPS without credentials or fragments:")
    {
        return Some(MatchKind::Args(
            "networksettings",
            "errServiceUrlHttps",
            vec![("url", url.trim().to_string())],
        ));
    }
    if let Some(url) = trimmed.strip_prefix("Duplicate service URL:") {
        return Some(MatchKind::Args(
            "networksettings",
            "errDuplicateServiceUrl",
            vec![("url", url.trim().to_string())],
        ));
    }
    if let Some(rest) = trimmed.strip_prefix("Invalid service check kind '") {
        if let Some((kind, name)) = rest.split_once("' for ") {
            return Some(MatchKind::Args(
                "networksettings",
                "errInvalidServiceKind",
                vec![
                    ("kind", kind.to_string()),
                    ("name", name.trim().to_string()),
                ],
            ));
        }
    }
    if let Some(rest) = trimmed.strip_prefix("Invalid expected HTTP status code '") {
        if let Some((code, name)) = rest.split_once("' for ") {
            return Some(MatchKind::Args(
                "networksettings",
                "errInvalidServiceStatus",
                vec![
                    ("code", code.to_string()),
                    ("name", name.trim().to_string()),
                ],
            ));
        }
    }

    // --- Profiles & subscriptions ---
    let exact_profile = match trimmed {
        "Active profile not found" | "Profile not found" => Some("errProfileNotFound"),
        "Only remote profiles can be updated via URL" => Some("errOnlyRemoteUpdatable"),
        "Subscription changed during update" => Some("errSubscriptionChanged"),
        "Proxy update requested but local proxy port is unavailable" => {
            Some("errProxyPortUnavailable")
        }
        "Too many redirects while fetching subscription" => Some("errTooManyRedirects"),
        "Refused insecure HTTPS to HTTP redirect" => Some("errInsecureRedirect"),
        "Subscription response exceeds 15 MiB limit" => Some("errSubscriptionTooLarge"),
        "URL is missing hostname" => Some("errUrlMissingHost"),
        "Localhost URLs are blocked" => Some("errUrlLocalhostBlocked"),
        "Loopback, private, or link-local IP URLs are blocked" => Some("errUrlPrivateIpBlocked"),
        "No supported proxy URIs or Clash configuration found" => Some("errNoSupportedConfig"),
        "Profile YAML is empty"
        | "Profile YAML must be a mapping"
        | "Profile YAML must be a non-empty document with a mapping" => {
            Some("errInvalidProfileYaml")
        }
        "Duplicate profile id" => Some("errDuplicateProfileId"),
        "Empty URL" => Some("errEmptyUrl"),
        _ => None,
    };
    if let Some(key) = exact_profile {
        return Some(MatchKind::Exact("profiles", key));
    }
    if trimmed.starts_with("Profile not found:") {
        return Some(MatchKind::Exact("profiles", "errProfileNotFound"));
    }
    if trimmed.starts_with("Profile ") && trimmed.ends_with(" is already updating") {
        return Some(MatchKind::Exact("profiles", "errProfileAlreadyUpdating"));
    }

    // --- Settings / Backup / Themes / Localizations / Background ---
    let exact_settings = match trimmed {
        "Backup file exceeds maximum allowed size (100 MiB)"
        | "Backup JSON exceeds 100 MiB size limit"
        | "Encrypted backup payload exceeds 100 MiB size limit" => Some("errBackupTooLarge"),
        "Cannot export a backup with a missing active profile" => Some("errBackupNoActiveProfile"),
        "Unsupported backup format or version" => Some("errBackupUnsupportedFormat"),
        "Active profile is missing from backup" => Some("errBackupMissingActiveProfile"),
        "Encrypted backup requires a password" => Some("errBackupPasswordRequired"),
        "Incorrect backup password or corrupted encrypted backup" => Some("errBackupWrongPassword"),
        "Unsupported encrypted backup format or version" => {
            Some("errBackupUnsupportedEncryptedFormat")
        }
        "Unsupported encrypted backup cipher or KDF" => Some("errBackupUnsupportedCipher"),
        "Invalid PBKDF2 iteration count in encrypted backup" => Some("errBackupInvalidIterations"),
        "Invalid salt length in encrypted backup" => Some("errBackupInvalidSalt"),
        "Invalid nonce length in encrypted backup" => Some("errBackupInvalidNonce"),
        "Duplicate theme ID" => Some("errThemeDuplicateId"),
        "Theme file exceeds maximum allowed size (256 KiB)"
        | "Theme JSON exceeds 256 KiB size limit" => Some("errThemeTooLarge"),
        "Theme name must be 1-80 characters" => Some("errThemeInvalidName"),
        "Theme ID conflicts with a built-in theme" => Some("errThemeIdConflict"),
        "Theme base must be 'dark' or 'light'" => Some("errThemeInvalidBase"),
        "Theme pack must contain between 1 and 200 color tokens" => Some("errThemeInvalidTokens"),
        "Localization file exceeds maximum allowed size (2 MiB)"
        | "Localization JSON exceeds 2 MiB size limit" => Some("errLocalizationTooLarge"),
        "Localization name must be 1-80 characters" => Some("errLocalizationInvalidName"),
        "Base language must be 'en' or 'ru'" => Some("errLocalizationInvalidBase"),
        "Localization locale must be 1-32 characters" => Some("errLocalizationInvalidLocale"),
        "Background image exceeds 10 MiB size limit" => Some("errBackgroundTooLarge"),
        "Selected background path is not a regular file" => Some("errBackgroundNotFile"),
        "coreDownloadMirror must start with https://"
        | "coreDownloadMirror must be a valid https:// URL"
        | "coreDownloadMirror must be a public https:// URL"
        | "coreDownloadMirror must not include credentials, query, or fragment"
        | "coreDownloadMirror contains invalid control characters" => Some("errMirrorHttps"),
        "coreCustomRepo must be a valid GitHub 'owner/repo'" => Some("errCoreCustomRepo"),
        "coreCustomAssetPrefix contains invalid characters" => Some("errCoreCustomPrefix"),
        "coreCustomTag contains invalid characters" => Some("errCoreCustomTag"),
        "Local core channel uses a user-imported binary, not GitHub releases" => {
            Some("errCoreLocalChannel")
        }
        "Invalid Mihomo-compatible core binary (failed `-v` check)" => {
            Some("errCoreInvalidBinary")
        }
        "Selected core path is not a regular file" => Some("errCoreNotFile"),
        "Selected core binary size is invalid (max 200 MiB)" => Some("errCoreBinaryTooLarge"),
        "Core binary for the selected channel is not installed" => Some("coreChannelNotInstalled"),
        "Qzyrium TUN Service is installed but qzyrium-service.exe could not be located to sync the core binary" => {
            Some("errServiceExeMissing")
        }
        "Updated service mihomo.exe but Qzyrium TUN Service did not reach RUNNING state" => {
            Some("errServiceDidNotStart")
        }
        "User cancelled UAC or failed to launch qzyrium-service installer" => {
            Some("errUacCancelled")
        }
        "delayTestUrl must start with http:// or https://" => Some("errDelayUrlScheme"),
        "controllerSecret must be between 1 and 256 characters" => Some("errControllerSecretLen"),
        "controllerSecret contains invalid control characters" => Some("errControllerSecretChars"),
        "sysProxy.host contains invalid characters" => Some("errSysProxyHostInvalid"),
        _ => None,
    };
    if let Some(key) = exact_settings {
        return Some(MatchKind::Exact("networksettings", key));
    }
    if trimmed.starts_with("Invalid custom core GitHub repository") {
        return Some(MatchKind::Exact("networksettings", "errCoreCustomRepo"));
    }
    if trimmed.starts_with("Invalid custom core asset prefix") {
        return Some(MatchKind::Exact("networksettings", "errCoreCustomPrefix"));
    }
    if trimmed.starts_with("Invalid custom core release tag") {
        return Some(MatchKind::Exact("networksettings", "errCoreCustomTag"));
    }
    if trimmed.contains("User cancelled UAC") {
        return Some(MatchKind::Exact("networksettings", "errUacCancelled"));
    }
    if trimmed.starts_with("Unsupported background image format") {
        return Some(MatchKind::Exact(
            "networksettings",
            "errBackgroundUnsupportedFormat",
        ));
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

fn try_localize_with<F>(trimmed: &str, translate: &mut F) -> Option<String>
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
            let err_loc = localize_with_ref(error, translate);
            let rb_loc = localize_with_ref(rollback, translate);
            Some(translate(
                "networksettings",
                key,
                &[("error", &err_loc), ("rollback", &rb_loc)],
            ))
        }
    }
}

fn localize_with_ref<F>(raw: &str, translate: &mut F) -> String
where
    F: FnMut(&'static str, &'static str, &[(&'static str, &str)]) -> String,
{
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    try_localize_with(trimmed, translate).unwrap_or_else(|| raw.to_string())
}

/// Translate known backend, validation, and lifecycle error messages using a caller-supplied
/// `(namespace, key, args) -> String` lookup callback (handles recursion for rollback markers).
/// Unknown or already-localized strings pass through unchanged.
pub fn localize_with<F>(raw: &str, mut translate: F) -> String
where
    F: FnMut(&'static str, &'static str, &[(&'static str, &str)]) -> String,
{
    localize_with_ref(raw, &mut translate)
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
    try_localize_with(trimmed, &mut translate_ru_builtin)
        .or_else(|| try_localize_android_extra_ru(trimmed))
        .unwrap_or_else(|| raw.to_string())
}

fn interpolate_args(template: &str, args: &[(&str, &str)]) -> String {
    let mut out = template.to_string();
    for (k, v) in args {
        let placeholder = format!("{{{k}}}");
        out = out.replace(&placeholder, v);
    }
    out
}

fn ru_builtin_template(ns: &str, key: &str) -> Option<&'static str> {
    match (ns, key) {
        // --- app.json ---
        ("app", "coreStartupFailed") => Some("Не удалось запустить ядро"),
        ("app", "errAutoStartAdminRequired") => Some(
            "Для регистрации автозапуска с правами администратора требуются права администратора.",
        ),
        ("app", "errAutoStartRemoveAdminRequired") => Some(
            "Для удаления существующей задачи автозапуска требуются права администратора.",
        ),
        ("app", "errAutoStartTaskFailed") => {
            Some("Не удалось создать задачу автозапуска с правами администратора: {detail}")
        }
        ("app", "errHomeNotSet") => Some("Переменная окружения HOME не задана."),
        ("app", "errTunRequiresAdmin") => {
            Some("Для работы режима TUN требуются права администратора.")
        }
        ("app", "errTunServiceOrAdminRequired") => Some(
            "Для режима TUN требуется служба Qzyrium TUN Service или права администратора Windows.",
        ),
        ("app", "errTunInitFailed") => Some("Не удалось инициализировать сетевой интерфейс TUN."),
        ("app", "errPortInUse") => Some("Указанный порт уже используется другим приложением."),
        ("app", "errConfigValidationFailed") => Some("Ошибка проверки конфигурации ядра."),
        ("app", "errCoreBinaryNotFound") => Some("Исполняемый файл ядра не найден: {path}"),
        ("app", "errCoreNotRunning") => Some("Ядро VPN не запущено."),
        ("app", "errCoreExitedDuringStartup") => {
            Some("Процесс ядра неожиданно завершился во время запуска.")
        }
        ("app", "errCoreControllerTimeout") => {
            Some("Превышено время ожидания запуска API контроллера ядра.")
        }
        ("app", "errAppShuttingDown") => Some("Приложение завершает работу."),
        ("app", "errInvalidCoreVersion") => Some("Некорректный или неподдерживаемый файл ядра."),
        ("app", "errCoreInstallUnavailable") => Some("Установка ядра недоступна."),
        ("app", "errInvalidPacScript") => {
            Some("Пользовательский PAC-скрипт должен определять функцию FindProxyForURL(url, host).")
        }
        ("app", "errTunServiceInstallAdmin") => {
            Some("Для установки службы Qzyrium TUN Service требуются права администратора.")
        }
        ("app", "errTunServiceNoResponse") => {
            Some("Служба Qzyrium TUN Service установлена, но не отвечает по каналу IPC.")
        }
        ("app", "errTunServiceStartFailed") => {
            Some("Служба Qzyrium TUN Service установлена, но не удалось её запустить: {detail}")
        }
        ("app", "errTunServiceInstallTimeout") => {
            Some("Превышено время ожидания установщика службы Qzyrium TUN Service.")
        }
        ("app", "errTunServiceSetupFailed") => {
            Some("Ошибка установки службы Qzyrium TUN Service (код выхода {code}).")
        }
        ("app", "errAdminRestartWindowsOnly") => {
            Some("Перезапуск от имени администратора поддерживается только в Windows.")
        }
        ("app", "errUacNoProcess") => {
            Some("Windows не вернула дескриптор запущенного процесса с правами администратора.")
        }
        ("app", "errPathNotFound") => Some("Путь не существует: {path}"),
        ("app", "errUpdaterHttpsOnly") => {
            Some("Загрузка установщика приложения разрешена только по HTTPS.")
        }
        ("app", "errUpdaterUntrustedHost") => {
            Some("Недоверенный источник установщика приложения: {host}")
        }

        // --- rules.json ---
        ("rules", "errPayloadRequired") => Some("Укажите значение правила."),
        ("rules", "errPayloadControlChars") => {
            Some("Значение правила не может содержать переносы строк или управляющие символы.")
        }
        ("rules", "errExpectedIpOrCidrSuffix") => {
            Some("Ожидается корректный IP-адрес или CIDR-суффикс (например, 8.8.8.8/24).")
        }
        ("rules", "errExpectedCidr") => Some("Ожидается CIDR-нотация (например, 192.168.1.0/24)."),
        ("rules", "errInvalidCidrPrefix") => Some("Некорректная длина префикса CIDR."),
        ("rules", "errExpectedIpv6Cidr") => {
            Some("Ожидается IPv6 CIDR (например, 2620:0:2d0:200::7/32).")
        }
        ("rules", "errExpectedValidCidr") => {
            Some("Ожидается корректный IPv4/IPv6 CIDR (например, 192.168.1.0/24).")
        }
        ("rules", "errExpectedAsn") => Some("Ожидается числовой ASN (например, 13335)."),
        ("rules", "errExpectedNetwork") => Some("Ожидается «tcp» или «udp»."),
        ("rules", "errExpectedCountryCode") => Some("Ожидается код страны (например, RU, US, CN)."),
        ("rules", "errLogicalParens") => Some(
            "Логические правила должны быть в скобках, например ((DOMAIN,example.com),(NETWORK,UDP)).",
        ),
        ("rules", "errLogicalEmpty") => {
            Some("Логическое правило должно содержать хотя бы одно условие.")
        }
        ("rules", "errLogicalNotCount") => Some("Правило NOT должно содержать ровно 1 условие."),
        ("rules", "errLogicalMinCount") => {
            Some("Правило {ruleType} должно содержать не менее 2 условий.")
        }
        ("rules", "errInvalidHostname") => Some(
            "Введите домен без протокола, слэшей, запятых и пробелов (например, example.com).",
        ),
        ("rules", "errInvalidDomainKeyword") => {
            Some("Ключевое слово домена не может содержать пробелы или запятые.")
        }
        ("rules", "errRegexComma") => Some("Регулярное выражение не может содержать запятые."),
        ("rules", "errInvalidRegex") => Some("Некорректное регулярное выражение: {detail}"),
        ("rules", "errPayloadComma") => Some("Значение правила не может содержать запятые."),
        ("rules", "errExpectedRange") => Some("Ожидается число или диапазон ({range})."),
        ("rules", "errInvalidRangeStart") => Some("Некорректное начало диапазона: {value}"),
        ("rules", "errInvalidRangeEnd") => Some("Некорректный конец диапазона: {value}"),
        ("rules", "errRangeOutOfBounds") => Some("Диапазон должен быть в пределах {range}."),
        ("rules", "errInvalidNumber") => Some("Некорректное число: {value}"),
        ("rules", "errValueOutOfBounds") => Some("Значение должно быть в пределах {range}."),
        ("rules", "errInvalidYaml") => Some("Некорректный YAML: {detail}"),
        ("rules", "errYamlMissingRules") => Some("YAML должен содержать список «rules:»."),
        ("rules", "errProxyRequired") => Some("Укажите целевую группу или узел."),
        ("rules", "errProxyInvalidChars") => {
            Some("Имя цели не может содержать запятые или управляющие символы.")
        }
        ("rules", "errUnsupportedRuleType") => Some("Неподдерживаемый тип правила: {ruleType}"),
        ("rules", "errLogicalClauseFormat") => {
            Some("Условие логического правила должно иметь вид (ТИП,ЗНАЧЕНИЕ).")
        }
        ("rules", "errLogicalNestingTooDeep") => {
            Some("Слишком глубокая вложенность логического правила.")
        }
        ("rules", "errUnsupportedRuleParam") => Some("Неподдерживаемый параметр правила: {param}"),

        // --- profiles.json ---
        ("profiles", "errProfileNotFound") => Some("Профиль не найден."),
        ("profiles", "errOnlyRemoteUpdatable") => {
            Some("Обновлять по ссылке можно только удалённые профили.")
        }
        ("profiles", "errProfileAlreadyUpdating") => Some("Этот профиль уже обновляется."),
        ("profiles", "errSubscriptionChanged") => Some("Подписка изменилась во время обновления."),
        ("profiles", "errProxyPortUnavailable") => {
            Some("Запрошено обновление через прокси, но локальный порт прокси недоступен.")
        }
        ("profiles", "errTooManyRedirects") => {
            Some("Слишком много перенаправлений при загрузке подписки.")
        }
        ("profiles", "errInsecureRedirect") => {
            Some("Отклонено небезопасное перенаправление с HTTPS на HTTP.")
        }
        ("profiles", "errSubscriptionTooLarge") => {
            Some("Размер ответа подписки превышает лимит 15 МБ.")
        }
        ("profiles", "errUrlMissingHost") => Some("В URL отсутствует имя хоста."),
        ("profiles", "errUrlLocalhostBlocked") => Some("Ссылки на localhost заблокированы."),
        ("profiles", "errUrlPrivateIpBlocked") => {
            Some("Ссылки на локальные и приватные IP-адреса заблокированы.")
        }
        ("profiles", "errNoSupportedConfig") => {
            Some("Не найдено поддерживаемых прокси-ссылок или конфигурации Clash.")
        }
        ("profiles", "errInvalidProfileYaml") => {
            Some("YAML профиля должен быть непустым словарём.")
        }
        ("profiles", "errDuplicateProfileId") => Some("Дублирующийся идентификатор профиля."),
        ("profiles", "errEmptyUrl") => Some("URL не может быть пустым."),

        // --- networksettings.json ---
        ("networksettings", "noInstallerForPlatform") => {
            Some("Для этой платформы не найден установочный файл версии v{version}.")
        }
        ("networksettings", "settingsRollbackError") => {
            Some("{error}. Ошибка отката настроек: {rollback}")
        }
        ("networksettings", "routingRollbackError") => {
            Some("{error}. Ошибка отката маршрутизации: {rollback}")
        }
        ("networksettings", "profileRollbackError") => {
            Some("{error}. Ошибка отката профиля: {rollback}")
        }
        ("networksettings", "coreRollbackError") => Some("{error}. Ошибка отката ядра: {rollback}"),
        ("networksettings", "errTooManyServiceTargets") => {
            Some("Слишком много сервисов для проверки (максимум {max}).")
        }
        ("networksettings", "errInvalidServiceId") => {
            Some("Некорректный или дублирующийся идентификатор сервиса: {id}")
        }
        ("networksettings", "errInvalidServiceName") => {
            Some("Название сервиса должно содержать от 1 до 80 символов.")
        }
        ("networksettings", "errServiceUrlTooLong") => {
            Some("URL сервиса слишком длинный (максимум 2048 символов): {name}")
        }
        ("networksettings", "errServiceUrlHttps") => {
            Some("URL сервиса должен использовать HTTPS без учётных данных и фрагментов: {url}")
        }
        ("networksettings", "errDuplicateServiceUrl") => {
            Some("Такой URL сервиса уже добавлен: {url}")
        }
        ("networksettings", "errInvalidServiceKind") => {
            Some("Некорректный тип проверки «{kind}» для сервиса {name}.")
        }
        ("networksettings", "errInvalidServiceStatus") => {
            Some("Некорректный ожидаемый HTTP-код «{code}» для сервиса {name}.")
        }
        ("networksettings", "errBackupTooLarge") => {
            Some("Файл резервной копии превышает лимит 100 МБ.")
        }
        ("networksettings", "errBackupNoActiveProfile") => {
            Some("Невозможно создать резервную копию без активного профиля.")
        }
        ("networksettings", "errBackupUnsupportedFormat") => {
            Some("Неподдерживаемый формат или версия резервной копии.")
        }
        ("networksettings", "errBackupMissingActiveProfile") => {
            Some("В резервной копии отсутствует активный профиль.")
        }
        ("networksettings", "errBackupPasswordRequired") => {
            Some("Эта резервная копия зашифрована. Введите пароль выше перед восстановлением.")
        }
        ("networksettings", "errBackupWrongPassword") => {
            Some("Неверный пароль резервной копии или файл повреждён.")
        }
        ("networksettings", "errBackupUnsupportedEncryptedFormat") => {
            Some("Неподдерживаемый формат или версия зашифрованной резервной копии.")
        }
        ("networksettings", "errBackupUnsupportedCipher") => {
            Some("Неподдерживаемый алгоритм шифрования или KDF в резервной копии.")
        }
        ("networksettings", "errBackupInvalidIterations") => {
            Some("Некорректное число итераций PBKDF2 в зашифрованной резервной копии.")
        }
        ("networksettings", "errBackupInvalidSalt") => {
            Some("Некорректная длина соли в зашифрованной резервной копии.")
        }
        ("networksettings", "errBackupInvalidNonce") => {
            Some("Некорректная длина nonce в зашифрованной резервной копии.")
        }
        ("networksettings", "errThemeDuplicateId") => {
            Some("Резервная копия содержит дублирующийся идентификатор темы.")
        }
        ("networksettings", "errThemeTooLarge") => Some("Файл темы превышает лимит 256 КБ."),
        ("networksettings", "errThemeInvalidName") => {
            Some("Название темы должно содержать от 1 до 80 символов.")
        }
        ("networksettings", "errThemeIdConflict") => {
            Some("Идентификатор темы конфликтует со встроенной темой.")
        }
        ("networksettings", "errThemeInvalidBase") => {
            Some("Базовая тема должна быть «dark» или «light».")
        }
        ("networksettings", "errThemeInvalidTokens") => {
            Some("Набор темы должен содержать от 1 до 200 цветовых токенов.")
        }
        ("networksettings", "errLocalizationTooLarge") => {
            Some("Файл локализации превышает лимит 2 МБ.")
        }
        ("networksettings", "errLocalizationInvalidName") => {
            Some("Название локализации должно содержать от 1 до 80 символов.")
        }
        ("networksettings", "errLocalizationInvalidBase") => {
            Some("Базовый язык должен быть «en» или «ru».")
        }
        ("networksettings", "errLocalizationInvalidLocale") => {
            Some("Код локали должен содержать от 1 до 32 символов.")
        }
        ("networksettings", "errBackgroundTooLarge") => {
            Some("Изображение фона превышает лимит 10 МБ.")
        }
        ("networksettings", "errBackgroundUnsupportedFormat") => Some(
            "Неподдерживаемый формат изображения фона (поддерживаются только PNG, JPEG и WebP).",
        ),
        ("networksettings", "errBackgroundNotFile") => {
            Some("Выбранный путь фона не является обычным файлом.")
        }
        ("networksettings", "errMirrorHttps") => Some(
            "Зеркало загрузки ядра должно быть публичным https:// URL без учётных данных и параметров.",
        ),
        ("networksettings", "errCoreCustomRepo") => {
            Some("Некорректный GitHub-репозиторий ядра (ожидается формат owner/repo).")
        }
        ("networksettings", "errCoreCustomPrefix") => {
            Some("Некорректный префикс файла релиза ядра.")
        }
        ("networksettings", "errCoreCustomTag") => Some("Некорректный тег релиза ядра."),
        ("networksettings", "errCoreLocalChannel") => {
            Some("Локальный канал использует импортированный файл, а не релизы GitHub.")
        }
        ("networksettings", "errCoreInvalidBinary") => {
            Some("Выбранный файл не является совместимым исполняемым файлом ядра Mihomo.")
        }
        ("networksettings", "errCoreNotFile") => {
            Some("Выбранный путь к ядру не является обычным файлом.")
        }
        ("networksettings", "errCoreBinaryTooLarge") => {
            Some("Недопустимый размер бинарного файла ядра (максимум 200 МБ).")
        }
        ("networksettings", "coreChannelNotInstalled") => Some(
            "Ядро для этого источника ещё не установлено — нажмите «Проверить обновления» или «Импортировать»",
        ),
        ("networksettings", "errServiceExeMissing") => Some(
            "Служба Qzyrium TUN установлена, но файл qzyrium-service.exe не найден для синхронизации ядра.",
        ),
        ("networksettings", "errServiceDidNotStart") => {
            Some("Бинарник службы TUN обновлён, но служба не перешла в состояние RUNNING.")
        }
        ("networksettings", "errUacCancelled") => Some(
            "Запрос прав администратора (UAC) был отменён или не удалось запустить установщик службы TUN.",
        ),
        ("networksettings", "errDelayUrlScheme") => {
            Some("URL проверки задержки должен начинаться с http:// или https://.")
        }
        ("networksettings", "errControllerSecretLen") => {
            Some("Секрет контроллера должен содержать от 1 до 256 символов.")
        }
        ("networksettings", "errControllerSecretChars") => {
            Some("Секрет контроллера содержит недопустимые управляющие символы.")
        }
        ("networksettings", "errSysProxyHostInvalid") => {
            Some("Адрес системного прокси содержит недопустимые символы.")
        }
        _ => None,
    }
}

fn translate_ru_builtin(
    ns: &'static str,
    key: &'static str,
    args: &[(&'static str, &str)],
) -> String {
    match ru_builtin_template(ns, key) {
        Some(tpl) if args.is_empty() => tpl.to_string(),
        Some(tpl) => interpolate_args(tpl, args),
        None => key.to_string(),
    }
}

fn try_localize_android_extra_ru(trimmed: &str) -> Option<String> {
    // Rules / YAML / settings / theme / JSON validation extras from Android CoreErrorLocalizer.kt
    match trimmed {
        "Payload cannot be empty" => return Some("Укажите значение правила".to_string()),
        "Invalid port range" => return Some("Некорректный диапазон портов".to_string()),
        "Rule type is required" => return Some("Укажите тип правила".to_string()),
        "Additional rule parameter contains invalid characters" => {
            return Some("Дополнительный параметр правила содержит недопустимые символы".to_string());
        }
        "Invalid profile YAML" => return Some("Некорректный YAML профиля".to_string()),
        "Serialization failed" => return Some("Ошибка сериализации".to_string()),
        "Update check thread panicked" => {
            return Some("Внутренняя ошибка при проверке обновлений".to_string());
        }
        "Validation failed" => return Some("Ошибка проверки правила".to_string()),
        "Invalid theme JSON" => return Some("Некорректный JSON темы".to_string()),
        "Theme ID conflicts with built-in theme" => {
            return Some("ID темы конфликтует со встроенной темой".to_string());
        }
        "Theme pack must contain 'colors' or 'tokens' object" => {
            return Some("JSON темы должен содержать объект 'colors' или 'tokens'".to_string());
        }
        // BackgroundImageManager extras
        "Image exceeds 15 MiB size limit" => {
            return Some("Размер изображения превышает лимит 15 МБ".to_string());
        }
        "Unable to open selected image" => {
            return Some("Не удалось открыть выбранное изображение".to_string());
        }
        "Unable to decode image" => return Some("Не удалось декодировать изображение".to_string()),
        "Unsupported or corrupt image format" => {
            return Some("Неподдерживаемый или повреждённый формат изображения".to_string());
        }
        "Failed to encode background image" => {
            return Some("Не удалось сохранить фоновое изображение".to_string());
        }
        // Backup / profile / subscription extras
        "Backup file exceeds 20 MiB limit" => {
            return Some("Файл резервной копии превышает лимит 20 МБ".to_string());
        }
        "Backup encryption password must not be empty" => {
            return Some("Пароль шифрования резервной копии не может быть пустым".to_string());
        }
        "Invalid encrypted Qzyrium backup format" => {
            return Some("Некорректный формат зашифрованной резервной копии Qzyrium".to_string());
        }
        "Failed to encrypt backup payload" => {
            return Some("Не удалось зашифровать резервную копию".to_string());
        }
        "Invalid Qzyrium backup format" => {
            return Some("Некорректный формат резервной копии Qzyrium".to_string());
        }
        "No active profile configured" | "No active profile selected" => {
            return Some("Активный профиль не выбран".to_string());
        }
        "Only https:// subscription URLs are supported"
        | "Subscription URL must start with https://"
        | "Subscription URL must use https://" => {
            return Some("Поддерживаются только ссылки подписки https://".to_string());
        }
        "Subscription blocked by security policy" => {
            return Some("Подписка заблокирована политикой безопасности".to_string());
        }
        "Invalid subscription URL" => return Some("Некорректный URL подписки".to_string()),
        "Subscription URL must not contain embedded credentials" => {
            return Some("URL подписки не должен содержать логин или пароль".to_string());
        }
        "Blocked HTTPS to HTTP redirect downgrade" => {
            return Some("Заблокирован небезопасный редирект с HTTPS на HTTP".to_string());
        }
        "Subscription exceeds 15 MiB limit" => {
            return Some("Размер подписки превышает лимит 15 МБ".to_string());
        }
        "Converted profile is empty" => return Some("Преобразованный профиль пуст".to_string()),
        "Configuration content is empty" => {
            return Some("Содержимое конфигурации пусто".to_string());
        }
        "YAML content cannot be empty" => {
            return Some("YAML-содержимое не может быть пустым".to_string());
        }
        "Failed reading subscription body" => {
            return Some("Не удалось прочитать ответ подписки".to_string());
        }
        // VPN service / core lifecycle extras
        "Failed to establish Android TUN interface" => {
            return Some("Не удалось создать интерфейс Android TUN".to_string());
        }
        "Core failed to start" => return Some("Не удалось запустить ядро VPN".to_string()),
        "Flow/JSON root YAML mappings are not supported in fallback config builder" => {
            return Some(
                "Корневые JSON/flow-объекты YAML не поддерживаются в резервном сборщике конфигурации"
                    .to_string(),
            );
        }
        "Session controller secret is empty" => {
            return Some("Секрет контроллера сессии пуст".to_string());
        }
        "Native core library not loaded" => {
            return Some("Нативная библиотека ядра не загружена".to_string());
        }
        "Empty update check response" => {
            return Some("Пустой ответ при проверке обновлений".to_string());
        }
        "Update check failed" => return Some("Не удалось проверить обновления".to_string()),
        // Updater extras
        "SHA-256 mismatch" => return Some("Контрольная сумма SHA-256 не совпадает".to_string()),
        "Missing or invalid SHA-256 checksum" => {
            return Some("Отсутствует или некорректна контрольная сумма SHA-256".to_string());
        }
        "APK exceeds 250 MiB size limit" => {
            return Some("Размер APK превышает лимит 250 МБ".to_string());
        }
        "Untrusted installer download host" => {
            return Some("Недоверенный источник загрузки установщика".to_string());
        }
        "Empty installer body" => return Some("Пустой файл установщика".to_string()),
        // Network / SSRF / GeoDatabaseUpdater extras
        "Only https:// URLs are allowed" | "Only https scheme is allowed" => {
            return Some("Разрешены только URL со схемой https://".to_string());
        }
        "Malformed URL" => return Some("Некорректный URL".to_string()),
        "URL must not contain embedded credentials" => {
            return Some("URL не должен содержать логин или пароль".to_string());
        }
        "Blocked by DNS SSRF policy" => {
            return Some("Заблокировано политикой защиты DNS (SSRF)".to_string());
        }
        "DNS lookup failed" => return Some("Ошибка разрешения DNS".to_string()),
        "Too many redirects" => return Some("Слишком много перенаправлений".to_string()),
        "Missing redirect location" | "Missing redirect target" => {
            return Some("Отсутствует адрес перенаправления".to_string());
        }
        "Invalid redirect URL" => return Some("Некорректный URL перенаправления".to_string()),
        "Empty response body" => return Some("Пустое тело ответа".to_string()),
        "Response exceeds size limit" => {
            return Some("Размер ответа превышает допустимый лимит".to_string());
        }
        "Blocked or invalid base URL" => {
            return Some("Базовый URL заблокирован или некорректен".to_string());
        }
        "Mirror must use https://" => {
            return Some("Зеркало должно использовать https://".to_string());
        }
        "Blocked or invalid mirror URL" | "Blocked mirror URL" => {
            return Some("URL зеркала заблокирован или некорректен".to_string());
        }
        "Blocked or invalid mirrored URL" => {
            return Some("Итоговый URL зеркала заблокирован или некорректен".to_string());
        }
        "Network error" => return Some("Сетевая ошибка".to_string()),
        _ => {}
    }

    if let Some(rest) = trimmed.strip_prefix("Invalid YAML: '") {
        if let Some(field) = rest.strip_suffix("' object entries must contain a string 'rule' field")
        {
            return Some(format!(
                "Некорректный YAML: объекты в '{field}' должны содержать строковое поле 'rule'"
            ));
        }
        if let Some(field) = rest.strip_suffix("' entries must be strings or rule objects") {
            return Some(format!(
                "Некорректный YAML: элементы '{field}' должны быть строками или объектами правил"
            ));
        }
        if let Some(field) = rest.strip_suffix("' must be a sequence") {
            return Some(format!(
                "Некорректный YAML: '{field}' должен быть списком"
            ));
        }
    }
    if trimmed.starts_with("Invalid mixed-port or controller-port") {
        return Some("Некорректный mixed-port или controller-port (допустимо 1–65535)".to_string());
    }
    if let Some(detail) = trimmed.strip_prefix("Invalid settings JSON:") {
        return Some(format!("Некорректный JSON настроек: {}", detail.trim()));
    }
    if let Some(detail) = trimmed.strip_prefix("Invalid settings:") {
        return Some(format!("Некорректные настройки: {}", detail.trim()));
    }
    if let Some(detail) = trimmed.strip_prefix("Invalid customRules JSON:") {
        return Some(format!(
            "Некорректный JSON пользовательских правил: {}",
            detail.trim()
        ));
    }
    if let Some(detail) = trimmed.strip_prefix("Invalid baseRules JSON:") {
        return Some(format!(
            "Некорректный JSON базовых правил: {}",
            detail.trim()
        ));
    }
    if let Some(detail) = trimmed.strip_prefix("Invalid visualRules JSON:") {
        return Some(format!(
            "Некорректный JSON визуальных правил: {}",
            detail.trim()
        ));
    }
    if let Some(rt) = trimmed.strip_prefix("Unknown rule type:") {
        return Some(format!("Неизвестный тип правила: {}", rt.trim()));
    }
    if let Some(rest) = trimmed.strip_prefix("Rule type ") {
        if let Some(rt) = rest.strip_suffix(" does not support no-resolve") {
            return Some(format!(
                "Тип правила {} не поддерживает параметр no-resolve",
                rt.trim()
            ));
        }
        if let Some(rt) = rest.strip_suffix(" does not support src") {
            return Some(format!(
                "Тип правила {} не поддерживает параметр src",
                rt.trim()
            ));
        }
    }
    if trimmed.starts_with("SUB-RULE payload must be wrapped") {
        return Some("Значение SUB-RULE должно быть в скобках, например (NETWORK,tcp)".to_string());
    }
    if let Some(detail) = trimmed.strip_prefix("Invalid SUB-RULE inner rule:") {
        return Some(format!(
            "Некорректное внутреннее правило SUB-RULE: {}",
            detail.trim()
        ));
    }
    if let Some(detail) = trimmed.strip_prefix("Invalid logical clause:") {
        return Some(format!(
            "Некорректное условие в логическом правиле: {}",
            detail.trim()
        ));
    }
    if let Some(detail) = trimmed.strip_prefix("Invalid profile YAML:") {
        return Some(format!("Некорректный YAML профиля: {}", detail.trim()));
    }
    if let Some(port) =
        trimmed.strip_prefix("Port collision: mixed-port and controller-port cannot both be ")
    {
        return Some(format!(
            "Конфликт портов: mixed-port и controller-port не могут оба использовать порт {}",
            port.trim()
        ));
    }
    if let Some(detail) = trimmed.strip_prefix("Port collision:") {
        return Some(format!("Конфликт портов: {}", detail.trim()));
    }
    if trimmed.starts_with("Update check timed out") {
        return Some("Превышено время ожидания проверки обновлений".to_string());
    }
    if let Some(target) = trimmed.strip_prefix("Unsupported update target:") {
        return Some(format!(
            "Неподдерживаемая платформа обновления: {}",
            target.trim()
        ));
    }
    if let Some(detail) = trimmed.strip_prefix("Invalid theme JSON:") {
        return Some(format!("Некорректный JSON темы: {}", detail.trim()));
    }
    if let Some(id) = trimmed.strip_prefix("Unsafe identifier:") {
        return Some(format!("Недопустимый идентификатор: {}", id.trim()));
    }
    if let Some(id) = trimmed.strip_prefix("Invalid identifier:") {
        return Some(format!("Недопустимый идентификатор: {}", id.trim()));
    }
    if let Some(id) = trimmed.strip_prefix("Invalid theme id:") {
        return Some(format!("Недопустимый ID темы: {}", id.trim()));
    }
    if let Some(k) = trimmed.strip_prefix("Invalid theme token key:") {
        return Some(format!("Недопустимый ключ токена темы: {}", k.trim()));
    }
    if let Some(tok) = trimmed.strip_prefix("Unsafe or invalid CSS value for token ") {
        return Some(format!(
            "Небезопасное или некорректное CSS-значение для токена {}",
            tok.trim()
        ));
    }
    if let Some(tok) = trimmed.strip_prefix("Invalid value for token ") {
        return Some(format!(
            "Некорректное значение для токена {}",
            tok.trim()
        ));
    }
    if trimmed.starts_with("SVG and HTML files are not supported") {
        return Some("Файлы SVG и HTML не поддерживаются в качестве фона".to_string());
    }
    if trimmed.starts_with("Image dimensions exceed") {
        return Some("Разрешение изображения превышает допустимый лимит".to_string());
    }
    if trimmed.contains("exceeds 100 MiB size limit") {
        return Some("Размер резервной копии превышает лимит 100 МБ".to_string());
    }
    if trimmed.starts_with("Invalid encrypted Qzyrium backup format") {
        return Some("Некорректный формат зашифрованной резервной копии Qzyrium".to_string());
    }
    if trimmed.starts_with("Invalid PBKDF2 iteration count") {
        return Some(
            "Некорректное число итераций PBKDF2 в зашифрованной резервной копии".to_string(),
        );
    }
    if trimmed.starts_with("Invalid salt length") || trimmed.starts_with("Invalid base64 salt") {
        return Some("Некорректная длина соли в зашифрованной резервной копии".to_string());
    }
    if trimmed.starts_with("Invalid nonce length") || trimmed.starts_with("Invalid base64 nonce") {
        return Some("Некорректная длина nonce в зашифрованной резервной копии".to_string());
    }
    if trimmed.starts_with("Invalid base64 ciphertext") {
        return Some("Повреждённые зашифрованные данные в резервной копии".to_string());
    }
    if trimmed.starts_with("Decrypted backup is not valid UTF-8") {
        return Some("Расшифрованная резервная копия содержит некорректные данные UTF-8".to_string());
    }
    if let Some(reason) = trimmed.strip_prefix("Subscription blocked by security policy:") {
        let localized = localize_core_error(reason.trim(), "ru");
        return Some(format!(
            "Подписка заблокирована политикой безопасности: {localized}"
        ));
    }
    if let Some(host) = trimmed.strip_prefix("Blocked subscription host:") {
        return Some(format!(
            "Хост подписки заблокирован политикой безопасности: {}",
            host.trim()
        ));
    }
    if let Some(code) = trimmed
        .strip_prefix("HTTP ")
        .and_then(|s| s.strip_suffix(" while downloading subscription"))
    {
        return Some(format!("Ошибка HTTP {} при загрузке подписки", code.trim()));
    }
    if trimmed.starts_with("TUN bridge (libhev-socks5-tunnel.so) failed to start") {
        return Some("Не удалось запустить TUN-мост (libhev-socks5-tunnel.so). Переключитесь в режим Прокси в Настройках или переустановите приложение.".to_string());
    }
    if trimmed.starts_with("Failed to enter foreground service state") {
        return Some("Не удалось запустить фоновый сервис VPN".to_string());
    }
    if trimmed.starts_with("VPN core exited unexpectedly (code ")
        || trimmed.starts_with("Mihomo core exited unexpectedly (code ")
    {
        if let Some(code) = trimmed
            .split_once("(code ")
            .map(|(_, rest)| rest.split(')').next().unwrap_or("").trim())
        {
            return Some(format!(
                "Ядро VPN неожиданно завершило работу (код {code})"
            ));
        }
    }
    if trimmed.starts_with("VPN core exited during startup")
        || trimmed.starts_with("Mihomo core exited during startup")
    {
        return Some(
            "Ядро VPN завершило работу при запуске. Подробности смотрите в Логах.".to_string(),
        );
    }
    if trimmed.starts_with("VPN core executable (libmihomo.so) not found")
        || trimmed.starts_with("Mihomo executable (libmihomo.so) not found")
    {
        return Some(
            "Исполняемый файл ядра VPN (libmihomo.so) не найден или недоступен для запуска"
                .to_string(),
        );
    }
    if trimmed.starts_with("Failed to build VPN configuration from profile YAML")
        || trimmed.starts_with("Failed to build Mihomo configuration from profile YAML")
    {
        return Some("Не удалось собрать конфигурацию VPN из YAML профиля. Проверьте синтаксис профиля и пользовательские правила.".to_string());
    }
    if let Some(host) = trimmed.strip_prefix("Blocked update redirect to untrusted host:") {
        return Some(format!(
            "Заблокирован редирект обновления на недоверенный хост: {}",
            host.trim()
        ));
    }
    if let Some(host) = trimmed.strip_prefix("Blocked host:") {
        return Some(format!(
            "Хост заблокирован политикой безопасности: {}",
            host.trim()
        ));
    }
    if let Some(host) = trimmed.strip_prefix("Blocked resolved address for ") {
        return Some(format!(
            "IP-адрес хоста {} заблокирован политикой безопасности",
            host.trim()
        ));
    }
    if let Some(host) = trimmed.strip_prefix("Empty DNS response for ") {
        return Some(format!("Пустой ответ DNS для {}", host.trim()));
    }
    if trimmed.starts_with("Response exceeds ")
        && (trimmed.ends_with(" byte limit") || trimmed.ends_with(" MiB limit"))
    {
        return Some("Размер ответа превышает допустимый лимит".to_string());
    }
    if trimmed.starts_with("Downloaded geodata file is too small")
        || trimmed.starts_with("Downloaded file is unexpectedly small")
    {
        return Some("Загруженный файл геоданных слишком мал или повреждён".to_string());
    }
    if trimmed.starts_with("Downloaded file exceeds ") && trimmed.ends_with(" MiB limit") {
        return Some("Загруженный файл превышает допустимый лимит размера".to_string());
    }
    if let Some(name) = trimmed.strip_prefix("Failed to create temporary file for ") {
        return Some(format!(
            "Не удалось создать временный файл для {}",
            name.trim()
        ));
    }
    if let Some(name) = trimmed.strip_prefix("Failed to save ") {
        return Some(format!("Не удалось сохранить {}", name.trim()));
    }
    if let Some(name) = trimmed.strip_prefix("Failed to atomically replace ") {
        return Some(format!("Не удалось сохранить файл {}", name.trim()));
    }
    if trimmed
        .strip_prefix("HTTP ")
        .is_some_and(|code| code.len() == 3 && code.bytes().all(|b| b.is_ascii_digit()))
    {
        return Some(format!("Ошибка {trimmed}"));
    }
    None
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
            match_error_spec("Configured port is already in use by another application: bind: 7890"),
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
