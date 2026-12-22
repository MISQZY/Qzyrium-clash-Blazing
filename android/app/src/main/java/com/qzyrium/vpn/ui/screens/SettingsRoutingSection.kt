package com.qzyrium.vpn.ui.screens

import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.qzyrium.vpn.R
import com.qzyrium.vpn.data.AppSettings
import com.qzyrium.vpn.data.SplitTunnelMode
import com.qzyrium.vpn.ui.components.QzyriumFocusableCard
import com.qzyrium.vpn.ui.components.QzyriumFocusableChip
import com.qzyrium.vpn.ui.components.QzyriumSegmentedControl
import com.qzyrium.vpn.ui.components.QzyriumToggleRow
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.resStr

@Composable
internal fun SettingsSplitTunnelCard(
    settings: AppSettings,
    onSetSplitMode: (SplitTunnelMode) -> Unit,
    onOpenAppPicker: () -> Unit,
) {
    val c = LocalQzyriumColors.current
    QzyriumFocusableCard(modifier = Modifier.fillMaxWidth()) {
        SettingsSectionHeader(
            iconRes = R.drawable.ic_tabler_radar,
            title = resStr(R.string.settings_routing_per_app_split_tunneling),
        )
        Spacer(Modifier.height(4.dp))
        Text(
            text = if (settings.enableTun) {
                resStr(R.string.settings_routing_bypass_selected_apps_from_vpn_or)
            } else {
                resStr(R.string.settings_routing_applies_only_in_tun_mode_currently)
            },
            fontSize = 13.sp,
            color = c.mutedForeground,
        )
        Spacer(Modifier.height(10.dp))
        SplitTunnelModeSelector(
            mode = settings.splitTunnelMode,
            onSelect = onSetSplitMode,
            segmented = false,
        )
        if (settings.splitTunnelMode != SplitTunnelMode.DISABLED) {
            Spacer(Modifier.height(10.dp))
            QzyriumFocusableChip(
                label = "${resStr(R.string.settings_routing_choose_apps)} (${settings.splitTunnelPackages.size})",
                active = true,
                onClick = onOpenAppPicker,
            )
        }
    }
}

@Composable
internal fun SettingsNetworkCard(
    settings: AppSettings,
    expanded: Boolean,
    onToggleExpanded: () -> Unit,
    onSetTun: (Boolean) -> Unit,
    onSetIpv6: (Boolean) -> Unit,
    onSetAllowLan: (Boolean) -> Unit,
) {
    val c = LocalQzyriumColors.current
    val proxyLbl = resStr(R.string.settings_routing_proxy)
    val connModeOptions = remember(proxyLbl) { listOf("TUN", proxyLbl) }
    val modeText = if (settings.enableTun) "TUN" else "$proxyLbl :${settings.mixedPort}"
    val netSummary = buildString {
        append(modeText)
        if (settings.ipv6) append(" · IPv6")
        if (settings.allowLan) append(" · LAN")
    }
    CollapsibleSettingsGroupCard(
        iconRes = R.drawable.ic_tabler_network,
        title = resStr(R.string.settings_routing_connection_mode_amp_network),
        summary = netSummary,
        expanded = expanded,
        onToggle = onToggleExpanded,
    ) {
        QzyriumSegmentedControl(
            options = connModeOptions,
            selectedIndex = if (settings.enableTun) 0 else 1,
            onSelect = { onSetTun(it == 0) },
            accentSelected = true,
        )
        Spacer(Modifier.height(8.dp))
        Text(
            text = if (settings.enableTun) {
                resStr(R.string.settings_routing_system_vpn_tunnel_intercepts_traffic_from)
            } else {
                resStr(R.string.settings_routing_local_http_socks5_proxy_only_on, settings.mixedPort)
            },
            fontSize = 13.sp,
            color = c.mutedForeground,
        )
        Spacer(Modifier.height(10.dp))
        QzyriumToggleRow(
            title = "IPv6",
            description = resStr(R.string.settings_routing_route_ipv6_packets_inside_vpn_tunnel),
            checked = settings.ipv6,
            onToggle = { onSetIpv6(!settings.ipv6) },
        )
        Spacer(Modifier.height(4.dp))
        QzyriumToggleRow(
            title = resStr(R.string.settings_routing_allow_lan_proxy),
            description = resStr(R.string.settings_routing_allow_lan_devices_to_connect_to, settings.mixedPort),
            checked = settings.allowLan,
            onToggle = { onSetAllowLan(!settings.allowLan) },
        )
    }
}

@Composable
internal fun SettingsDnsSnifferCard(
    settings: AppSettings,
    expanded: Boolean,
    onToggleExpanded: () -> Unit,
    onSetDnsOverride: (Boolean) -> Unit,
    onSetDnsFakeIp: (Boolean) -> Unit,
    onSetSnifferOverride: (Boolean) -> Unit,
    onSetSnifferEnabled: (Boolean) -> Unit,
) {
    val dnsSummary = when {
        settings.dnsOverrideEnabled && settings.snifferOverrideEnabled -> "DNS · Sniffer"
        settings.dnsOverrideEnabled -> if (settings.dnsFakeIp) "DNS · Fake-IP" else "DNS · Redir-Host"
        settings.snifferOverrideEnabled -> if (settings.snifferEnabled) "Sniffer" else resStr(R.string.settings_routing_sniffer_off)
        else -> resStr(R.string.settings_routing_default_from_profile)
    }
    CollapsibleSettingsGroupCard(
        iconRes = R.drawable.ic_tabler_world_search,
        title = resStr(R.string.settings_routing_dns_amp_sniffer),
        summary = dnsSummary,
        expanded = expanded,
        onToggle = onToggleExpanded,
    ) {
        QzyriumToggleRow(
            title = resStr(R.string.settings_routing_override_dns_127_0_0_1),
            description = resStr(R.string.settings_routing_use_built_in_core_dns_resolver),
            checked = settings.dnsOverrideEnabled,
            onToggle = { onSetDnsOverride(!settings.dnsOverrideEnabled) },
        )
        if (settings.dnsOverrideEnabled) {
            Spacer(Modifier.height(4.dp))
            QzyriumToggleRow(
                title = resStr(R.string.settings_routing_fake_ip_mode),
                description = resStr(R.string.settings_routing_recommended_for_tun_mode),
                checked = settings.dnsFakeIp,
                onToggle = { onSetDnsFakeIp(!settings.dnsFakeIp) },
            )
        }
        Spacer(Modifier.height(4.dp))
        QzyriumToggleRow(
            title = resStr(R.string.settings_routing_override_sniffer),
            description = resStr(R.string.settings_routing_override_tls_http_domain_sniffer),
            checked = settings.snifferOverrideEnabled,
            onToggle = { onSetSnifferOverride(!settings.snifferOverrideEnabled) },
        )
        if (settings.snifferOverrideEnabled) {
            Spacer(Modifier.height(4.dp))
            QzyriumToggleRow(
                title = resStr(R.string.settings_routing_enable_sniffer_tls_http),
                description = resStr(R.string.settings_routing_detect_domains_via_sni_host_headers),
                checked = settings.snifferEnabled,
                onToggle = { onSetSnifferEnabled(!settings.snifferEnabled) },
            )
        }
    }
}
