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
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.ContentCopy
import androidx.compose.material.icons.rounded.DeleteSweep
import androidx.compose.material.icons.rounded.Hub
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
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
import com.qzyrium.vpn.data.ConnectionEntry
import com.qzyrium.vpn.data.ProxyGroup
import com.qzyrium.vpn.data.RoutingMode
import com.qzyrium.vpn.data.VpnConnectionState
import com.qzyrium.vpn.data.formatBytes
import com.qzyrium.vpn.data.formatIsoTimestamp
import com.qzyrium.vpn.data.primaryProxyTarget
import com.qzyrium.vpn.ui.QzyriumUiState
import com.qzyrium.vpn.ui.components.QzyriumBadge
import com.qzyrium.vpn.ui.components.QzyriumEmptyState
import com.qzyrium.vpn.ui.components.QzyriumFocusableChip
import com.qzyrium.vpn.ui.components.QzyriumIconButton
import com.qzyrium.vpn.ui.components.QzyriumModalDialog
import com.qzyrium.vpn.ui.components.QzyriumSearchBar
import com.qzyrium.vpn.ui.components.QzyriumSegmentedControl
import com.qzyrium.vpn.ui.components.SectionTitle
import com.qzyrium.vpn.ui.components.tvFocusableListRow
import com.qzyrium.vpn.ui.theme.LocalDeviceClass
import com.qzyrium.vpn.ui.theme.LocalIsRussian
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.UiDeviceClass
import com.qzyrium.vpn.ui.theme.cardBorderColor
import com.qzyrium.vpn.ui.theme.dividerColor
import com.qzyrium.vpn.ui.theme.tonalControlBg
import com.qzyrium.vpn.ui.theme.tonalWellBg
import com.qzyrium.vpn.ui.theme.tr

private val ConnectionsListShape = RoundedCornerShape(14.dp)

private fun filterConnections(
    connections: List<ConnectionEntry>,
    query: String,
    protoFilter: String,
): List<ConnectionEntry> {
    val q = query.trim().lowercase()
    val seenIds = HashSet<String>(connections.size)
    return connections.filter { conn ->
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
    onNotifyCopied: (String) -> Unit = {},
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
        onNotifyCopied = onNotifyCopied,
    )
}

@Composable
private fun ConnectionsScreenContent(
    slice: ConnectionsUiSlice,
    onRefresh: () -> Unit,
    onCloseConnection: (String) -> Unit,
    onCloseAll: () -> Unit,
    onAddQuickRule: (action: String, ruleType: String, payload: String, target: String) -> Boolean,
    onNotifyCopied: (String) -> Unit,
) {
    val c = LocalQzyriumColors.current
    val isRu = LocalIsRussian.current
    val deviceClass = LocalDeviceClass.current
    val isTv = deviceClass == UiDeviceClass.TV
    val isPhone = deviceClass == UiDeviceClass.PHONE
    var query by remember { mutableStateOf("") }
    var protoIdx by remember { mutableIntStateOf(0) } // 0 = all, 1 = tcp, 2 = udp
    var detailsConn by remember { mutableStateOf<ConnectionEntry?>(null) }
    var quickRuleConn by remember { mutableStateOf<ConnectionEntry?>(null) }
    var quickRuleAction by remember { mutableStateOf(RuleActionChoice.DIRECT) }
    var showConfirmCloseAll by remember { mutableStateOf(false) }

    val primaryProxyTarget = remember(slice.proxyGroups, slice.routingMode) {
        slice.proxyGroups.primaryProxyTarget(slice.routingMode)
    }

    val protoFilter = when (protoIdx) {
        1 -> "tcp"
        2 -> "udp"
        else -> "all"
    }

    val filtered by produceState(initialValue = emptyList<ConnectionEntry>(), slice.connections, query, protoFilter) {
        val list = slice.connections
        value = if (list.size <= 64) {
            filterConnections(list, query, protoFilter)
        } else {
            withContext(Dispatchers.Default) {
                filterConnections(list, query, protoFilter)
            }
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
                    text = "${filtered.size} · ↓ ${formatBytes(slice.connectionsDownloadTotal, isRu = isRu)}  ↑ ${formatBytes(slice.connectionsUploadTotal, isRu = isRu)}",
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
                    subtitle = "${filtered.size} · ↓ ${formatBytes(slice.connectionsDownloadTotal, isRu = isRu)}  ↑ ${formatBytes(slice.connectionsUploadTotal, isRu = isRu)}",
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
                    .background(c.card)
                    .border(1.dp, cardBorderColor(c), ConnectionsListShape),
                contentPadding = PaddingValues(vertical = 4.dp),
            ) {
                itemsIndexed(
                    items = filtered,
                    key = { _, conn -> conn.id },
                    contentType = { _, _ -> "connection-row" },
                ) { idx, conn ->
                    val endpoint = if (conn.destinationPort.isNotBlank()) "${conn.host}:${conn.destinationPort}" else conn.host
                    val chainText = remember(conn.chains) {
                        conn.chains.reversed().joinToString(" → ")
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
                                    onClick = { detailsConn = conn },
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
                            Spacer(Modifier.height(3.dp))
                            Row(
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(6.dp),
                            ) {
                                QzyriumBadge(
                                    text = conn.network.uppercase(),
                                    color = c.mutedForeground,
                                    backgroundColor = tonalControlBg(c),
                                    cornerRadius = 6.dp,
                                    fontSize = 11.sp,
                                    horizontalPadding = 6.dp,
                                    verticalPadding = 1.dp,
                                )
                                Text(
                                    text = chainText,
                                    fontSize = 13.sp,
                                    color = c.primary,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                    modifier = Modifier.weight(1f, fill = false),
                                )
                            }
                            Spacer(Modifier.height(2.dp))
                            Text(
                                text = "${conn.rule} · ↓ ${formatBytes(conn.download, isRu = isRu)} ↑ ${formatBytes(conn.upload, isRu = isRu)}",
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
                    if (idx < filtered.lastIndex) {
                        HorizontalDivider(
                            thickness = 0.5.dp,
                            color = dividerColor(c),
                            modifier = Modifier.padding(horizontal = 12.dp),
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

    val activeDetailsConn = detailsConn?.let { selected ->
        slice.connections.firstOrNull { it.id == selected.id } ?: selected
    }
    activeDetailsConn?.let { conn ->
        ConnectionDetailsDialog(
            conn = conn,
            onCopyHost = { copied -> onNotifyCopied(copied) },
            onCreateRule = {
                detailsConn = null
                quickRuleAction = RuleActionChoice.DIRECT
                quickRuleConn = conn
            },
            onCloseConnection = {
                onCloseConnection(conn.id)
                detailsConn = null
            },
            onDismiss = { detailsConn = null },
        )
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

@Composable
private fun ConnectionDetailsDialog(
    conn: ConnectionEntry,
    onCopyHost: (String) -> Unit,
    onCreateRule: () -> Unit,
    onCloseConnection: () -> Unit,
    onDismiss: () -> Unit,
) {
    val c = LocalQzyriumColors.current
    val isTv = LocalDeviceClass.current == UiDeviceClass.TV
    val clipboard = LocalClipboardManager.current

    val destEndpoint = remember(conn.destinationIp, conn.destinationPort) {
        when {
            conn.destinationIp.isNotBlank() && conn.destinationPort.isNotBlank() ->
                "${conn.destinationIp}:${conn.destinationPort}"
            conn.destinationIp.isNotBlank() -> conn.destinationIp
            conn.destinationPort.isNotBlank() -> ":${conn.destinationPort}"
            else -> ""
        }
    }
    val hostTarget = remember(conn.host, conn.destinationIp) {
        conn.host.ifBlank { conn.destinationIp }
    }
    val hostEndpoint = remember(hostTarget, conn.destinationPort) {
        if (conn.destinationPort.isNotBlank() && hostTarget.isNotBlank()) {
            "$hostTarget:${conn.destinationPort}"
        } else {
            hostTarget
        }
    }
    val sourceEndpoint = remember(conn.sourceIp, conn.sourcePort) {
        when {
            conn.sourceIp.isNotBlank() && conn.sourcePort.isNotBlank() ->
                "${conn.sourceIp}:${conn.sourcePort}"
            conn.sourceIp.isNotBlank() -> conn.sourceIp
            else -> ""
        }
    }
    val networkLabel = remember(conn.network, conn.connType) {
        val proto = conn.network.uppercase()
        if (conn.connType.isNotBlank()) "$proto · ${conn.connType}" else proto
    }
    val chainText = remember(conn.chains) {
        conn.chains.reversed().joinToString(" → ")
    }
    val ruleDisplay = remember(conn.rule, conn.ruleName, conn.rulePayload) {
        when {
            conn.ruleName.isNotBlank() && conn.rulePayload.isNotBlank() -> "${conn.ruleName} (${conn.rulePayload})"
            conn.rule.isNotBlank() -> conn.rule
            else -> conn.ruleName
        }
    }
    val startLabel = remember(conn.startTime) { formatIsoTimestamp(conn.startTime) }
    val copiedMsg = tr("Скопировано: $hostTarget", "Copied: $hostTarget")
    val isRu = LocalIsRussian.current

    QzyriumModalDialog(
        title = tr("Детали соединения", "Connection Details"),
        onDismiss = onDismiss,
        maxWidth = 520.dp,
    ) {
        if (hostEndpoint.isNotBlank()) {
            ConnectionDetailRow(
                label = tr("Хост", "Host"),
                value = hostEndpoint,
                isTv = isTv,
                copyable = hostTarget.isNotBlank(),
                onClick = if (hostTarget.isNotBlank()) {
                    {
                        clipboard.setText(AnnotatedString(hostTarget))
                        onCopyHost(copiedMsg)
                    }
                } else {
                    null
                },
            )
        }
        if (destEndpoint.isNotBlank() && destEndpoint != hostEndpoint) {
            val destCopyMsg = tr("Скопировано: ${conn.destinationIp}", "Copied: ${conn.destinationIp}")
            ConnectionDetailRow(
                label = tr("IP назначения", "Destination IP"),
                value = destEndpoint,
                isTv = isTv,
                copyable = conn.destinationIp.isNotBlank(),
                onClick = if (conn.destinationIp.isNotBlank()) {
                    {
                        clipboard.setText(AnnotatedString(conn.destinationIp))
                        onCopyHost(destCopyMsg)
                    }
                } else {
                    null
                },
            )
        }
        if (sourceEndpoint.isNotBlank()) {
            ConnectionDetailRow(
                label = tr("Источник", "Source"),
                value = sourceEndpoint,
                isTv = isTv,
            )
        }
        ConnectionDetailRow(
            label = tr("Сеть / Тип", "Network / Type"),
            value = networkLabel,
            isTv = isTv,
        )
        if (conn.process.isNotBlank()) {
            ConnectionDetailRow(
                label = tr("Процесс", "Process"),
                value = conn.process,
                isTv = isTv,
            )
        }
        if (chainText.isNotBlank()) {
            ConnectionDetailRow(
                label = tr("Цепочка", "Chain"),
                value = chainText,
                isTv = isTv,
                accentValue = true,
            )
        }
        if (ruleDisplay.isNotBlank()) {
            ConnectionDetailRow(
                label = tr("Правило", "Rule"),
                value = ruleDisplay,
                isTv = isTv,
            )
        }
        ConnectionDetailRow(
            label = tr("Трафик", "Traffic"),
            value = "↓ ${formatBytes(conn.download, isRu = isRu)}   ↑ ${formatBytes(conn.upload, isRu = isRu)}",
            isTv = isTv,
        )
        if (startLabel.isNotBlank()) {
            ConnectionDetailRow(
                label = tr("Начало", "Started"),
                value = startLabel,
                isTv = isTv,
            )
        }

        Column(
            modifier = Modifier.fillMaxWidth().padding(top = 4.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            QzyriumFocusableChip(
                label = tr("Создать правило", "Create Rule"),
                icon = Icons.Rounded.Add,
                active = true,
                onClick = onCreateRule,
                modifier = Modifier.fillMaxWidth(),
            )
            QzyriumFocusableChip(
                label = tr("Закрыть соединение", "Close Connection"),
                icon = Icons.Rounded.Close,
                active = false,
                accentColor = c.destructive,
                onClick = onCloseConnection,
                modifier = Modifier.fillMaxWidth(),
            )
        }
    }
}

@Composable
private fun ConnectionDetailRow(
    label: String,
    value: String,
    isTv: Boolean,
    modifier: Modifier = Modifier,
    accentValue: Boolean = false,
    copyable: Boolean = false,
    onClick: (() -> Unit)? = null,
) {
    val c = LocalQzyriumColors.current
    Row(
        modifier = modifier
            .fillMaxWidth()
            .tvFocusableListRow(
                onClick = onClick,
                focusableWhenReadOnly = isTv,
                cornerRadius = 10.dp,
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
            verticalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            Text(
                text = label,
                fontSize = 12.sp,
                color = c.mutedForeground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                text = value,
                fontSize = 14.sp,
                fontFamily = FontFamily.Monospace,
                fontWeight = if (accentValue) FontWeight.SemiBold else FontWeight.Medium,
                color = if (accentValue) c.primary else c.foreground,
                maxLines = 3,
                overflow = TextOverflow.Ellipsis,
            )
        }
        if (copyable && onClick != null) {
            Icon(
                imageVector = Icons.Rounded.ContentCopy,
                contentDescription = tr("Скопировать", "Copy"),
                tint = c.mutedForeground,
                modifier = Modifier.size(16.dp),
            )
        }
    }
}
