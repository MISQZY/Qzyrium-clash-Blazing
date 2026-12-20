use crate::i18n::I18n;

/// Returns true when a raw error string indicates missing Administrator/elevation privileges.
pub fn is_admin_required_error(raw: &str) -> bool {
    let lower = raw.to_ascii_lowercase();
    lower.contains("administrator")
        || lower.contains("elevation")
        || lower.contains("cancelled uac")
        || lower.contains("access is denied")
        || lower.contains("администратор")
        || lower.contains("отказано в доступе")
}

/// Helper to translate a known English prefix with optional `: <detail>` suffix.
fn translate_with_optional_detail(
    trimmed: &str,
    prefix: &str,
    i18n: &I18n,
    ns: &str,
    key: &str,
) -> Option<String> {
    if trimmed == prefix {
        return Some(i18n.t(ns, key));
    }
    if let Some(rest) = trimmed.strip_prefix(prefix) {
        let rest = rest.trim_start();
        if let Some(detail) = rest.strip_prefix(':') {
            let detail = detail.trim();
            if detail.is_empty() {
                return Some(i18n.t(ns, key));
            }
            let base = i18n.t(ns, key);
            let base = base.strip_suffix('.').unwrap_or(&base);
            return Some(format!("{base}: {detail}"));
        }
    }
    None
}

/// Translate known backend, validation, and desktop-hook error messages into the active locale.
/// Already-localized strings or unknown technical messages pass through unchanged.
pub fn localize_error_message(raw: &str, i18n: &I18n) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }

    // --- Autostart / Startup ---
    if trimmed == "Administrator privileges are required to register an elevated startup task" {
        return i18n.t("app", "errAutoStartAdminRequired");
    }
    if trimmed
        == "Administrator privileges are required to remove the existing elevated startup task"
    {
        return i18n.t("app", "errAutoStartRemoveAdminRequired");
    }
    if let Some(detail) = trimmed.strip_prefix("Failed to create elevated startup task:") {
        return i18n.t_args("app", "errAutoStartTaskFailed", &[("detail", detail.trim())]);
    }
    if trimmed == "HOME environment variable not set" {
        return i18n.t("app", "errHomeNotSet");
    }

    // --- Core / TUN / Service / Elevation ---
    if let Some(m) = translate_with_optional_detail(
        trimmed,
        "TUN mode requires Administrator privileges",
        i18n,
        "app",
        "errTunRequiresAdmin",
    ) {
        return m;
    }
    if trimmed
        == "TUN mode requires Qzyrium TUN Service (qzyrium-service.exe) or Administrator privileges on Windows"
    {
        return i18n.t("app", "errTunServiceOrAdminRequired");
    }
    if let Some(m) = translate_with_optional_detail(
        trimmed,
        "Failed to initialize TUN network interface",
        i18n,
        "app",
        "errTunInitFailed",
    ) {
        return m;
    }
    if let Some(m) = translate_with_optional_detail(
        trimmed,
        "Configured port is already in use by another application",
        i18n,
        "app",
        "errPortInUse",
    ) {
        return m;
    }
    if let Some(m) = translate_with_optional_detail(
        trimmed,
        "Mihomo configuration validation failed",
        i18n,
        "app",
        "errConfigValidationFailed",
    ) {
        return m;
    }
    if let Some(m) = translate_with_optional_detail(
        trimmed,
        "Mihomo core failed to start",
        i18n,
        "app",
        "coreStartupFailed",
    ) {
        return m;
    }
    if let Some(path) = trimmed.strip_prefix("Mihomo binary not found at ") {
        return i18n.t_args("app", "errCoreBinaryNotFound", &[("path", path.trim())]);
    }
    if trimmed == "Mihomo is not running" {
        return i18n.t("app", "errCoreNotRunning");
    }
    if trimmed == "Mihomo process exited unexpectedly during startup" {
        return i18n.t("app", "errCoreExitedDuringStartup");
    }
    if trimmed == "Timed out waiting for Mihomo controller API"
        || trimmed == "Timed out waiting for Mihomo controller to become ready"
    {
        return i18n.t("app", "errCoreControllerTimeout");
    }
    if trimmed == "Application is shutting down" {
        return i18n.t("app", "errAppShuttingDown");
    }
    if trimmed == "Invalid Mihomo version" {
        return i18n.t("app", "errInvalidCoreVersion");
    }
    if trimmed == "Core installation unavailable" {
        return i18n.t("app", "errCoreInstallUnavailable");
    }
    if trimmed == "Custom PAC script must define FindProxyForURL(url, host)" {
        return i18n.t("app", "errInvalidPacScript");
    }
    if trimmed == "Administrator privileges are required to install Qzyrium TUN Service" {
        return i18n.t("app", "errTunServiceInstallAdmin");
    }
    if trimmed == "Qzyrium TUN Service installed but did not respond on IPC pipe" {
        return i18n.t("app", "errTunServiceNoResponse");
    }
    if let Some(detail) =
        trimmed.strip_prefix("Qzyrium TUN Service installed but failed to start:")
    {
        return i18n.t_args(
            "app",
            "errTunServiceStartFailed",
            &[("detail", detail.trim())],
        );
    }
    if trimmed == "Timed out waiting for qzyrium-service installer" {
        return i18n.t("app", "errTunServiceInstallTimeout");
    }
    if let Some(code) = trimmed.strip_prefix("qzyrium-service setup failed with exit code ") {
        return i18n.t_args("app", "errTunServiceSetupFailed", &[("code", code.trim())]);
    }
    if trimmed == "Restart as administrator is only supported on Windows" {
        return i18n.t("app", "errAdminRestartWindowsOnly");
    }
    if trimmed == "Windows did not return a replacement process" {
        return i18n.t("app", "errUacNoProcess");
    }
    if let Some(path) = trimmed.strip_prefix("Path does not exist:") {
        return i18n.t_args("app", "errPathNotFound", &[("path", path.trim())]);
    }
    if let Some(ver) =
        trimmed.strip_prefix("No downloadable installer asset found for this platform in v")
    {
        return i18n.t_args(
            "networksettings",
            "noInstallerForPlatform",
            &[("version", ver.trim())],
        );
    }
    for (marker, key) in [
        (". Settings rollback: ", "settingsRollbackError"),
        (". Routing rollback: ", "routingRollbackError"),
        (". Profile rollback: ", "profileRollbackError"),
        (". Core rollback: ", "coreRollbackError"),
    ] {
        if let Some((err_part, rb_part)) = trimmed.split_once(marker) {
            let err_loc = localize_error_message(err_part, i18n);
            let rb_loc = localize_error_message(rb_part, i18n);
            return i18n.t_args(
                "networksettings",
                key,
                &[("error", &err_loc), ("rollback", &rb_loc)],
            );
        }
    }
    if trimmed == "App installer download must use HTTPS" {
        return i18n.t("app", "errUpdaterHttpsOnly");
    }
    if let Some(host) = trimmed.strip_prefix("Untrusted app installer host:") {
        return i18n.t_args("app", "errUpdaterUntrustedHost", &[("host", host.trim())]);
    }

    // --- Rule editor & YAML validation ---
    match trimmed {
        "Payload is required" => return i18n.t("rules", "errPayloadRequired"),
        "Payload cannot contain newlines or control characters" => {
            return i18n.t("rules", "errPayloadControlChars");
        }
        "Expected valid IP or CIDR suffix (e.g. 8.8.8.8/24)" => {
            return i18n.t("rules", "errExpectedIpOrCidrSuffix");
        }
        "Expected CIDR notation (e.g. 192.168.1.0/24)" => {
            return i18n.t("rules", "errExpectedCidr");
        }
        "Invalid CIDR prefix length" => return i18n.t("rules", "errInvalidCidrPrefix"),
        "Expected IPv6 CIDR (e.g. 2620:0:2d0:200::7/32)" => {
            return i18n.t("rules", "errExpectedIpv6Cidr");
        }
        "Expected valid IPv4/IPv6 CIDR (e.g. 192.168.1.0/24)" => {
            return i18n.t("rules", "errExpectedValidCidr");
        }
        "Expected numeric ASN (e.g. 13335)" => return i18n.t("rules", "errExpectedAsn"),
        "Expected 'tcp' or 'udp'" => return i18n.t("rules", "errExpectedNetwork"),
        "Expected country code (e.g. RU, US, CN)" => {
            return i18n.t("rules", "errExpectedCountryCode");
        }
        "Logical rules must be wrapped in parentheses, e.g. ((DOMAIN,example.com),(NETWORK,UDP))" => {
            return i18n.t("rules", "errLogicalParens");
        }
        "Logical rule must contain at least one clause" => {
            return i18n.t("rules", "errLogicalEmpty");
        }
        "NOT rule expects exactly 1 clause" => return i18n.t("rules", "errLogicalNotCount"),
        "Enter a hostname without protocol, slashes, commas, or spaces (e.g. example.com)" => {
            return i18n.t("rules", "errInvalidHostname");
        }
        "Domain keyword cannot contain spaces or commas" => {
            return i18n.t("rules", "errInvalidDomainKeyword");
        }
        "Regex payload cannot contain commas" => return i18n.t("rules", "errRegexComma"),
        "Rule payload cannot contain commas" => return i18n.t("rules", "errPayloadComma"),
        "YAML must contain a 'rules:' sequence" => {
            return i18n.t("rules", "errYamlMissingRules");
        }
        "Proxy target is required" => return i18n.t("rules", "errProxyRequired"),
        "Proxy target cannot contain commas or control characters" => {
            return i18n.t("rules", "errProxyInvalidChars");
        }
        "Logical rule clause must be formatted as (TYPE,PAYLOAD)" => {
            return i18n.t("rules", "errLogicalClauseFormat");
        }
        "Logical rule nesting is too deep" => {
            return i18n.t("rules", "errLogicalNestingTooDeep");
        }
        _ => {}
    }
    if let Some(rt) = trimmed.strip_prefix("Unsupported rule type:") {
        return i18n.t_args("rules", "errUnsupportedRuleType", &[("ruleType", rt.trim())]);
    }
    if let Some(param) = trimmed.strip_prefix("Unsupported rule parameter:") {
        return i18n.t_args("rules", "errUnsupportedRuleParam", &[("param", param.trim())]);
    }
    if let Some(rt) = trimmed.strip_suffix(" rule expects at least 2 clauses") {
        return i18n.t_args("rules", "errLogicalMinCount", &[("ruleType", rt.trim())]);
    }
    if let Some(detail) = trimmed.strip_prefix("Invalid regular expression:") {
        return i18n.t_args("rules", "errInvalidRegex", &[("detail", detail.trim())]);
    }
    if let Some(rest) = trimmed.strip_prefix("Expected integer or range (") {
        if let Some(range) = rest.strip_suffix(')') {
            return i18n.t_args("rules", "errExpectedRange", &[("range", range)]);
        }
    }
    if let Some(val) = trimmed.strip_prefix("Invalid range start:") {
        return i18n.t_args("rules", "errInvalidRangeStart", &[("value", val.trim())]);
    }
    if let Some(val) = trimmed.strip_prefix("Invalid range end:") {
        return i18n.t_args("rules", "errInvalidRangeEnd", &[("value", val.trim())]);
    }
    if let Some(range) = trimmed.strip_prefix("Range must be within ") {
        return i18n.t_args("rules", "errRangeOutOfBounds", &[("range", range.trim())]);
    }
    if let Some(val) = trimmed.strip_prefix("Invalid number:") {
        return i18n.t_args("rules", "errInvalidNumber", &[("value", val.trim())]);
    }
    if let Some(range) = trimmed.strip_prefix("Value must be within ") {
        return i18n.t_args("rules", "errValueOutOfBounds", &[("range", range.trim())]);
    }
    if let Some(detail) = trimmed.strip_prefix("Invalid YAML:") {
        return i18n.t_args("rules", "errInvalidYaml", &[("detail", detail.trim())]);
    }

    // --- Service check target validation ---
    if let Some(rest) = trimmed.strip_prefix("Too many service check targets (max ") {
        if let Some(max) = rest.strip_suffix(')') {
            return i18n.t_args("networksettings", "errTooManyServiceTargets", &[("max", max)]);
        }
    }
    if let Some(id) = trimmed.strip_prefix("Invalid or duplicate service id:") {
        return i18n.t_args("networksettings", "errInvalidServiceId", &[("id", id.trim())]);
    }
    if trimmed == "Service name must contain 1-80 characters" {
        return i18n.t("networksettings", "errInvalidServiceName");
    }
    if let Some(name) = trimmed.strip_prefix("Service URL is too long (max 2048 chars):") {
        return i18n.t_args(
            "networksettings",
            "errServiceUrlTooLong",
            &[("name", name.trim())],
        );
    }
    if let Some(url) =
        trimmed.strip_prefix("Service URL must use HTTPS without credentials or fragments:")
    {
        return i18n.t_args("networksettings", "errServiceUrlHttps", &[("url", url.trim())]);
    }
    if let Some(url) = trimmed.strip_prefix("Duplicate service URL:") {
        return i18n.t_args(
            "networksettings",
            "errDuplicateServiceUrl",
            &[("url", url.trim())],
        );
    }
    if let Some(rest) = trimmed.strip_prefix("Invalid service check kind '") {
        if let Some((kind, name)) = rest.split_once("' for ") {
            return i18n.t_args(
                "networksettings",
                "errInvalidServiceKind",
                &[("kind", kind), ("name", name.trim())],
            );
        }
    }
    if let Some(rest) = trimmed.strip_prefix("Invalid expected HTTP status code '") {
        if let Some((code, name)) = rest.split_once("' for ") {
            return i18n.t_args(
                "networksettings",
                "errInvalidServiceStatus",
                &[("code", code), ("name", name.trim())],
            );
        }
    }

    // --- Profiles & subscriptions ---
    match trimmed {
        "Active profile not found" | "Profile not found" => {
            return i18n.t("profiles", "errProfileNotFound");
        }
        "Only remote profiles can be updated via URL" => {
            return i18n.t("profiles", "errOnlyRemoteUpdatable");
        }
        "Subscription changed during update" => {
            return i18n.t("profiles", "errSubscriptionChanged");
        }
        "Proxy update requested but local proxy port is unavailable" => {
            return i18n.t("profiles", "errProxyPortUnavailable");
        }
        "Too many redirects while fetching subscription" => {
            return i18n.t("profiles", "errTooManyRedirects");
        }
        "Refused insecure HTTPS to HTTP redirect" => {
            return i18n.t("profiles", "errInsecureRedirect");
        }
        "Subscription response exceeds 15 MiB limit" => {
            return i18n.t("profiles", "errSubscriptionTooLarge");
        }
        "URL is missing hostname" => return i18n.t("profiles", "errUrlMissingHost"),
        "Localhost URLs are blocked" => return i18n.t("profiles", "errUrlLocalhostBlocked"),
        "Loopback, private, or link-local IP URLs are blocked" => {
            return i18n.t("profiles", "errUrlPrivateIpBlocked");
        }
        "No supported proxy URIs or Clash configuration found" => {
            return i18n.t("profiles", "errNoSupportedConfig");
        }
        "Profile YAML is empty"
        | "Profile YAML must be a mapping"
        | "Profile YAML must be a non-empty document with a mapping" => {
            return i18n.t("profiles", "errInvalidProfileYaml");
        }
        "Duplicate profile id" => return i18n.t("profiles", "errDuplicateProfileId"),
        "Empty URL" => return i18n.t("profiles", "errEmptyUrl"),
        _ => {}
    }
    if trimmed.starts_with("Profile not found:") {
        return i18n.t("profiles", "errProfileNotFound");
    }
    if trimmed.starts_with("Profile ") && trimmed.ends_with(" is already updating") {
        return i18n.t("profiles", "errProfileAlreadyUpdating");
    }

    // --- Settings / Backup / Themes / Localizations / Background ---
    match trimmed {
        "Backup file exceeds maximum allowed size (100 MiB)"
        | "Backup JSON exceeds 100 MiB size limit"
        | "Encrypted backup payload exceeds 100 MiB size limit" => {
            return i18n.t("networksettings", "errBackupTooLarge");
        }
        "Cannot export a backup with a missing active profile" => {
            return i18n.t("networksettings", "errBackupNoActiveProfile");
        }
        "Unsupported backup format or version" => {
            return i18n.t("networksettings", "errBackupUnsupportedFormat");
        }
        "Active profile is missing from backup" => {
            return i18n.t("networksettings", "errBackupMissingActiveProfile");
        }
        "Encrypted backup requires a password" => {
            return i18n.t("networksettings", "errBackupPasswordRequired");
        }
        "Incorrect backup password or corrupted encrypted backup" => {
            return i18n.t("networksettings", "errBackupWrongPassword");
        }
        "Unsupported encrypted backup format or version" => {
            return i18n.t("networksettings", "errBackupUnsupportedEncryptedFormat");
        }
        "Unsupported encrypted backup cipher or KDF" => {
            return i18n.t("networksettings", "errBackupUnsupportedCipher");
        }
        "Invalid PBKDF2 iteration count in encrypted backup" => {
            return i18n.t("networksettings", "errBackupInvalidIterations");
        }
        "Invalid salt length in encrypted backup" => {
            return i18n.t("networksettings", "errBackupInvalidSalt");
        }
        "Invalid nonce length in encrypted backup" => {
            return i18n.t("networksettings", "errBackupInvalidNonce");
        }
        "Duplicate theme ID" => {
            return i18n.t("networksettings", "errThemeDuplicateId");
        }
        "Theme file exceeds maximum allowed size (256 KiB)"
        | "Theme JSON exceeds 256 KiB size limit" => {
            return i18n.t("networksettings", "errThemeTooLarge");
        }
        "Theme name must be 1-80 characters" => {
            return i18n.t("networksettings", "errThemeInvalidName");
        }
        "Theme ID conflicts with a built-in theme" => {
            return i18n.t("networksettings", "errThemeIdConflict");
        }
        "Theme base must be 'dark' or 'light'" => {
            return i18n.t("networksettings", "errThemeInvalidBase");
        }
        "Theme pack must contain between 1 and 200 color tokens" => {
            return i18n.t("networksettings", "errThemeInvalidTokens");
        }
        "Localization file exceeds maximum allowed size (2 MiB)"
        | "Localization JSON exceeds 2 MiB size limit" => {
            return i18n.t("networksettings", "errLocalizationTooLarge");
        }
        "Localization name must be 1-80 characters" => {
            return i18n.t("networksettings", "errLocalizationInvalidName");
        }
        "Base language must be 'en' or 'ru'" => {
            return i18n.t("networksettings", "errLocalizationInvalidBase");
        }
        "Localization locale must be 1-32 characters" => {
            return i18n.t("networksettings", "errLocalizationInvalidLocale");
        }
        "Background image exceeds 10 MiB size limit" => {
            return i18n.t("networksettings", "errBackgroundTooLarge");
        }
        "Selected background path is not a regular file" => {
            return i18n.t("networksettings", "errBackgroundNotFile");
        }
        "coreDownloadMirror must start with https://"
        | "coreDownloadMirror must be a valid https:// URL"
        | "coreDownloadMirror must be a public https:// URL"
        | "coreDownloadMirror must not include credentials, query, or fragment"
        | "coreDownloadMirror contains invalid control characters" => {
            return i18n.t("networksettings", "errMirrorHttps");
        }
        "coreCustomRepo must be a valid GitHub 'owner/repo'" => {
            return i18n.t("networksettings", "errCoreCustomRepo");
        }
        "coreCustomAssetPrefix contains invalid characters" => {
            return i18n.t("networksettings", "errCoreCustomPrefix");
        }
        "coreCustomTag contains invalid characters" => {
            return i18n.t("networksettings", "errCoreCustomTag");
        }
        "Local core channel uses a user-imported binary, not GitHub releases" => {
            return i18n.t("networksettings", "errCoreLocalChannel");
        }
        "Invalid Mihomo-compatible core binary (failed `-v` check)" => {
            return i18n.t("networksettings", "errCoreInvalidBinary");
        }
        "Selected core path is not a regular file" => {
            return i18n.t("networksettings", "errCoreNotFile");
        }
        "Selected core binary size is invalid (max 200 MiB)" => {
            return i18n.t("networksettings", "errCoreBinaryTooLarge");
        }
        "Core binary for the selected channel is not installed" => {
            return i18n.t("networksettings", "coreChannelNotInstalled");
        }
        "Qzyrium TUN Service is installed but qzyrium-service.exe could not be located to sync the core binary" => {
            return i18n.t("networksettings", "errServiceExeMissing");
        }
        "Updated service mihomo.exe but Qzyrium TUN Service did not reach RUNNING state" => {
            return i18n.t("networksettings", "errServiceDidNotStart");
        }
        "User cancelled UAC or failed to launch qzyrium-service installer" => {
            return i18n.t("networksettings", "errUacCancelled");
        }
        "delayTestUrl must start with http:// or https://" => {
            return i18n.t("networksettings", "errDelayUrlScheme");
        }
        "controllerSecret must be between 1 and 256 characters" => {
            return i18n.t("networksettings", "errControllerSecretLen");
        }
        "controllerSecret contains invalid control characters" => {
            return i18n.t("networksettings", "errControllerSecretChars");
        }
        "sysProxy.host contains invalid characters" => {
            return i18n.t("networksettings", "errSysProxyHostInvalid");
        }
        _ => {}
    }
    if trimmed.starts_with("Invalid custom core GitHub repository") {
        return i18n.t("networksettings", "errCoreCustomRepo");
    }
    if trimmed.starts_with("Invalid custom core asset prefix") {
        return i18n.t("networksettings", "errCoreCustomPrefix");
    }
    if trimmed.starts_with("Invalid custom core release tag") {
        return i18n.t("networksettings", "errCoreCustomTag");
    }
    if trimmed.contains("User cancelled UAC") {
        return i18n.t("networksettings", "errUacCancelled");
    }
    if trimmed.starts_with("Unsupported background image format") {
        return i18n.t("networksettings", "errBackgroundUnsupportedFormat");
    }

    raw.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn localizes_autostart_and_core_errors_in_russian() {
        let ru = I18n::new("ru");
        assert_eq!(
            localize_error_message(
                "Administrator privileges are required to register an elevated startup task",
                &ru
            ),
            "Для регистрации автозапуска с правами администратора требуются права администратора."
        );
        assert_eq!(
            localize_error_message(
                "Failed to create elevated startup task: ОШИБКА: Отказано в доступе.",
                &ru
            ),
            "Не удалось создать задачу автозапуска с правами администратора: ОШИБКА: Отказано в доступе."
        );
        assert_eq!(
            localize_error_message("Configured port is already in use by another application: bind: 7890", &ru),
            "Указанный порт уже используется другим приложением: bind: 7890"
        );
        assert_eq!(
            localize_error_message("Payload is required", &ru),
            "Укажите значение правила."
        );
        assert_eq!(
            localize_error_message("Expected integer or range (0-65535)", &ru),
            "Ожидается число или диапазон (0-65535)."
        );
        assert_eq!(
            localize_error_message("Invalid expected HTTP status code 'abc' for Google", &ru),
            "Некорректный ожидаемый HTTP-код «abc» для сервиса Google."
        );
        // Already localized Russian toast passes through untouched
        assert_eq!(
            localize_error_message("Изменения сохранены.", &ru),
            "Изменения сохранены."
        );
    }
}
