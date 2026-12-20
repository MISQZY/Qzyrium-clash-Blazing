import Foundation
import NetworkExtension

/// iOS / macOS `NEPacketTunnelProvider` template wired to `QzyriumNativeBridge`.
/// Stays well under the 15 MB iOS NetworkExtension memory budget by running Rust `qzyrium-core`
/// for subscription conversion and config synthesis.
final class QzyriumPacketTunnelProvider: NEPacketTunnelProvider {
    private let tunnelAddress = "198.18.0.1"
    private let tunnelSubnetMask = "255.254.0.0"
    private let dnsAddress = "198.18.0.2"
    private let appGroupId = "group.com.qzyrium.vpn"
    private let configFilename = "config.yaml"

    override func startTunnel(
        options: [String: NSObject]?,
        completionHandler: @escaping (Error?) -> Void
    ) {
        let profileYaml = (options?["profileYaml"] as? String) ?? ""
        let settingsJson = (options?["settingsJson"] as? String) ?? ""
        let customRulesJson = (options?["customRulesJson"] as? String) ?? "[]"

        guard !profileYaml.isEmpty else {
            completionHandler(NSError(domain: "com.qzyrium.vpn", code: 1001, userInfo: [
                NSLocalizedDescriptionKey: "Active profile YAML is empty."
            ]))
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

        let settings = NEPacketTunnelNetworkSettings(tunnelRemoteAddress: "127.0.0.1")
        settings.mtu = 4096

        let ipv4 = NEIPv4Settings(addresses: [tunnelAddress], subnetMasks: [tunnelSubnetMask])
        ipv4.includedRoutes = [NEIPv4Route.default()]
        settings.ipv4Settings = ipv4

        let dns = NEDNSSettings(servers: [dnsAddress])
        dns.matchDomains = [""]
        settings.dnsSettings = dns

        let groupId = appGroupId
        let filename = configFilename
        setTunnelNetworkSettings(settings) { error in
            if let error {
                completionHandler(error)
                return
            }
            // Write rendered config into App Group container with file protection & 0600 permissions.
            guard let container = FileManager.default.containerURL(
                forSecurityApplicationGroupIdentifier: groupId
            ) else {
                completionHandler(NSError(domain: "com.qzyrium.vpn", code: 1002, userInfo: [
                    NSLocalizedDescriptionKey: "Failed to locate App Group container \(groupId)."
                ]))
                return
            }
            let cfgUrl = container.appendingPathComponent(filename)
            do {
                guard let configData = renderedConfig.data(using: .utf8) else {
                    throw NSError(domain: "com.qzyrium.vpn", code: 1003, userInfo: [
                        NSLocalizedDescriptionKey: "Failed to encode rendered config as UTF-8."
                    ])
                }
                try configData.write(
                    to: cfgUrl,
                    options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication]
                )
                try FileManager.default.setAttributes(
                    [.posixPermissions: NSNumber(value: 0o600)],
                    ofItemAtPath: cfgUrl.path
                )
                completionHandler(nil)
            } catch {
                completionHandler(error)
            }
        }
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
