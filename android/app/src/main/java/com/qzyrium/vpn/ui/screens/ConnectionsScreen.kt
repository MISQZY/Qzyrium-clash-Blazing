package com.qzyrium.vpn.ui.screens

import androidx.compose.foundation.background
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
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.DeleteSweep
import androidx.compose.material.icons.rounded.Hub
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.qzyrium.vpn.data.ConnectionEntry
import com.qzyrium.vpn.data.ProxyGroup
import com.qzyrium.vpn.data.RoutingMode
import com.qzyrium.vpn.data.VpnConnectionState
import com.qzyrium.vpn.data.formatBytes
import com.qzyrium.vpn.ui.QzyriumUiState
import com.qzyrium.vpn.ui.components.QzyriumEmptyState
import com.qzyrium.vpn.ui.components.QzyriumIconButton
import com.qzyrium.vpn.ui.components.QzyriumModalDialog
import com.qzyrium.vpn.ui.components.QzyriumSearchBar
import com.qzyrium.vpn.ui.components.QzyriumSegmentedControl
import com.qzyrium.vpn.ui.components.SectionTitle
import com.qzyrium.vpn.ui.components.tvFocusableListRow
import com.qzyrium.vpn.ui.theme.LocalDeviceClass
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.UiDeviceClass
import com.qzyrium.vpn.ui.theme.tr

private val ConnectionsListShape = RoundedCornerShape(14.dp)

@Immutable
private data class ConnectionsUiSlice(
    val isConnected: Boolean,
    val connections: List<ConnectionEntry>,
    val connectionsDownloadTotal: Long,
    val connectionsUploadTotal: Long,
    val proxyGroups: List<ProxyGroup>,
    val routingMode: RoutingMode,
)

@Composable
fun ConnectionsScreen(
    state: QzyriumUiState,
    onRefresh: () -> Unit,
    onCloseConnection: (String) -> Unit,
    onCloseAll: () -> Unit,
    onAddQuickRule: (action: String, ruleType: String, payload: String, target: String) -> Boolean,
) {
    // Isolate ConnectionsScreenContent from unrelated 1-second VPN traffic/log ticks in QzyriumUiState.
    val isConnected = state.vpn.state == VpnConnectionState.CONNECTED
    val slice = remember(
        isConnected,
        state.connections,
        state.connectionsDownloadTotal,
        state.connectionsUploadTotal,
        state.proxyGroups,
        state.settings.mode,
    ) {
        ConnectionsUiSlice(
            isConnected = isConnected,
            connections = state.connections,
            connectionsDownloadTotal = state.connectionsDownloadTotal,
            connectionsUploadTotal = state.connectionsUploadTotal,
            proxyGroups = state.proxyGroups,
            routingMode = state.settings.mode,
        )
    }

    ConnectionsScreenContent(
        slice = slice,
        onRefresh = onRefresh,
        onCloseConnection = onCloseConnection,
        onCloseAll = onCloseAll,
        onAddQuickRule = onAddQuickRule,
    )
}

@Composable
private fun ConnectionsScreenContent(
    slice: ConnectionsUiSlice,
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
    var quickRuleAction by remember { mutableStateOf(RuleActionChoice.DIRECT) }
    var showConfirmCloseAll by remember { mutableStateOf(false) }

    val primaryProxyTarget = remember(slice.proxyGroups) {
        slice.proxyGroups.firstOrNull { g ->
            !g.hidden && g.name != "DIRECT" && g.name != "REJECT" && g.name != "GLOBAL"
        }?.name ?: "PROXY"
    }

    val protoFilter = when (protoIdx) {
        1 -> "tcp"
        2 -> "udp"
        else -> "all"
    }

    val filtered = remember(slice.connections, query, protoFilter) {
        val q = query.trim().lowercase()
        val seenIds = HashSet<String>(slice.connections.size)
        slice.connections.filter { conn ->
            val idOk = seenIds.add(conn.id)
            val protoOk = protoFilter == "all" || conn.network.equals(protoFilter, ignoreCase = true)
            val textOk = q.isEmpty() ||
                conn.host.lowercase().contains(q) ||
                conn.destinationIp.lowercase().contains(q) ||
                conn.rule.lowercase().contains(q) ||
                conn.chains.any { it.lowercase().contains(q) }
            idOk && protoOk && textOk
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
                    text = "${filtered.size} · ↓ ${formatBytes(slice.connectionsDownloadTotal)}  ↑ ${formatBytes(slice.connectionsUploadTotal)}",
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
                    subtitle = "${filtered.size} · ↓ ${formatBytes(slice.connectionsDownloadTotal)}  ↑ ${formatBytes(slice.connectionsUploadTotal)}",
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
                    tint = if (slice.connections.isNotEmpty()) c.destructive else c.mutedForeground.copy(alpha = 0.4f),
                    enabled = isTv || slice.connections.isNotEmpty(),
                    onClick = { if (slice.connections.isNotEmpty()) showConfirmCloseAll = true },
                )
            }
        }

        if (!isTv && slice.connections.isNotEmpty()) {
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
            val hasUnfiltered = slice.connections.isNotEmpty()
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
                    .clip(ConnectionsListShape)
                    .background(c.card),
                contentPadding = PaddingValues(vertical = 6.dp),
                verticalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                items(
                    items = filtered,
                    key = { conn -> conn.id },
                    contentType = { "connection-row" },
                ) { conn ->
                    val endpoint = if (conn.destinationPort.isNotBlank()) "${conn.host}:${conn.destinationPort}" else conn.host
                    val chainText = remember(conn.chains, conn.network) {
                        "${conn.network.uppercase()} · ${conn.chains.reversed().joinToString(" → ")}"
                    }
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(start = 6.dp, end = 6.dp, top = 2.dp, bottom = 2.dp),
                        horizontalArrangement = Arrangement.spacedBy(4.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Column(
                            modifier = Modifier
                                .weight(1f)
                                .tvFocusableListRow(
                                    onClick = {
                                        quickRuleAction = RuleActionChoice.DIRECT
                                        quickRuleConn = conn
                                    },
                                    cornerRadius = 10.dp,
                                )
                                .padding(horizontal = 10.dp, vertical = 9.dp),
                        ) {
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
                    "Все текущие активные сессии (${slice.connections.size}) будут разорваны.",
                    "All ${slice.connections.size} active connections will be terminated.",
                ),
                fontSize = 15.sp,
                color = c.mutedForeground,
            )
        }
    }

    quickRuleConn?.let { conn ->
        var quickRuleError by remember(conn.id) { mutableStateOf<String?>(null) }
        val (ruleType, payloadVal) = remember(conn.host, conn.destinationIp) {
            val trimmedHost = conn.host.trim()
            val candidate = if (trimmedHost.isNotBlank() && trimmedHost != conn.destinationIp) {
                trimmedHost
            } else {
                conn.destinationIp.ifBlank { trimmedHost }
            }
            classifyHostToRule(candidate, fallbackIp = conn.destinationIp, stripWww = false)
        }
        val target = quickRuleAction.resolveTarget(primaryProxyTarget)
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
            RuleActionPicker(
                selected = quickRuleAction,
                onSelect = { quickRuleAction = it },
            )
        }
    }
}
