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

        let settings = NEPacketTunnelNetworkSettings(tunnelRemoteAddress: "127.0.0.1")
        settings.mtu = 4096

        let ipv4 = NEIPv4Settings(addresses: [tunnelAddress], subnetMasks: [tunnelSubnetMask])
        ipv4.includedRoutes = [NEIPv4Route.default()]
        settings.ipv4Settings = ipv4
        // TODO: `includedRoutes` currently configures IPv4 only; add `NEIPv6Settings` when dual-stack TUN is enabled.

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
