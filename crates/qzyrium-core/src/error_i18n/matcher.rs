use super::{match_optional_detail, MatchKind};

pub(super) fn match_error_kind(trimmed: &str) -> Option<MatchKind<'_>> {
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
    if let Some(detail) = trimmed
        .strip_prefix("Qzyrium TUN Service installed but failed to start:")
        .or_else(|| trimmed.strip_prefix("Qzyrium TUN Service installed but failed to start "))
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
        "Too many redirects while fetching subscription"
        | "Too many redirects while fetching external URL" => Some("errTooManyRedirects"),
        "Refused insecure HTTPS to HTTP redirect" => Some("errInsecureRedirect"),
        "Subscription response exceeds 15 MiB limit" | "Response exceeds 15 MiB size limit" => {
            Some("errSubscriptionTooLarge")
        }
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

    if trimmed.starts_with("Backup JSON size (")
        && trimmed.contains("exceeds maximum allowed limit")
    {
        return Some(MatchKind::Exact("networksettings", "errBackupTooLarge"));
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
        "delayTestUrl must start with http:// or https://"
        | "delayTestUrl must be a valid URL"
        | "delayTestUrl must be a valid http:// or https:// URL without credentials" => {
            Some("errDelayUrlScheme")
        }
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
