package com.qzyrium.vpn.ui.screens

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.lazy.LazyRow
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
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.tr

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
            title = tr("Раздельное туннелирование", "Per-App Split Tunneling"),
        )
        Spacer(Modifier.height(4.dp))
        Text(
            text = if (settings.enableTun) {
                tr(
                    "Исключите выбранные приложения из VPN или направляйте только их.",
                    "Bypass selected apps from VPN or route only selected apps.",
                )
            } else {
                tr(
                    "Доступно только в режиме TUN (сейчас включён режим Прокси).",
                    "Applies only in TUN mode (currently in Proxy mode).",
                )
            },
            fontSize = 13.sp,
            color = c.mutedForeground,
        )
        Spacer(Modifier.height(10.dp))
        LazyRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            item(key = "split-off") {
                QzyriumFocusableChip(
                    label = tr("Выкл", "Off"),
                    active = settings.splitTunnelMode == SplitTunnelMode.DISABLED,
                    onClick = { onSetSplitMode(SplitTunnelMode.DISABLED) },
                )
            }
            item(key = "split-bypass") {
                QzyriumFocusableChip(
                    label = tr("Исключить", "Bypass"),
                    active = settings.splitTunnelMode == SplitTunnelMode.BYPASS_SELECTED,
                    onClick = { onSetSplitMode(SplitTunnelMode.BYPASS_SELECTED) },
                )
            }
            item(key = "split-only") {
                QzyriumFocusableChip(
                    label = tr("Только выбранные", "Proxy Only"),
                    active = settings.splitTunnelMode == SplitTunnelMode.PROXY_ONLY_SELECTED,
                    onClick = { onSetSplitMode(SplitTunnelMode.PROXY_ONLY_SELECTED) },
                )
            }
        }
        if (settings.splitTunnelMode != SplitTunnelMode.DISABLED) {
            Spacer(Modifier.height(10.dp))
            QzyriumFocusableChip(
                label = "${tr("Выбрать приложения", "Choose Apps")} (${settings.splitTunnelPackages.size})",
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
    val proxyLbl = tr("Прокси", "Proxy")
    val connModeOptions = remember(proxyLbl) { listOf("TUN", proxyLbl) }
    val modeText = if (settings.enableTun) "TUN" else "$proxyLbl :${settings.mixedPort}"
    val netSummary = buildString {
        append(modeText)
        if (settings.ipv6) append(" · IPv6")
        if (settings.allowLan) append(" · LAN")
    }
    CollapsibleSettingsGroupCard(
        iconRes = R.drawable.ic_tabler_network,
        title = tr("Режим подключения и сеть", "Connection Mode & Network"),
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
                tr(
                    "Системный VPN-туннель перехватывает трафик выбранных приложений автоматически.",
                    "System VPN tunnel intercepts traffic from selected apps automatically.",
                )
            } else {
                tr(
                    "Только локальный HTTP/SOCKS5 прокси на 127.0.0.1:${settings.mixedPort} (Split-Tunnel и IPv6 TUN не применяются).",
                    "Local HTTP/SOCKS5 proxy only on 127.0.0.1:${settings.mixedPort} (Split-Tunnel & IPv6 TUN do not apply).",
                )
            },
            fontSize = 13.sp,
            color = c.mutedForeground,
        )
        Spacer(Modifier.height(10.dp))
        SettingsToggleRow(
            title = "IPv6",
            description = tr("Маршрутизация IPv6 внутри VPN-туннеля.", "Route IPv6 packets inside VPN tunnel."),
            checked = settings.ipv6,
            onToggle = { onSetIpv6(!settings.ipv6) },
        )
        Spacer(Modifier.height(4.dp))
        SettingsToggleRow(
            title = tr("Доступ по LAN (Allow LAN)", "Allow LAN Proxy"),
            description = tr(
                "Разрешить устройствам в Wi-Fi доступ к прокси :${settings.mixedPort}.",
                "Allow LAN devices to connect to local proxy :${settings.mixedPort}.",
            ),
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
        settings.snifferOverrideEnabled -> if (settings.snifferEnabled) "Sniffer" else tr("Sniffer выкл", "Sniffer off")
        else -> tr("По умолчанию (из профиля)", "Default (from profile)")
    }
    CollapsibleSettingsGroupCard(
        iconRes = R.drawable.ic_tabler_world_search,
        title = tr("DNS и Sniffer", "DNS & Sniffer"),
        summary = dnsSummary,
        expanded = expanded,
        onToggle = onToggleExpanded,
    ) {
        SettingsToggleRow(
            title = tr("Переопределять DNS (127.0.0.1:1053)", "Override DNS (127.0.0.1:1053)"),
            description = tr("Использовать встроенный DNS Mihomo.", "Use Mihomo built-in DNS resolver."),
            checked = settings.dnsOverrideEnabled,
            onToggle = { onSetDnsOverride(!settings.dnsOverrideEnabled) },
        )
        if (settings.dnsOverrideEnabled) {
            Spacer(Modifier.height(4.dp))
            SettingsToggleRow(
                title = tr("Режим Fake-IP", "Fake-IP Mode"),
                description = tr("Рекомендуется для TUN-режима.", "Recommended for TUN mode."),
                checked = settings.dnsFakeIp,
                onToggle = { onSetDnsFakeIp(!settings.dnsFakeIp) },
            )
        }
        Spacer(Modifier.height(4.dp))
        SettingsToggleRow(
            title = tr("Переопределять Sniffer", "Override Sniffer"),
            description = tr("Переопределение параметров TLS/HTTP sniffer.", "Override TLS/HTTP domain sniffer."),
            checked = settings.snifferOverrideEnabled,
            onToggle = { onSetSnifferOverride(!settings.snifferOverrideEnabled) },
        )
        if (settings.snifferOverrideEnabled) {
            Spacer(Modifier.height(4.dp))
            SettingsToggleRow(
                title = tr("Включить Sniffer (TLS/HTTP)", "Enable Sniffer (TLS/HTTP)"),
                description = tr("Определять домены по SNI/Host.", "Detect domains via SNI/Host headers."),
                checked = settings.snifferEnabled,
                onToggle = { onSetSnifferEnabled(!settings.snifferEnabled) },
            )
        }
    }
}
