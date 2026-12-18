package com.qzyrium.vpn.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.DeleteSweep
import androidx.compose.material.icons.rounded.Hub
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.qzyrium.vpn.data.ConnectionEntry
import com.qzyrium.vpn.data.formatBytes
import com.qzyrium.vpn.ui.QzyriumUiState
import com.qzyrium.vpn.ui.components.QzyriumEmptyState
import com.qzyrium.vpn.ui.components.QzyriumIconButton
import com.qzyrium.vpn.ui.components.QzyriumModalDialog
import com.qzyrium.vpn.ui.components.QzyriumSearchBar
import com.qzyrium.vpn.ui.components.QzyriumSectionLabel
import com.qzyrium.vpn.ui.components.QzyriumSegmentedControl
import com.qzyrium.vpn.ui.components.SectionTitle
import com.qzyrium.vpn.ui.components.dpadClickable
import com.qzyrium.vpn.ui.theme.LocalDeviceClass
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.UiDeviceClass
import com.qzyrium.vpn.ui.theme.mixColor
import com.qzyrium.vpn.ui.theme.tr

@Composable
fun ConnectionsScreen(
    state: QzyriumUiState,
    onRefresh: () -> Unit,
    onCloseConnection: (String) -> Unit,
    onCloseAll: () -> Unit,
    onAddQuickRule: (action: String, ruleType: String, payload: String, target: String) -> Boolean,
) {
    val c = LocalQzyriumColors.current
    val deviceClass = LocalDeviceClass.current
    val isTv = deviceClass == UiDeviceClass.TV
    val isPhone = deviceClass == UiDeviceClass.PHONE
    var query by remember { mutableStateOf("") }
    var protoIdx by remember { mutableIntStateOf(0) } // 0 = all, 1 = tcp, 2 = udp
    var quickRuleConn by remember { mutableStateOf<ConnectionEntry?>(null) }
    var quickRuleActionIdx by remember { mutableIntStateOf(1) } // 0 = VPN, 1 = Direct, 2 = Block
    var showConfirmCloseAll by remember { mutableStateOf(false) }

    val primaryProxyTarget = remember(state.proxyGroups) {
        state.proxyGroups.firstOrNull { g ->
            !g.hidden && g.name != "GLOBAL" && g.name != "DIRECT" && g.name != "REJECT"
        }?.name ?: "PROXY"
    }

    val protoFilter = when (protoIdx) {
        1 -> "tcp"
        2 -> "udp"
        else -> "all"
    }

    val filtered = remember(state.connections, query, protoFilter) {
        val q = query.trim().lowercase()
        state.connections.filter { conn ->
            val protoOk = protoFilter == "all" || conn.network.equals(protoFilter, ignoreCase = true)
            val textOk = q.isEmpty() ||
                conn.host.lowercase().contains(q) ||
                conn.destinationIp.lowercase().contains(q) ||
                conn.rule.lowercase().contains(q) ||
                conn.chains.any { it.lowercase().contains(q) }
            protoOk && textOk
        }
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(horizontal = if (isTv) 28.dp else 16.dp, vertical = 14.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (isPhone) {
                Text(
                    text = "${filtered.size} · ↓ ${formatBytes(state.connectionsDownloadTotal)}  ↑ ${formatBytes(state.connectionsUploadTotal)}",
                    fontSize = 14.sp,
                    fontFamily = FontFamily.Monospace,
                    color = c.mutedForeground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f).padding(end = 8.dp),
                )
            } else {
                SectionTitle(
                    title = tr("Подключения", "Connections"),
                    subtitle = "${filtered.size} · ↓ ${formatBytes(state.connectionsDownloadTotal)}  ↑ ${formatBytes(state.connectionsUploadTotal)}",
                    modifier = Modifier.weight(1f).padding(end = 8.dp),
                )
            }
            Row(verticalAlignment = Alignment.CenterVertically) {
                QzyriumIconButton(
                    icon = Icons.Rounded.Refresh,
                    contentDescription = tr("Обновить", "Refresh"),
                    onClick = onRefresh,
                )
                QzyriumIconButton(
                    icon = Icons.Rounded.DeleteSweep,
                    contentDescription = tr("Закрыть все", "Close All"),
                    tint = if (state.connections.isNotEmpty()) c.destructive else c.mutedForeground.copy(alpha = 0.4f),
                    enabled = isTv || state.connections.isNotEmpty(),
                    onClick = { if (state.connections.isNotEmpty()) showConfirmCloseAll = true },
                )
            }
        }

        if (!isTv && state.connections.isNotEmpty()) {
            QzyriumSearchBar(
                value = query,
                onValueChange = { query = it },
                placeholder = tr("Поиск по хосту, IP, правилу…", "Search host, IP, rule…"),
            )
        }

        val allLabel = tr("Все", "All")
        val protoOptions = remember(allLabel) { listOf(allLabel, "TCP", "UDP") }
        QzyriumSegmentedControl(
            options = protoOptions,
            selectedIndex = protoIdx,
            onSelect = { protoIdx = it },
        )

        if (filtered.isEmpty()) {
            val hasUnfiltered = state.connections.isNotEmpty()
            QzyriumEmptyState(
                icon = Icons.Rounded.Hub,
                title = if (hasUnfiltered) {
                    tr("Совпадений не найдено", "No matches")
                } else {
                    tr("Нет активных соединений", "No active connections")
                },
                subtitle = if (hasUnfiltered) {
                    tr("Попробуйте изменить фильтр или поисковый запрос.", "Try adjusting your filter or search query.")
                } else {
                    tr(
                        "Подключите VPN, чтобы видеть активные сессии в реальном времени.",
                        "Connect VPN to inspect live traffic sessions.",
                    )
                },
            )
        } else {
            LazyColumn(
                modifier = Modifier
                    .fillMaxSize()
                    .clip(RoundedCornerShape(14.dp))
                    .background(c.card),
                contentPadding = PaddingValues(vertical = 6.dp),
                verticalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                itemsIndexed(filtered, key = { idx, conn -> "${conn.id}:$idx" }) { _, conn ->
                    var focused by remember { mutableStateOf(false) }
                    val endpoint = if (conn.destinationPort.isNotBlank()) "${conn.host}:${conn.destinationPort}" else conn.host
                    val chainText = remember(conn.chains, conn.network) {
                        "${conn.network.uppercase()} · ${conn.chains.reversed().joinToString(" → ")}"
                    }
                    val rowShape = RoundedCornerShape(10.dp)
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(rowShape)
                            .background(if (focused) mixColor(c.primary, 0.14f, c.card) else Color.Transparent)
                            .then(
                                if (focused) Modifier.border(1.8.dp, c.primary, rowShape) else Modifier,
                            )
                            .dpadClickable(
                                onFocusChange = { focused = it },
                                onClick = {
                                    quickRuleActionIdx = 1
                                    quickRuleConn = conn
                                },
                            )
                            .padding(start = 14.dp, end = 6.dp, top = 11.dp, bottom = 11.dp),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Column(modifier = Modifier.weight(1f).padding(end = 8.dp)) {
                            Text(
                                text = endpoint,
                                fontFamily = FontFamily.Monospace,
                                fontSize = 15.sp,
                                fontWeight = FontWeight.Medium,
                                color = c.foreground,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Spacer(Modifier.height(2.dp))
                            Text(
                                text = chainText,
                                fontSize = 13.sp,
                                color = c.primary,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Text(
                                text = "${conn.rule} · ↓ ${formatBytes(conn.download)} ↑ ${formatBytes(conn.upload)}",
                                fontSize = 13.sp,
                                color = c.mutedForeground,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                        QzyriumIconButton(
                            icon = Icons.Rounded.Close,
                            contentDescription = tr("Закрыть", "Close"),
                            tint = c.destructive,
                            onClick = { onCloseConnection(conn.id) },
                            size = 40.dp,
                            iconSize = 16.dp,
                        )
                    }
                }
            }
        }
    }

    if (showConfirmCloseAll) {
        QzyriumModalDialog(
            title = tr("Закрыть все соединения?", "Close all connections?"),
            onDismiss = { showConfirmCloseAll = false },
            primaryActionLabel = tr("Закрыть все", "Close All"),
            onPrimaryAction = {
                onCloseAll()
                showConfirmCloseAll = false
            },
        ) {
            Text(
                text = tr(
                    "Все текущие активные сессии (${state.connections.size}) будут разорваны.",
                    "All ${state.connections.size} active connections will be terminated.",
                ),
                fontSize = 15.sp,
                color = c.mutedForeground,
            )
        }
    }

    quickRuleConn?.let { conn ->
        var quickRuleError by remember(conn.id) { mutableStateOf<String?>(null) }
        val trimmedHost = conn.host.trim()
        val hostLooksLikeIpv4 = Regex("""^(\d{1,3}\.){3}\d{1,3}$""").matches(trimmedHost)
        val hostLooksLikeIpv6 = trimmedHost.contains(':')
        val isDomain = trimmedHost.isNotBlank() &&
            trimmedHost != conn.destinationIp &&
            !hostLooksLikeIpv4 &&
            !hostLooksLikeIpv6
        val rawIp = conn.destinationIp.ifBlank { trimmedHost }.trim().removePrefix("[").substringBefore(']')
        val isIpv6 = !isDomain && rawIp.contains(':')
        val ruleType = when {
            isDomain -> "DOMAIN-SUFFIX"
            isIpv6 -> "IP-CIDR6"
            else -> "IP-CIDR"
        }
        val payloadVal = when {
            isDomain -> trimmedHost
            rawIp.isBlank() -> ""
            rawIp.contains("/") -> rawIp
            isIpv6 -> "$rawIp/128"
            else -> "$rawIp/32"
        }
        val target = when (quickRuleActionIdx) {
            0 -> primaryProxyTarget
            1 -> "DIRECT"
            else -> "REJECT"
        }
        val invalidRuleErr = tr("Не удалось добавить правило", "Failed to add routing rule")
        QzyriumModalDialog(
            title = tr("Быстрое правило", "Quick Routing Rule"),
            onDismiss = { quickRuleConn = null },
            primaryActionLabel = if (payloadVal.isNotBlank()) tr("Сохранить", "Save") else null,
            onPrimaryAction = if (payloadVal.isNotBlank()) {
                {
                    if (onAddQuickRule("prepend", ruleType, payloadVal, target)) {
                        quickRuleConn = null
                    } else {
                        quickRuleError = invalidRuleErr
                    }
                }
            } else {
                null
            },
        ) {
            Text(
                text = payloadVal,
                fontFamily = FontFamily.Monospace,
                fontSize = 16.sp,
                fontWeight = FontWeight.SemiBold,
                color = c.primary,
            )
            quickRuleError?.let { err ->
                Text(text = err, fontSize = 14.sp, color = c.destructive)
            }
            QzyriumSectionLabel(title = tr("ДЕЙСТВИЕ", "ACTION"))
            QzyriumSegmentedControl(
                options = listOf(
                    tr("Через VPN", "Via VPN"),
                    tr("Напрямую", "Direct"),
                    tr("Блок", "Block"),
                ),
                selectedIndex = quickRuleActionIdx,
                onSelect = { quickRuleActionIdx = it },
                accentSelected = true,
            )
        }
    }
}
