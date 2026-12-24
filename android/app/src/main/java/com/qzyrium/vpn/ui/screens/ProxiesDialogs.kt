package com.qzyrium.vpn.ui.screens

import androidx.annotation.StringRes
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
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.qzyrium.vpn.core.ClipboardHelper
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
import java.util.Locale
import com.qzyrium.vpn.R
import com.qzyrium.vpn.ui.theme.resStr
import com.qzyrium.vpn.ui.theme.resPlural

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

@StringRes
internal fun serviceCheckDetailResId(raw: String): Int? = when (raw.trim().lowercase(Locale.US)) {
    "originals only" -> R.string.service_detail_originals_only
    "timeout" -> R.string.service_detail_timeout
    "dns error" -> R.string.service_detail_dns_error
    "tls error" -> R.string.service_detail_tls_error
    "connection refused" -> R.string.service_detail_connection_refused
    "connection reset" -> R.string.service_detail_connection_reset
    "protocol error" -> R.string.service_detail_protocol_error
    "interrupted" -> R.string.service_detail_interrupted
    "network error" -> R.string.service_detail_network_error
    "error" -> R.string.service_detail_error
    "unreachable" -> R.string.service_detail_unreachable
    "blocked" -> R.string.service_detail_blocked
    "restricted" -> R.string.service_detail_restricted
    "available" -> R.string.service_detail_available
    "unknown" -> R.string.service_detail_unknown
    "challenged" -> R.string.service_detail_challenged
    "rejected" -> R.string.service_detail_rejected
    else -> null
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
    val msUnit = resStr(R.string.adaptive_indicators_ms)
    val isTv = LocalDeviceClass.current == UiDeviceClass.TV
    val context = LocalContext.current
    val copiedMsg = resStr(R.string.proxies_ip_copied)
    val selectedTabIdx = if (slice.activeTab.equals("default", ignoreCase = true)) 1 else 0

    QzyriumModalDialog(
        title = resStr(R.string.proxies_service_check_amp_exit_ip),
        onDismiss = onDismiss,
        primaryActionLabel = if (slice.running) resStr(R.string.proxies_checking) else resStr(R.string.proxies_recheck),
        onPrimaryAction = { if (!slice.running) onRecheck() },
    ) {
        QzyriumSegmentedControl(
            options = listOf(
                resStr(R.string.proxies_geocheck),
                resStr(R.string.proxies_default),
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
                        contentDescription = resStr(R.string.proxies_copy_ip),
                        tint = c.mutedForeground,
                        size = 32.dp,
                        iconSize = 16.dp,
                        onClick = {
                            if (ClipboardHelper.copyText(context = context, text = ip.ip, label = "IP")) {
                                onNotifyCopied(copiedMsg)
                            }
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
                                    resStr(R.string.proxies_datacenter)
                                } else {
                                    resStr(R.string.proxies_residential)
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
                text = resStr(R.string.proxies_checking_streaming_amp_ai_services),
                color = c.mutedForeground,
                fontSize = 15.sp,
            )
        } else if (slice.ip == null && slice.results.isEmpty()) {
            Text(
                text = resStr(R.string.proxies_check_failed_or_returned_no_results),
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
                    "available" -> resStr(R.string.proxies_available)
                    "restricted" -> resStr(R.string.proxies_restricted)
                    "challenged" -> resStr(R.string.proxies_captcha)
                    "rejected" -> resStr(R.string.proxies_rejected)
                    "unknown" -> resStr(R.string.proxies_unknown)
                    "unreachable" -> resStr(R.string.proxies_unreachable)
                    else -> resStr(R.string.proxies_blocked)
                }
                val localizedDetail = serviceCheckDetailResId(res.statusText)
                    ?.let { resStr(it) }
                    ?: res.statusText.trim()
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
        title = resStr(R.string.proxies_providers),
        onDismiss = onDismiss,
        primaryActionLabel = if (slice.loading) resStr(R.string.common_loading) else resStr(R.string.proxies_reload),
        onPrimaryAction = { if (!slice.loading) onReload() },
        maxWidth = 540.dp,
    ) {
        QzyriumSegmentedControl(
            options = listOf(
                "${resStr(R.string.proxies_proxies)} (${slice.proxyProviders.size})",
                "${resStr(R.string.proxies_rules)} (${slice.ruleProviders.size})",
            ),
            selectedIndex = tabIdx,
            onSelect = { tabIdx = it },
        )

        if (slice.loading && slice.proxyProviders.isEmpty() && slice.ruleProviders.isEmpty()) {
            Text(
                text = resStr(R.string.proxies_loading_providers),
                fontSize = 14.sp,
                color = c.mutedForeground,
            )
        } else if (tabIdx == 0) {
            if (slice.proxyProviders.isEmpty()) {
                Text(
                    text = resStr(R.string.proxies_no_proxy_providers_in_active_profile),
                    fontSize = 14.sp,
                    color = c.mutedForeground,
                )
            } else {
                for (provider in slice.proxyProviders) {
                    val updating = provider.name in slice.updatingProxyProviders
                    val canRefresh = !provider.vehicleType.equals("Inline", ignoreCase = true)
                    val updatedLabel = formatIsoTimestamp(provider.updatedAt)
                        .ifEmpty { resStr(R.string.proxies_never_updated) }
                    val countLabel = resPlural(R.plurals.proxies_nodes_count, provider.proxyCount, provider.proxyCount)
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
                    text = resStr(R.string.proxies_no_rule_providers_in_active_profile),
                    fontSize = 14.sp,
                    color = c.mutedForeground,
                )
            } else {
                for (provider in slice.ruleProviders) {
                    val updating = provider.name in slice.updatingRuleProviders
                    val canRefresh = !provider.vehicleType.equals("Inline", ignoreCase = true)
                    val updatedLabel = formatIsoTimestamp(provider.updatedAt)
                        .ifEmpty { resStr(R.string.proxies_never_updated) }
                    val countLabel = resPlural(R.plurals.proxies_rules_count, provider.ruleCount, provider.ruleCount)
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
                label = if (updating) resStr(R.string.common_updating) else resStr(R.string.common_refresh),
                icon = Icons.Rounded.Refresh,
                active = updating,
                loading = updating,
                onClick = { onRefresh() },
            )
        }
    }
}
