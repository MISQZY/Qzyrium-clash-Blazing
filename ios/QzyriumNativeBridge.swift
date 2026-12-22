import Foundation
import QzyriumCore

public let QzyriumErrorDomain = "com.qzyrium.vpn"
public let QzyriumDefaultMixedPort: UInt16 = 7895
public let QzyriumDefaultControllerPort: UInt16 = 9095
public let QzyriumAppGroupInfoKey = "QzyriumAppGroupIdentifier"
public let QzyriumDefaultAppGroupIdentifier = "group.com.qzyrium.vpn"

/// Safe Swift wrapper around `QzyriumCore.xcframework` (`crates/qzyrium-mobile`).
public enum QzyriumNativeBridge {
    private typealias CStr = UnsafePointer<CChar>
    private typealias CMutStr = UnsafeMutablePointer<CChar>?

    public static let errorDomain = QzyriumErrorDomain
    public static let defaultMixedPort: UInt16 = QzyriumDefaultMixedPort
    public static let defaultControllerPort: UInt16 = QzyriumDefaultControllerPort

    public static var appGroupIdentifier: String {
        let configured = (Bundle.main.object(forInfoDictionaryKey: QzyriumAppGroupInfoKey) as? String)?
            .trimmingCharacters(in: .whitespacesAndNewlines)
        if let configured, !configured.isEmpty {
            return configured
        }
        return QzyriumDefaultAppGroupIdentifier
    }

    private static let nulByteErrorMessage = "Input contains an unexpected NUL byte."
    private static let invalidInputJson = #"{"ok":false,"error":"Invalid input"}"#

    private static func takeCString(_ ptr: CMutStr) -> String? {
        guard let ptr else { return nil }
        defer { qzyrium_free_string(ptr) }
        return String(cString: ptr)
    }

    private static func containsInteriorNul(_ values: String...) -> Bool {
        values.contains { $0.utf8.contains(0) }
    }

    private static func makeError(_ code: Int, _ message: String) -> NSError {
        NSError(domain: errorDomain, code: code, userInfo: [NSLocalizedDescriptionKey: message])
    }

    private static func callC(_ a: String, _ fn: (CStr) -> CMutStr) -> String? {
        guard !containsInteriorNul(a) else { return nil }
        return a.withCString { takeCString(fn($0)) }
    }

    private static func callC(_ a: String, _ b: String, _ fn: (CStr, CStr) -> CMutStr) -> String? {
        guard !containsInteriorNul(a, b) else { return nil }
        return a.withCString { ca in b.withCString { cb in takeCString(fn(ca, cb)) } }
    }

    private static func callC(_ a: String, _ b: String, _ c: String, _ fn: (CStr, CStr, CStr) -> CMutStr) -> String? {
        guard !containsInteriorNul(a, b, c) else { return nil }
        return a.withCString { ca in b.withCString { cb in c.withCString { cc in takeCString(fn(ca, cb, cc)) } } }
    }

    private static func callC(
        _ a: String,
        fallback: String,
        nulFallback: String? = nil,
        _ fn: (CStr) -> CMutStr
    ) -> String {
        guard !containsInteriorNul(a) else { return nulFallback ?? fallback }
        return a.withCString { takeCString(fn($0)) } ?? fallback
    }

    private static func callC(
        _ a: String,
        _ b: String,
        fallback: String,
        nulFallback: String? = nil,
        _ fn: (CStr, CStr) -> CMutStr
    ) -> String {
        guard !containsInteriorNul(a, b) else { return nulFallback ?? fallback }
        return a.withCString { ca in b.withCString { cb in takeCString(fn(ca, cb)) } } ?? fallback
    }

    private static func callC(
        _ a: String,
        _ b: String,
        _ c: String,
        fallback: String,
        nulFallback: String? = nil,
        _ fn: (CStr, CStr, CStr) -> CMutStr
    ) -> String {
        guard !containsInteriorNul(a, b, c) else { return nulFallback ?? fallback }
        return a.withCString { ca in b.withCString { cb in c.withCString { cc in takeCString(fn(ca, cb, cc)) } } } ?? fallback
    }

    private static func decodeCheckedResult<T>(
        _ rawJson: String?,
        field: String,
        code: Int,
        defaultError: String,
        isValid: (T) -> Bool = { _ in true }
    ) -> Result<T, NSError> {
        guard let rawJson,
              let data = rawJson.data(using: .utf8),
              let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        else {
            return .failure(makeError(code, defaultError))
        }
        if let ok = obj["ok"] as? Bool, ok, let value = obj[field] as? T, isValid(value) {
            return .success(value)
        }
        let message = (obj["error"] as? String) ?? defaultError
        return .failure(makeError(code, message))
    }

    public static func coreVersion() -> String {
        takeCString(qzyrium_core_version()) ?? "unknown"
    }

    public static func convertSubscription(_ raw: String) -> String? {
        callC(raw) { qzyrium_convert_subscription($0) }
    }

    public static func buildConfig(
        profileYaml: String,
        mixedPort: UInt16 = QzyriumDefaultMixedPort,
        controllerPort: UInt16 = QzyriumDefaultControllerPort
    ) -> String? {
        callC(profileYaml) { qzyrium_build_config($0, mixedPort, controllerPort) }
    }

    public static func buildConfigWithSettings(
        profileYaml: String,
        settingsJson: String = "",
        customRulesJson: String = "[]"
    ) -> String? {
        callC(profileYaml, settingsJson, customRulesJson) { qzyrium_build_config_with_settings($0, $1, $2) }
    }

    public static func buildConfigWithSettingsResult(
        profileYaml: String,
        settingsJson: String = "",
        customRulesJson: String = "[]"
    ) -> Result<String, NSError> {
        guard !containsInteriorNul(profileYaml, settingsJson, customRulesJson) else {
            return .failure(makeError(1002, nulByteErrorMessage))
        }
        let rawJson = callC(profileYaml, settingsJson, customRulesJson) {
            qzyrium_build_config_with_settings_result($0, $1, $2)
        }
        return decodeCheckedResult(
            rawJson,
            field: "yaml",
            code: 1001,
            defaultError: "Failed to build Mihomo configuration from profile YAML.",
            isValid: { !$0.isEmpty }
        )
    }

    public static func parseOfflineProxies(
        profileYaml: String,
        runDir: String,
        selectedJson: String = "{}"
    ) -> String {
        callC(profileYaml, runDir, selectedJson, fallback: #"{"groups":[],"nodes":[]}"#) {
            qzyrium_parse_offline_proxies($0, $1, $2)
        }
    }

    public static func parseClashDeepLink(_ uri: String) -> String {
        callC(uri, fallback: #"{"ok":false}"#) { qzyrium_parse_clash_deep_link($0) }
    }

    public static func validateRule(type: String, payload: String) -> String {
        callC(type, payload, fallback: #"{"valid":false}"#) { qzyrium_validate_rule($0, $1) }
    }

    public static func resolveEffectiveRules(baseRulesJson: String, customRulesJson: String) -> String {
        callC(baseRulesJson, customRulesJson, fallback: "[]") { qzyrium_resolve_effective_rules($0, $1) }
    }

    public static func resolveEffectiveRulesChecked(
        baseRulesJson: String,
        customRulesJson: String
    ) -> Result<[String], NSError> {
        guard !containsInteriorNul(baseRulesJson, customRulesJson) else {
            return .failure(makeError(1002, nulByteErrorMessage))
        }
        let rawJson = callC(baseRulesJson, customRulesJson) {
            qzyrium_resolve_effective_rules_checked($0, $1)
        }
        return decodeCheckedResult(
            rawJson,
            field: "rules",
            code: 1003,
            defaultError: "Failed to resolve effective rules."
        )
    }

    public static func parseBaseRulesFromYaml(_ profileYaml: String) -> String {
        callC(profileYaml, fallback: "[]") { qzyrium_parse_base_rules_from_yaml($0) }
    }

    public static func mergeRuleOverrides(baseRulesJson: String, customRulesJson: String) -> String {
        callC(baseRulesJson, customRulesJson, fallback: #"{"ok":false,"error":"Merge failed"}"#, nulFallback: invalidInputJson) {
            qzyrium_merge_rule_overrides($0, $1)
        }
    }

    public static func toCustomRules(_ visualRulesJson: String) -> String {
        callC(visualRulesJson, fallback: #"{"ok":false,"error":"Conversion failed"}"#, nulFallback: invalidInputJson) {
            qzyrium_to_custom_rules($0)
        }
    }

    public static func serializeRulesToYaml(_ visualRulesJson: String) -> String {
        callC(visualRulesJson, fallback: #"{"ok":false,"error":"Serialization failed"}"#, nulFallback: invalidInputJson) {
            qzyrium_serialize_rules_to_yaml($0)
        }
    }

    public static func parseYamlToVisualRules(yamlText: String, baseRulesJson: String) -> String {
        callC(yamlText, baseRulesJson, fallback: #"{"ok":false,"error":"Parse failed"}"#, nulFallback: invalidInputJson) {
            qzyrium_parse_yaml_to_visual_rules($0, $1)
        }
    }

    public static func collectProxyGroupsFromYaml(_ profileYaml: String) -> String {
        callC(profileYaml, fallback: "[]") { qzyrium_collect_proxy_groups_from_yaml($0) }
    }

    public static func validateCustomTheme(_ rawJson: String) -> String {
        callC(rawJson, fallback: #"{"ok":false,"error":"Validation failed"}"#, nulFallback: invalidInputJson) {
            qzyrium_validate_custom_theme($0)
        }
    }

    public static func sampleThemeTemplate() -> String {
        takeCString(qzyrium_sample_theme_template()) ?? "{}"
    }

    public static func parseMihomoLogLine(_ raw: String) -> String {
        callC(raw, fallback: "{}") { qzyrium_parse_mihomo_log_line($0) }
    }

    public static func parseSubscriptionMetadata(headersJson: String = "{}", yamlContent: String = "") -> String {
        callC(headersJson, yamlContent, fallback: "{}") {
            qzyrium_parse_subscription_metadata($0, $1)
        }
    }

    public static func serviceCheckPresets() -> String {
        takeCString(qzyrium_service_check_presets()) ?? #"{"geocheck":[],"default":[]}"#
    }

    public static func classifyServiceCheck(
        targetJson: String,
        statusCode: UInt16,
        body: String,
        finalUrl: String,
        regionHint: String = ""
    ) -> String {
        guard !containsInteriorNul(targetJson, body, finalUrl, regionHint) else {
            return invalidInputJson
        }
        return targetJson.withCString { cTarget in
            body.withCString { cBody in
                finalUrl.withCString { cUrl in
                    regionHint.withCString { cRegion in
                        takeCString(
                            qzyrium_classify_service_check(cTarget, statusCode, cBody, cUrl, cRegion)
                        )
                    }
                }
            }
        } ?? #"{"ok":false,"error":"Classification failed"}"#
    }

    public static func resolveGlobeLocations(
        profileYaml: String,
        runDir: String,
        groupsJson: String = "[]",
        nodesJson: String = "{}",
        connectionsJson: String = "[]",
        originJson: String = "",
        fallbackCountry: String = "",
        mode: String = "rule",
        coreRunning: Bool = false
    ) -> String {
        let fallback = #"{"origin":null,"routes":[],"pendingNodes":[],"statusNote":null}"#
        guard !containsInteriorNul(
            profileYaml,
            runDir,
            groupsJson,
            nodesJson,
            connectionsJson,
            originJson,
            fallbackCountry,
            mode
        ) else {
            return fallback
        }
        return profileYaml.withCString { cYaml in
            runDir.withCString { cDir in
                groupsJson.withCString { cGroups in
                    nodesJson.withCString { cNodes in
                        connectionsJson.withCString { cConns in
                            originJson.withCString { cOrigin in
                                fallbackCountry.withCString { cCountry in
                                    mode.withCString { cMode in
                                        takeCString(
                                            qzyrium_resolve_globe_locations(
                                                cYaml,
                                                cDir,
                                                cGroups,
                                                cNodes,
                                                cConns,
                                                cOrigin,
                                                cCountry,
                                                cMode,
                                                coreRunning
                                            )
                                        )
                                    }
                                }
                            }
                        }
                    }
                }
            }
        } ?? fallback
    }

    public static func checkAppUpdate(currentVersion: String, target: String = "ios") -> String {
        callC(target, currentVersion, fallback: #"{"ok":false}"#) { qzyrium_check_app_update($0, $1) }
    }

    public static func checkAppUpdateEx(
        currentVersion: String,
        target: String = "ios",
        preferredAbisCsv: String = "",
        fallbackProxy: String = ""
    ) -> String {
        guard !containsInteriorNul(target, currentVersion, preferredAbisCsv, fallbackProxy) else {
            return invalidInputJson
        }
        return target.withCString { cTarget in
            currentVersion.withCString { cVer in
                preferredAbisCsv.withCString { cAbis in
                    fallbackProxy.withCString { cProxy in
                        takeCString(qzyrium_check_app_update_ex(cTarget, cVer, cAbis, cProxy))
                    }
                }
            }
        } ?? #"{"ok":false}"#
    }

    public static func encryptBackupJson(
        plaintextJson: String,
        password: String
    ) -> Result<String, NSError> {
        guard !containsInteriorNul(plaintextJson, password) else {
            return .failure(makeError(1002, nulByteErrorMessage))
        }
        let rawJson = callC(plaintextJson, password) {
            qzyrium_encrypt_backup_json($0, $1)
        }
        return decodeCheckedResult(
            rawJson,
            field: "payload",
            code: 1004,
            defaultError: "Failed to encrypt backup payload.",
            isValid: { !$0.isEmpty }
        )
    }

    public static func decryptBackupJson(
        rawJson: String,
        password: String
    ) -> Result<String, NSError> {
        guard !containsInteriorNul(rawJson, password) else {
            return .failure(makeError(1002, nulByteErrorMessage))
        }
        let responseJson = callC(rawJson, password) {
            qzyrium_decrypt_backup_json($0, $1)
        }
        return decodeCheckedResult(
            responseJson,
            field: "payload",
            code: 1005,
            defaultError: "Incorrect backup password or corrupted encrypted backup."
        )
    }

    public static func validateExternalUrl(
        _ url: String,
        allowHttp: Bool = false
    ) -> Result<String, NSError> {
        guard !containsInteriorNul(url) else {
            return .failure(makeError(1002, nulByteErrorMessage))
        }
        let rawJson = url.withCString { cUrl in
            takeCString(qzyrium_validate_external_url(cUrl, allowHttp))
        }
        return decodeCheckedResult(
            rawJson,
            field: "url",
            code: 1006,
            defaultError: "URL failed external security policy validation.",
            isValid: { !$0.isEmpty }
        )
    }

    public static func isBlockedIp(_ ip: String) -> Bool {
        guard !containsInteriorNul(ip) else { return true }
        return ip.withCString { qzyrium_is_blocked_ip($0) }
    }

    public static func downloadGeoFile(
        fileName: String,
        destDir: String,
        mirrorPrefix: String = "",
        fallbackProxy: String = ""
    ) -> String {
        guard !containsInteriorNul(fileName, destDir, mirrorPrefix, fallbackProxy) else {
            return invalidInputJson
        }
        return fileName.withCString { cFile in
            destDir.withCString { cDir in
                mirrorPrefix.withCString { cMirror in
                    fallbackProxy.withCString { cProxy in
                        takeCString(qzyrium_download_geo_file(cFile, cDir, cMirror, cProxy))
                    }
                }
            }
        } ?? #"{"ok":false,"blocked":false,"error":"Geodata download failed"}"#
    }

    public static func normalizeMobileBackupJson(_ rawJson: String) -> Result<String, NSError> {
        guard !containsInteriorNul(rawJson) else {
            return .failure(makeError(1002, nulByteErrorMessage))
        }
        let responseJson = callC(rawJson) { qzyrium_normalize_mobile_backup_json($0) }
        return decodeCheckedResult(
            responseJson,
            field: "payload",
            code: 1007,
            defaultError: "Invalid Qzyrium backup format",
            isValid: { !$0.isEmpty }
        )
    }

    public static func runServiceChecks(
        mixedPort: UInt16 = QzyriumDefaultMixedPort,
        nodeName: String = "",
        targetsJson: String = "geocheck"
    ) -> String {
        guard !containsInteriorNul(nodeName, targetsJson) else {
            return invalidInputJson
        }
        return nodeName.withCString { cNode in
            targetsJson.withCString { cTargets in
                takeCString(qzyrium_run_service_checks(mixedPort, cNode, cTargets))
            }
        } ?? #"{"ok":false,"error":"Service checks failed"}"#
    }

    public static func localizeCoreError(_ raw: String, locale: String = "en") -> String {
        callC(raw, locale, fallback: raw) { qzyrium_localize_core_error($0, $1) }
    }

    public static func resolveThemePalette(
        preference: String = "dark",
        isSystemDark: Bool = true,
        customPackJson: String = ""
    ) -> String {
        guard !containsInteriorNul(preference, customPackJson) else {
            return invalidInputJson
        }
        return preference.withCString { cPref in
            customPackJson.withCString { cCustom in
                takeCString(qzyrium_resolve_theme_palette(cPref, isSystemDark, cCustom))
            }
        } ?? #"{"ok":false,"error":"Failed to resolve theme palette"}"#
    }

    public static func fetchDirectOrigin() -> String {
        takeCString(qzyrium_fetch_direct_origin()) ?? #"{"ok":false,"error":"Direct origin unavailable"}"#
    }

    public static func fetchSubscription(
        url: String,
        userAgent: String = "",
        hwidSalt: String = "",
        proxyUrl: String = ""
    ) -> String {
        guard !containsInteriorNul(url, userAgent, hwidSalt, proxyUrl) else {
            return invalidInputJson
        }
        return url.withCString { cUrl in
            userAgent.withCString { cUa in
                hwidSalt.withCString { cSalt in
                    proxyUrl.withCString { cProxy in
                        takeCString(qzyrium_fetch_subscription(cUrl, cUa, cSalt, cProxy))
                    }
                }
            }
        } ?? #"{"ok":false,"error":"Failed to fetch subscription"}"#
    }

    public static func convertSubscriptionWithOptions(
        _ input: String,
        includeAutoGroup: Bool = true,
        autoIntervalSecs: UInt64 = 300,
        autoMaxCandidates: Int = 0
    ) -> String? {
        guard autoMaxCandidates >= 0 else { return nil }
        return callC(input) {
            qzyrium_convert_subscription_with_options(
                $0,
                includeAutoGroup,
                autoIntervalSecs,
                autoMaxCandidates
            )
        }
    }

    public static func fetchSubscriptionWithOptions(
        url: String,
        userAgent: String = "",
        hwidSalt: String = "",
        proxyUrl: String = "",
        includeAutoGroup: Bool = true,
        autoIntervalSecs: UInt64 = 300,
        autoMaxCandidates: Int = 0
    ) -> String {
        guard autoMaxCandidates >= 0, !containsInteriorNul(url, userAgent, hwidSalt, proxyUrl) else {
            return invalidInputJson
        }
        return url.withCString { cUrl in
            userAgent.withCString { cUa in
                hwidSalt.withCString { cSalt in
                    proxyUrl.withCString { cProxy in
                        takeCString(
                            qzyrium_fetch_subscription_with_options(
                                cUrl,
                                cUa,
                                cSalt,
                                cProxy,
                                includeAutoGroup,
                                autoIntervalSecs,
                                autoMaxCandidates
                            )
                        )
                    }
                }
            }
        } ?? #"{"ok":false,"error":"Failed to fetch subscription"}"#
    }

    public static func fetchProfileLogo(url: String, cacheDir: String) -> String {
        callC(url, cacheDir, fallback: #"{"ok":false,"error":"Failed to fetch profile logo"}"#, nulFallback: invalidInputJson) {
            qzyrium_fetch_profile_logo($0, $1)
        }
    }

    public static func downloadAndSanitizeBackground(
        url: String,
        cacheDir: String,
        fallbackProxy: String = ""
    ) -> String {
        callC(url, cacheDir, fallbackProxy, fallback: #"{"ok":false,"error":"Failed to download background image"}"#, nulFallback: invalidInputJson) {
            qzyrium_download_and_sanitize_background($0, $1, $2)
        }
    }

    public static func sanitizeSettingsJson(_ rawJson: String) -> String {
        callC(rawJson, fallback: #"{"ok":false,"error":"Failed to sanitize settings JSON"}"#, nulFallback: invalidInputJson) {
            qzyrium_sanitize_settings_json($0)
        }
    }
}
