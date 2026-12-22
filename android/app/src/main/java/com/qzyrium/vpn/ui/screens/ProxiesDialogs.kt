package com.qzyrium.vpn.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.ContentCopy
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.qzyrium.vpn.data.ExitIpInfo
import com.qzyrium.vpn.data.ProxyProviderInfo
import com.qzyrium.vpn.data.RuleProviderInfo
import com.qzyrium.vpn.data.ServiceCheckResultItem
import com.qzyrium.vpn.data.countryCodeToFlag
import com.qzyrium.vpn.data.formatIsoTimestamp
import com.qzyrium.vpn.ui.components.QzyriumBadge
import com.qzyrium.vpn.ui.components.QzyriumFocusableChip
import com.qzyrium.vpn.ui.components.QzyriumIconButton
import com.qzyrium.vpn.ui.components.QzyriumModalDialog
import com.qzyrium.vpn.ui.components.QzyriumSegmentedControl
import com.qzyrium.vpn.ui.components.tvFocusableListRow
import com.qzyrium.vpn.ui.theme.LocalDeviceClass
import com.qzyrium.vpn.ui.theme.LocalIsRussian
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.UiDeviceClass
import com.qzyrium.vpn.ui.theme.tonalControlBg
import com.qzyrium.vpn.ui.theme.tonalWellBg
import com.qzyrium.vpn.ui.theme.tr
import com.qzyrium.vpn.ui.theme.trCount
import java.util.Locale

private val ServiceIpBoxShape = RoundedCornerShape(10.dp)

@Immutable
internal data class ProvidersModalSlice(
    val loading: Boolean,
    val proxyProviders: List<ProxyProviderInfo>,
    val ruleProviders: List<RuleProviderInfo>,
    val updatingProxyProviders: Set<String>,
    val updatingRuleProviders: Set<String>,
)

@Immutable
internal data class ServiceCheckSlice(
    val open: Boolean,
    val running: Boolean,
    val activeTab: String,
    val ip: ExitIpInfo?,
    val results: List<ServiceCheckResultItem>,
)

internal fun localizeServiceCheckDetail(raw: String, isRu: Boolean): String {
    val trimmed = raw.trim()
    if (!isRu || trimmed.isEmpty()) return trimmed
    return when (trimmed.lowercase(Locale.US)) {
        "originals only" -> "Только оригиналы"
        "timeout" -> "Таймаут"
        "dns error" -> "Ошибка DNS"
        "tls error" -> "Ошибка TLS"
        "connection refused" -> "Соединение отклонено"
        "connection reset" -> "Соединение сброшено"
        "protocol error" -> "Ошибка протокола"
        "interrupted" -> "Прервано"
        "network error" -> "Ошибка сети"
        "error" -> "Ошибка"
        "unreachable" -> "Недоступно"
        "blocked" -> "Заблокировано"
        "restricted" -> "Ограничено"
        "available" -> "Доступно"
        "unknown" -> "Неизвестно"
        "challenged" -> "Капча"
        "rejected" -> "Отклонено"
        else -> trimmed
    }
}

@Composable
internal fun ServiceCheckModal(
    slice: ServiceCheckSlice,
    onSelectTab: (String) -> Unit,
    onRecheck: () -> Unit,
    onDismiss: () -> Unit,
    onNotifyCopied: (String) -> Unit,
) {
    val c = LocalQzyriumColors.current
    val isRu = LocalIsRussian.current
    val msUnit = tr("мс", "ms")
    val isTv = LocalDeviceClass.current == UiDeviceClass.TV
    val clipboard = LocalClipboardManager.current
    val copiedMsg = tr("IP скопирован", "IP copied")
    val selectedTabIdx = if (slice.activeTab.equals("default", ignoreCase = true)) 1 else 0

    QzyriumModalDialog(
        title = tr("Проверка сервисов и IP", "Service Check & Exit IP"),
        onDismiss = onDismiss,
        primaryActionLabel = if (slice.running) tr("Проверка…", "Checking…") else tr("Повторить", "Recheck"),
        onPrimaryAction = { if (!slice.running) onRecheck() },
    ) {
        QzyriumSegmentedControl(
            options = listOf(
                tr("Геопроверка", "GeoCheck"),
                tr("Базовые", "Default"),
            ),
            selectedIndex = selectedTabIdx,
            onSelect = { idx ->
                onSelectTab(if (idx == 1) "default" else "geocheck")
            },
        )

        slice.ip?.let { ip ->
            val flag = countryCodeToFlag(ip.countryCode)
            val locationLine = buildList {
                val countryLabel = buildString {
                    if (flag.isNotEmpty()) append("$flag ")
                    if (ip.country.isNotBlank()) append(ip.country)
                    if (ip.countryCode.isNotBlank()) {
                        if (ip.country.isNotBlank()) append(" (${ip.countryCode})") else append(ip.countryCode)
                    }
                }.trim()
                if (countryLabel.isNotEmpty()) add(countryLabel)
                if (ip.city.isNotBlank()) add(ip.city)
                if (ip.isp.isNotBlank()) add(ip.isp)
            }.joinToString(" · ")
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(ServiceIpBoxShape)
                    .background(tonalWellBg(c))
                    .padding(horizontal = 12.dp, vertical = 10.dp),
                verticalArrangement = Arrangement.spacedBy(5.dp),
            ) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = ip.ip,
                        fontWeight = FontWeight.SemiBold,
                        fontFamily = FontFamily.Monospace,
                        color = c.primary,
                        fontSize = 15.sp,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f),
                    )
                    QzyriumIconButton(
                        icon = Icons.Rounded.ContentCopy,
                        contentDescription = tr("Скопировать IP", "Copy IP"),
                        tint = c.mutedForeground,
                        size = 32.dp,
                        iconSize = 16.dp,
                        onClick = {
                            clipboard.setText(AnnotatedString(ip.ip))
                            onNotifyCopied(copiedMsg)
                        },
                    )
                }
                if (locationLine.isNotEmpty()) {
                    Text(
                        text = locationLine,
                        fontSize = 13.sp,
                        color = c.mutedForeground,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                if (ip.asn.isNotBlank() || ip.ipType.isNotBlank()) {
                    Row(
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        if (ip.asn.isNotBlank()) {
                            QzyriumBadge(
                                text = ip.asn,
                                color = c.mutedForeground,
                                backgroundColor = tonalControlBg(c),
                                fontSize = 11.sp,
                            )
                        }
                        if (ip.ipType.isNotBlank()) {
                            val isDatacenter = ip.ipType.equals("datacenter", ignoreCase = true)
                            QzyriumBadge(
                                text = if (isDatacenter) {
                                    tr("Дата-центр", "Datacenter")
                                } else {
                                    tr("Резидентский", "Residential")
                                },
                                color = if (isDatacenter) c.warning else c.success,
                                fontSize = 11.sp,
                            )
                        }
                    }
                }
            }
        }
        if (slice.running) {
            Text(
                text = tr("Проверяем доступность сервисов…", "Checking streaming & AI services…"),
                color = c.mutedForeground,
                fontSize = 15.sp,
            )
        } else if (slice.ip == null && slice.results.isEmpty()) {
            Text(
                text = tr(
                    "Не удалось выполнить проверку. Убедитесь, что VPN подключён, и нажмите «Повторить».",
                    "Check failed or returned no results. Ensure VPN is connected and tap Recheck.",
                ),
                color = c.destructive,
                fontSize = 14.sp,
            )
        } else {
            for (res in slice.results) {
                val regionFlag = countryCodeToFlag(res.region)
                val regionLabel = when {
                    regionFlag.isNotEmpty() && res.region.isNotBlank() -> "$regionFlag ${res.region}"
                    res.region.isNotBlank() -> res.region
                    else -> ""
                }
                val badgeColor = when (res.statusKind) {
                    "available" -> c.primary
                    "restricted", "challenged", "unknown" -> c.warning
                    else -> c.destructive
                }
                val badgeText = when (res.statusKind) {
                    "available" -> tr("Доступно", "Available")
                    "restricted" -> tr("Ограничено", "Restricted")
                    "challenged" -> tr("Капча", "CAPTCHA")
                    "rejected" -> tr("Отклонено", "Rejected")
                    "unknown" -> tr("Неизвестно", "Unknown")
                    "unreachable" -> tr("Недоступно", "Unreachable")
                    else -> tr("Заблокировано", "Blocked")
                }
                val localizedDetail = localizeServiceCheckDetail(res.statusText, isRu)
                Row(
                    modifier = Modifier
                        .tvFocusableListRow(
                            focusableWhenReadOnly = isTv,
                            cornerRadius = 8.dp,
                            baseColor = tonalWellBg(c),
                            surfaceColor = c.popover,
                            focusedBorderWidth = 1.5.dp,
                        )
                        .padding(horizontal = 10.dp, vertical = 8.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column(
                        modifier = Modifier.weight(1f),
                        verticalArrangement = Arrangement.spacedBy(1.dp),
                    ) {
                        Text(
                            text = res.name,
                            fontSize = 14.sp,
                            fontWeight = FontWeight.Medium,
                            color = c.foreground,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        if (localizedDetail.isNotEmpty() && !localizedDetail.equals(badgeText, ignoreCase = true)) {
                            Text(
                                text = localizedDetail,
                                fontSize = 11.sp,
                                fontFamily = FontFamily.Monospace,
                                color = c.mutedForeground,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                    }
                    if (regionLabel.isNotEmpty()) {
                        Text(
                            text = regionLabel,
                            fontSize = 13.sp,
                            color = c.foreground,
                            maxLines = 1,
                            softWrap = false,
                        )
                    }
                    Text(
                        text = "${res.latencyMs} $msUnit",
                        fontSize = 12.sp,
                        fontFamily = FontFamily.Monospace,
                        color = c.mutedForeground,
                        maxLines = 1,
                        softWrap = false,
                    )
                    QzyriumBadge(
                        text = badgeText,
                        color = badgeColor,
                    )
                }
            }
        }
    }
}

@Composable
internal fun ProvidersModal(
    slice: ProvidersModalSlice,
    onReload: () -> Unit,
    onRefreshProxyProvider: (String) -> Unit,
    onRefreshRuleProvider: (String) -> Unit,
    onDismiss: () -> Unit,
) {
    val c = LocalQzyriumColors.current
    val isTv = LocalDeviceClass.current == UiDeviceClass.TV
    var tabIdx by remember { mutableIntStateOf(0) } // 0 = Proxy Providers, 1 = Rule Providers

    QzyriumModalDialog(
        title = tr("Провайдеры", "Providers"),
        onDismiss = onDismiss,
        primaryActionLabel = if (slice.loading) tr("Загрузка…", "Loading…") else tr("Обновить список", "Reload"),
        onPrimaryAction = { if (!slice.loading) onReload() },
        maxWidth = 540.dp,
    ) {
        QzyriumSegmentedControl(
            options = listOf(
                "${tr("Прокси", "Proxies")} (${slice.proxyProviders.size})",
                "${tr("Правила", "Rules")} (${slice.ruleProviders.size})",
            ),
            selectedIndex = tabIdx,
            onSelect = { tabIdx = it },
        )

        if (slice.loading && slice.proxyProviders.isEmpty() && slice.ruleProviders.isEmpty()) {
            Text(
                text = tr("Загрузка провайдеров…", "Loading providers…"),
                fontSize = 14.sp,
                color = c.mutedForeground,
            )
        } else if (tabIdx == 0) {
            if (slice.proxyProviders.isEmpty()) {
                Text(
                    text = tr("Нет провайдеров прокси в активном профиле.", "No proxy providers in active profile."),
                    fontSize = 14.sp,
                    color = c.mutedForeground,
                )
            } else {
                for (provider in slice.proxyProviders) {
                    val updating = provider.name in slice.updatingProxyProviders
                    val canRefresh = !provider.vehicleType.equals("Inline", ignoreCase = true)
                    val updatedLabel = formatIsoTimestamp(provider.updatedAt)
                        .ifEmpty { tr("Не обновлялось", "Never updated") }
                    val countLabel = trCount(provider.proxyCount, "узел", "узла", "узлов", "node", "nodes")
                    ProviderItemRow(
                        name = provider.name,
                        vehicleType = provider.vehicleType,
                        extraBadge = null,
                        subtitle = "$countLabel · $updatedLabel",
                        canRefresh = canRefresh,
                        updating = updating,
                        isTv = isTv,
                        onRefresh = { onRefreshProxyProvider(provider.name) },
                    )
                }
            }
        } else {
            if (slice.ruleProviders.isEmpty()) {
                Text(
                    text = tr("Нет провайдеров правил в активном профиле.", "No rule providers in active profile."),
                    fontSize = 14.sp,
                    color = c.mutedForeground,
                )
            } else {
                for (provider in slice.ruleProviders) {
                    val updating = provider.name in slice.updatingRuleProviders
                    val canRefresh = !provider.vehicleType.equals("Inline", ignoreCase = true)
                    val updatedLabel = formatIsoTimestamp(provider.updatedAt)
                        .ifEmpty { tr("Не обновлялось", "Never updated") }
                    val countLabel = trCount(provider.ruleCount, "правило", "правила", "правил", "rule", "rules")
                    ProviderItemRow(
                        name = provider.name,
                        vehicleType = provider.vehicleType,
                        extraBadge = provider.behavior.takeIf { it.isNotBlank() },
                        subtitle = "$countLabel · $updatedLabel",
                        canRefresh = canRefresh,
                        updating = updating,
                        isTv = isTv,
                        onRefresh = { onRefreshRuleProvider(provider.name) },
                    )
                }
            }
        }
    }
}

@Composable
private fun ProviderItemRow(
    name: String,
    vehicleType: String,
    extraBadge: String?,
    subtitle: String,
    canRefresh: Boolean,
    updating: Boolean,
    isTv: Boolean,
    onRefresh: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val c = LocalQzyriumColors.current
    Row(
        modifier = modifier
            .fillMaxWidth()
            .then(
                if (!canRefresh) {
                    Modifier.tvFocusableListRow(
                        focusableWhenReadOnly = isTv,
                        cornerRadius = 10.dp,
                        baseColor = tonalWellBg(c),
                        surfaceColor = c.popover,
                        focusedBorderWidth = 1.5.dp,
                    )
                } else {
                    Modifier
                        .clip(RoundedCornerShape(10.dp))
                        .background(tonalWellBg(c))
                },
            )
            .padding(horizontal = 10.dp, vertical = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(
            modifier = Modifier.weight(1f),
            verticalArrangement = Arrangement.spacedBy(3.dp),
        ) {
            Row(
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = name,
                    fontSize = 14.sp,
                    fontWeight = FontWeight.SemiBold,
                    color = c.foreground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f, fill = false),
                )
                QzyriumBadge(
                    text = vehicleType,
                    color = c.mutedForeground,
                    backgroundColor = tonalControlBg(c),
                    fontSize = 11.sp,
                )
                if (!extraBadge.isNullOrBlank()) {
                    QzyriumBadge(
                        text = extraBadge,
                        color = c.primary,
                        backgroundColor = c.primarySoft,
                        fontSize = 11.sp,
                    )
                }
            }
            Text(
                text = subtitle,
                fontSize = 12.sp,
                fontFamily = FontFamily.Monospace,
                color = c.mutedForeground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        if (canRefresh) {
            QzyriumFocusableChip(
                label = if (updating) tr("Обновление…", "Updating…") else tr("Обновить", "Refresh"),
                icon = Icons.Rounded.Refresh,
                active = updating,
                loading = updating,
                onClick = { onRefresh() },
            )
        }
    }
}
