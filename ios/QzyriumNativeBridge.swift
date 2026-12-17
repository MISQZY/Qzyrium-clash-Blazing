import Foundation
import QzyriumCore

/// Safe Swift wrapper around `QzyriumCore.xcframework` (`crates/qzyrium-mobile`).
public enum QzyriumNativeBridge {
    private static func takeCString(_ ptr: UnsafeMutablePointer<CChar>?) -> String? {
        guard let ptr else { return nil }
        defer { qzyrium_free_string(ptr) }
        return String(cString: ptr)
    }

    public static func coreVersion() -> String {
        takeCString(qzyrium_core_version()) ?? "unknown"
    }

    public static func convertSubscription(_ raw: String) -> String? {
        raw.withCString { cRaw in
            takeCString(qzyrium_convert_subscription(cRaw))
        }
    }

    public static func buildConfig(
        profileYaml: String,
        mixedPort: UInt16 = 7895,
        controllerPort: UInt16 = 9095
    ) -> String? {
        profileYaml.withCString { cYaml in
            takeCString(qzyrium_build_config(cYaml, mixedPort, controllerPort))
        }
    }

    public static func buildConfigWithSettings(
        profileYaml: String,
        settingsJson: String = "",
        customRulesJson: String = "[]"
    ) -> String? {
        profileYaml.withCString { cYaml in
            settingsJson.withCString { cSettings in
                customRulesJson.withCString { cRules in
                    takeCString(qzyrium_build_config_with_settings(cYaml, cSettings, cRules))
                }
            }
        }
    }

    public static func parseOfflineProxies(
        profileYaml: String,
        runDir: String,
        selectedJson: String = "{}"
    ) -> String {
        profileYaml.withCString { cYaml in
            runDir.withCString { cDir in
                selectedJson.withCString { cSel in
                    takeCString(qzyrium_parse_offline_proxies(cYaml, cDir, cSel)) ?? #"{"groups":[],"nodes":{}}"#
                }
            }
        }
    }

    public static func parseClashDeepLink(_ uri: String) -> String {
        uri.withCString { cUri in
            takeCString(qzyrium_parse_clash_deep_link(cUri)) ?? #"{"ok":false}"#
        }
    }

    public static func validateRule(type: String, payload: String) -> String {
        type.withCString { cType in
            payload.withCString { cPayload in
                takeCString(qzyrium_validate_rule(cType, cPayload)) ?? #"{"valid":false}"#
            }
        }
    }

    public static func checkAppUpdate(currentVersion: String, target: String = "ios") -> String {
        target.withCString { cTarget in
            currentVersion.withCString { cVersion in
                takeCString(qzyrium_check_app_update(cTarget, cVersion)) ?? #"{"ok":false}"#
            }
        }
    }
}
