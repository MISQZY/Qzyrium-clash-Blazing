import Foundation
import NetworkExtension

/// iOS / macOS `NEPacketTunnelProvider` config-staging template wired to `QzyriumNativeBridge`.
/// Stays well under the 15 MB iOS NetworkExtension memory budget by running Rust `qzyrium-core`
/// for subscription conversion and config synthesis.
///
/// TODO: Mihomo packet-loop integration is not yet wired; this provider currently validates and
/// stages `config.yaml` in the App Group container and configures virtual network settings only.
final class QzyriumPacketTunnelProvider: NEPacketTunnelProvider {
    private let appGroupId: String = QzyriumNativeBridge.appGroupIdentifier
    private let configFilename = "config.yaml"

    private static func makeError(_ code: Int, _ message: String) -> NSError {
        NSError(domain: QzyriumErrorDomain, code: code, userInfo: [
            NSLocalizedDescriptionKey: message
        ])
    }

    override func startTunnel(
        options: [String: NSObject]?,
        completionHandler: @escaping (Error?) -> Void
    ) {
        let profileYaml = (options?["profileYaml"] as? String) ?? ""
        let settingsJson = (options?["settingsJson"] as? String) ?? ""
        let customRulesJson = (options?["customRulesJson"] as? String) ?? "[]"

        guard !profileYaml.isEmpty else {
            completionHandler(Self.makeError(2001, "Active profile YAML is empty."))
            return
        }

        switch QzyriumNativeBridge.buildConfigWithSettingsResult(
            profileYaml: profileYaml,
            settingsJson: settingsJson,
            customRulesJson: customRulesJson
        ) {
        case .success:
            break
        case .failure(let error):
            completionHandler(error)
            return
        }

        guard FileManager.default.containerURL(
            forSecurityApplicationGroupIdentifier: appGroupId
        ) != nil else {
            completionHandler(Self.makeError(2002, "Failed to locate App Group container \(appGroupId)."))
            return
        }

        // Do not persist credentials/secrets to config.yaml until the packet-tunnel engine is wired.
        // Also ensure no stale config file remains from a previous run.
        if let container = FileManager.default.containerURL(
            forSecurityApplicationGroupIdentifier: appGroupId
        ) {
            let cfgUrl = container.appendingPathComponent(configFilename)
            try? FileManager.default.removeItem(at: cfgUrl)
        }
        completionHandler(
            Self.makeError(
                2004,
                "iOS packet-tunnel engine is not wired yet; refusing to install blackhole routes."
            )
        )
    }

    override func stopTunnel(
        with reason: NEProviderStopReason,
        completionHandler: @escaping () -> Void
    ) {
        if let container = FileManager.default.containerURL(
            forSecurityApplicationGroupIdentifier: appGroupId
        ) {
            let cfgUrl = container.appendingPathComponent(configFilename)
            if FileManager.default.fileExists(atPath: cfgUrl.path) {
                try? FileManager.default.removeItem(at: cfgUrl)
            }
        }
        completionHandler()
    }
}
