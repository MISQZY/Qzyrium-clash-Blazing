import Foundation
import NetworkExtension

/// iOS / macOS `NEPacketTunnelProvider` config-staging template wired to `QzyriumNativeBridge`.
/// Stays well under the 15 MB iOS NetworkExtension memory budget by running Rust `qzyrium-core`
/// for subscription conversion and config synthesis.
///
/// TODO: Mihomo packet-loop integration is not yet wired; this provider currently validates and
/// stages `config.yaml` in the App Group container and configures virtual network settings only.
final class QzyriumPacketTunnelProvider: NEPacketTunnelProvider {
    private let tunnelAddress = "198.18.0.1"
    private let tunnelSubnetMask = "255.254.0.0"
    private let dnsAddress = "198.18.0.2"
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
            completionHandler(Self.makeError(1001, "Active profile YAML is empty."))
            return
        }

        let renderedConfig: String
        switch QzyriumNativeBridge.buildConfigWithSettingsResult(
            profileYaml: profileYaml,
            settingsJson: settingsJson,
            customRulesJson: customRulesJson
        ) {
        case .success(let yaml):
            renderedConfig = yaml
        case .failure(let error):
            completionHandler(error)
            return
        }

        // Stage validated config in the App Group container with file protection & 0600 permissions,
        // then fail closed before calling setTunnelNetworkSettings so we never blackhole traffic.
        let groupId = appGroupId
        let filename = configFilename
        guard let container = FileManager.default.containerURL(
            forSecurityApplicationGroupIdentifier: groupId
        ) else {
            completionHandler(Self.makeError(1002, "Failed to locate App Group container \(groupId)."))
            return
        }
        let cfgUrl = container.appendingPathComponent(filename)
        do {
            guard let configData = renderedConfig.data(using: .utf8) else {
                throw Self.makeError(1003, "Failed to encode rendered config as UTF-8.")
            }
            try configData.write(
                to: cfgUrl,
                options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication]
            )
            try FileManager.default.setAttributes(
                [.posixPermissions: NSNumber(value: 0o600)],
                ofItemAtPath: cfgUrl.path
            )
        } catch {
            completionHandler(error)
            return
        }

        // Refuse to install default IPv4/DNS routes until the packet-tunnel engine is wired.
        _ = (tunnelAddress, tunnelSubnetMask, dnsAddress)
        completionHandler(
            Self.makeError(
                1004,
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
