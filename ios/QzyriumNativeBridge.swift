import Foundation
import QzyriumCore

/// Safe Swift wrapper around `QzyriumCore.xcframework` (`crates/qzyrium-mobile`).
public enum QzyriumNativeBridge {
    private static func takeCString(_ ptr: UnsafeMutablePointer<CChar>?) -> String? {
        guard let ptr else { return nil }
        defer { qzyrium_free_string(ptr) }
        return String(cString: ptr)
    }

    private static func containsInteriorNul(_ values: String...) -> Bool {
        values.contains { $0.utf8.contains(0) }
    }

    public static func coreVersion() -> String {
        takeCString(qzyrium_core_version()) ?? "unknown"
    }

    public static func convertSubscription(_ raw: String) -> String? {
        guard !containsInteriorNul(raw) else { return nil }
        return raw.withCString { cRaw in
            takeCString(qzyrium_convert_subscription(cRaw))
        }
    }

    public static func buildConfig(
        profileYaml: String,
        mixedPort: UInt16 = 7895,
        controllerPort: UInt16 = 9095
    ) -> String? {
        guard !containsInteriorNul(profileYaml) else { return nil }
        return profileYaml.withCString { cYaml in
            takeCString(qzyrium_build_config(cYaml, mixedPort, controllerPort))
        }
    }

    public static func buildConfigWithSettings(
        profileYaml: String,
        settingsJson: String = "",
        customRulesJson: String = "[]"
    ) -> String? {
        guard !containsInteriorNul(profileYaml, settingsJson, customRulesJson) else { return nil }
        return profileYaml.withCString { cYaml in
            settingsJson.withCString { cSettings in
                customRulesJson.withCString { cRules in
                    takeCString(qzyrium_build_config_with_settings(cYaml, cSettings, cRules))
                }
            }
        }
    }

    public static func buildConfigWithSettingsResult(
        profileYaml: String,
        settingsJson: String = "",
        customRulesJson: String = "[]"
    ) -> Result<String, NSError> {
        guard !containsInteriorNul(profileYaml, settingsJson, customRulesJson) else {
            return .failure(NSError(domain: "com.qzyrium.vpn", code: 1002, userInfo: [
                NSLocalizedDescriptionKey: "Input contains an unexpected NUL byte."
            ]))
        }
        let rawJson = profileYaml.withCString { cYaml in
            settingsJson.withCString { cSettings in
                customRulesJson.withCString { cRules in
                    takeCString(qzyrium_build_config_with_settings_result(cYaml, cSettings, cRules))
                }
            }
        }
        guard let rawJson,
              let data = rawJson.data(using: .utf8),
              let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        else {
            return .failure(NSError(domain: "com.qzyrium.vpn", code: 1001, userInfo: [
                NSLocalizedDescriptionKey: "Failed to build Mihomo configuration from profile YAML."
            ]))
        }
        if let ok = obj["ok"] as? Bool, ok, let yaml = obj["yaml"] as? String, !yaml.isEmpty {
            return .success(yaml)
        }
        let message = (obj["error"] as? String) ?? "Failed to build Mihomo configuration from profile YAML."
        return .failure(NSError(domain: "com.qzyrium.vpn", code: 1001, userInfo: [
            NSLocalizedDescriptionKey: message
        ]))
    }

    public static func parseOfflineProxies(
        profileYaml: String,
        runDir: String,
        selectedJson: String = "{}"
    ) -> String {
        guard !containsInteriorNul(profileYaml, runDir, selectedJson) else {
            return #"{"groups":[],"nodes":[]}"#
        }
        return profileYaml.withCString { cYaml in
            runDir.withCString { cDir in
                selectedJson.withCString { cSel in
                    takeCString(qzyrium_parse_offline_proxies(cYaml, cDir, cSel)) ?? #"{"groups":[],"nodes":[]}"#
                }
            }
        }
    }

    public static func parseClashDeepLink(_ uri: String) -> String {
        guard !containsInteriorNul(uri) else { return #"{"ok":false}"# }
        return uri.withCString { cUri in
            takeCString(qzyrium_parse_clash_deep_link(cUri)) ?? #"{"ok":false}"#
        }
    }

    public static func validateRule(type: String, payload: String) -> String {
        guard !containsInteriorNul(type, payload) else { return #"{"valid":false}"# }
        return type.withCString { cType in
            payload.withCString { cPayload in
                takeCString(qzyrium_validate_rule(cType, cPayload)) ?? #"{"valid":false}"#
            }
        }
    }

    public static func resolveEffectiveRules(
        baseRulesJson: String,
        customRulesJson: String
    ) -> String {
        guard !containsInteriorNul(baseRulesJson, customRulesJson) else { return "[]" }
        return baseRulesJson.withCString { cBase in
            customRulesJson.withCString { cCustom in
                takeCString(qzyrium_resolve_effective_rules(cBase, cCustom)) ?? "[]"
            }
        }
    }

    public static func resolveEffectiveRulesChecked(
        baseRulesJson: String,
        customRulesJson: String
    ) -> Result<[String], NSError> {
        guard !containsInteriorNul(baseRulesJson, customRulesJson) else {
            return .failure(NSError(domain: "com.qzyrium.vpn", code: 1002, userInfo: [
                NSLocalizedDescriptionKey: "Input contains an unexpected NUL byte."
            ]))
        }
        let rawJson = baseRulesJson.withCString { cBase in
            customRulesJson.withCString { cCustom in
                takeCString(qzyrium_resolve_effective_rules_checked(cBase, cCustom))
            }
        }
        guard let rawJson,
              let data = rawJson.data(using: .utf8),
              let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        else {
            return .failure(NSError(domain: "com.qzyrium.vpn", code: 1003, userInfo: [
                NSLocalizedDescriptionKey: "Failed to resolve effective rules."
            ]))
        }
        if let ok = obj["ok"] as? Bool, ok, let rules = obj["rules"] as? [String] {
            return .success(rules)
        }
        let message = (obj["error"] as? String) ?? "Failed to resolve effective rules."
        return .failure(NSError(domain: "com.qzyrium.vpn", code: 1003, userInfo: [
            NSLocalizedDescriptionKey: message
        ]))
    }

    public static func parseBaseRulesFromYaml(_ profileYaml: String) -> String {
        guard !containsInteriorNul(profileYaml) else { return "[]" }
        return profileYaml.withCString { cYaml in
            takeCString(qzyrium_parse_base_rules_from_yaml(cYaml)) ?? "[]"
        }
    }

    public static func mergeRuleOverrides(
        baseRulesJson: String,
        customRulesJson: String
    ) -> String {
        guard !containsInteriorNul(baseRulesJson, customRulesJson) else {
            return #"{"ok":false,"error":"Invalid input"}"#
        }
        return baseRulesJson.withCString { cBase in
            customRulesJson.withCString { cCustom in
                takeCString(qzyrium_merge_rule_overrides(cBase, cCustom))
                    ?? #"{"ok":false,"error":"Merge failed"}"#
            }
        }
    }

    public static func toCustomRules(_ visualRulesJson: String) -> String {
        guard !containsInteriorNul(visualRulesJson) else {
            return #"{"ok":false,"error":"Invalid input"}"#
        }
        return visualRulesJson.withCString { cVis in
            takeCString(qzyrium_to_custom_rules(cVis))
                ?? #"{"ok":false,"error":"Conversion failed"}"#
        }
    }

    public static func serializeRulesToYaml(_ visualRulesJson: String) -> String {
        guard !containsInteriorNul(visualRulesJson) else {
            return #"{"ok":false,"error":"Invalid input"}"#
        }
        return visualRulesJson.withCString { cVis in
            takeCString(qzyrium_serialize_rules_to_yaml(cVis))
                ?? #"{"ok":false,"error":"Serialization failed"}"#
        }
    }

    public static func parseYamlToVisualRules(
        yamlText: String,
        baseRulesJson: String
    ) -> String {
        guard !containsInteriorNul(yamlText, baseRulesJson) else {
            return #"{"ok":false,"error":"Invalid input"}"#
        }
        return yamlText.withCString { cYaml in
            baseRulesJson.withCString { cBase in
                takeCString(qzyrium_parse_yaml_to_visual_rules(cYaml, cBase))
                    ?? #"{"ok":false,"error":"Parse failed"}"#
            }
        }
    }

    public static func collectProxyGroupsFromYaml(_ profileYaml: String) -> String {
        guard !containsInteriorNul(profileYaml) else { return "[]" }
        return profileYaml.withCString { cYaml in
            takeCString(qzyrium_collect_proxy_groups_from_yaml(cYaml)) ?? "[]"
        }
    }

    public static func checkAppUpdate(currentVersion: String, target: String = "ios") -> String {
        guard !containsInteriorNul(currentVersion, target) else { return #"{"ok":false}"# }
        return target.withCString { cTarget in
            currentVersion.withCString { cVersion in
                takeCString(qzyrium_check_app_update(cTarget, cVersion)) ?? #"{"ok":false}"#
            }
        }
    }
}
