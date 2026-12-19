package com.qzyrium.vpn.ui.screens

import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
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
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.Sort
import androidx.compose.material.icons.rounded.Bolt
import androidx.compose.material.icons.rounded.CheckCircleOutline
import androidx.compose.material.icons.rounded.ChevronRight
import androidx.compose.material.icons.rounded.ContentCopy
import androidx.compose.material.icons.rounded.Dns
import androidx.compose.material.icons.rounded.ExpandMore
import androidx.compose.material.icons.rounded.Public
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Storage
import androidx.compose.material.icons.rounded.Sync
import androidx.compose.material.icons.rounded.UnfoldLess
import androidx.compose.material.icons.rounded.UnfoldMore
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.qzyrium.vpn.data.ExitIpInfo
import com.qzyrium.vpn.data.ProxyGroup
import com.qzyrium.vpn.data.ProxyNodeInfo
import com.qzyrium.vpn.data.ProxyProviderInfo
import com.qzyrium.vpn.data.RoutingMode
import com.qzyrium.vpn.data.RuleProviderInfo
import com.qzyrium.vpn.data.ServiceCheckResultItem
import com.qzyrium.vpn.data.VpnConnectionState
import com.qzyrium.vpn.data.countryCodeToFlag
import com.qzyrium.vpn.ui.QzyriumUiState
import com.qzyrium.vpn.ui.components.DelayBadge
import com.qzyrium.vpn.ui.components.ProxyIconImage
import com.qzyrium.vpn.ui.components.QzyriumBadge
import com.qzyrium.vpn.ui.components.QzyriumEmptyState
import com.qzyrium.vpn.ui.components.QzyriumFocusableChip
import com.qzyrium.vpn.ui.components.QzyriumIconButton
import com.qzyrium.vpn.ui.components.QzyriumModalDialog
import com.qzyrium.vpn.ui.components.QzyriumSearchBar
import com.qzyrium.vpn.ui.components.QzyriumSegmentedControl
import com.qzyrium.vpn.ui.components.SectionTitle
import com.qzyrium.vpn.ui.components.dpadClickable
import com.qzyrium.vpn.ui.components.dpadFocusableSurface
import com.qzyrium.vpn.ui.components.tvFocusableListRow
import com.qzyrium.vpn.ui.theme.LocalDeviceClass
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.UiDeviceClass
import com.qzyrium.vpn.ui.theme.mixColor
import com.qzyrium.vpn.ui.theme.tr
import com.qzyrium.vpn.ui.theme.trCount

private val HeaderCardShape = RoundedCornerShape(14.dp)
private val TileCardShape = RoundedCornerShape(12.dp)
private val TypeBadgeShape = RoundedCornerShape(6.dp)
private val ChevronBadgeShape = RoundedCornerShape(8.dp)
private val ServiceIpBoxShape = RoundedCornerShape(10.dp)

@Immutable
private data class ProxiesUiSlice(
    val proxyGroups: List<ProxyGroup>,
    val proxyNodes: Map<String, ProxyNodeInfo>,
    val routingMode: RoutingMode,
    val proxyPort: Int?,
    val testingGroups: Set<String>,
    val testingAllGroups: Boolean,
    val protocolsHidden: Boolean,
)

@Immutable
private data class ProvidersModalSlice(
    val loading: Boolean,
    val proxyProviders: List<ProxyProviderInfo>,
    val ruleProviders: List<RuleProviderInfo>,
    val updatingProxyProviders: Set<String>,
    val updatingRuleProviders: Set<String>,
)

@Immutable
private data class ServiceCheckSlice(
    val open: Boolean,
    val running: Boolean,
    val activeTab: String,
    val ip: ExitIpInfo?,
    val results: List<ServiceCheckResultItem>,
)

@Immutable
private data class PreparedProxyGroup(
    val group: ProxyGroup,
    val nodes: List<String>,
)

@Immutable
private data class ProxyNodeCell(
    val groupName: String,
    val nodeName: String,
    val subtitle: String,
    val delayMs: Int?,
    val iconUrl: String?,
    val selected: Boolean,
)

@Immutable
private sealed interface ProxyListItem {
    val key: String
    val contentType: Int

    @Immutable
    data class GroupHeader(
        override val key: String,
        val groupName: String,
        val groupType: String,
        val currentNode: String,
        val iconUrl: String?,
        val visibleCount: Int,
        val expanded: Boolean,
        val isTesting: Boolean,
        val topSpacing: Boolean,
    ) : ProxyListItem {
        override val contentType: Int get() = 1
    }

    @Immutable
    data class NodeRow(
        override val key: String,
        val cells: List<ProxyNodeCell>,
        val isLastRowInGroup: Boolean,
    ) : ProxyListItem {
        override val contentType: Int get() = 2
    }
}

@Composable
fun ProxiesScreen(
    state: QzyriumUiState,
    onSelectNode: (group: String, node: String) -> Unit,
    onTestGroupDelays: (groupName: String) -> Unit,
    onTestAllDelays: () -> Unit,
    onOpenServiceCheck: () -> Unit,
    onSelectServiceCheckTab: (String) -> Unit,
    onCloseServiceCheck: () -> Unit,
    onOpenProviders: () -> Unit,
    onCloseProviders: () -> Unit,
    onReloadProviders: () -> Unit,
    onRefreshProxyProvider: (String) -> Unit,
    onRefreshRuleProvider: (String) -> Unit,
    onNotifyCopied: (String) -> Unit = {},
) {
    // Isolate ProxiesListContent from 1-second VPN traffic/connection/log ticks in QzyriumUiState.
    val proxyPort = if (state.vpn.state == VpnConnectionState.CONNECTED) state.settings.mixedPort else null
    val protocolsHidden = state.activeProfile?.protocolsHidden == true
    val slice = remember(
        state.proxyGroups,
        state.proxyNodes,
        state.settings.mode,
        proxyPort,
        state.testingGroups,
        state.testingAllGroups,
        protocolsHidden,
    ) {
        ProxiesUiSlice(
            proxyGroups = state.proxyGroups,
            proxyNodes = state.proxyNodes,
            routingMode = state.settings.mode,
            proxyPort = proxyPort,
            testingGroups = state.testingGroups,
            testingAllGroups = state.testingAllGroups,
            protocolsHidden = protocolsHidden,
        )
    }

    ProxiesListContent(
        slice = slice,
        onSelectNode = onSelectNode,
        onTestGroupDelays = onTestGroupDelays,
        onTestAllDelays = onTestAllDelays,
        onOpenServiceCheck = onOpenServiceCheck,
        onOpenProviders = onOpenProviders,
    )

    if (state.providersModalOpen) {
        val providersSlice = remember(
            state.providersLoading,
            state.proxyProviders,
            state.ruleProviders,
            state.updatingProxyProviders,
            state.updatingRuleProviders,
        ) {
            ProvidersModalSlice(
                loading = state.providersLoading,
                proxyProviders = state.proxyProviders,
                ruleProviders = state.ruleProviders,
                updatingProxyProviders = state.updatingProxyProviders,
                updatingRuleProviders = state.updatingRuleProviders,
            )
        }
        ProvidersModal(
            slice = providersSlice,
            onReload = onReloadProviders,
            onRefreshProxyProvider = onRefreshProxyProvider,
            onRefreshRuleProvider = onRefreshRuleProvider,
            onDismiss = onCloseProviders,
        )
    }

    if (state.serviceCheckOpen) {
        val serviceSlice = remember(
            state.serviceCheckOpen,
            state.serviceCheckRunning,
            state.serviceCheckTab,
            state.serviceCheckIp,
            state.serviceCheckResults,
        ) {
            ServiceCheckSlice(
                open = state.serviceCheckOpen,
                running = state.serviceCheckRunning,
                activeTab = state.serviceCheckTab,
                ip = state.serviceCheckIp,
                results = state.serviceCheckResults,
            )
        }
        ServiceCheckModal(
            slice = serviceSlice,
            onSelectTab = onSelectServiceCheckTab,
            onRecheck = onOpenServiceCheck,
            onDismiss = onCloseServiceCheck,
            onNotifyCopied = onNotifyCopied,
        )
    }
}

@Composable
private fun ProxiesListContent(
    slice: ProxiesUiSlice,
    onSelectNode: (group: String, node: String) -> Unit,
    onTestGroupDelays: (groupName: String) -> Unit,
    onTestAllDelays: () -> Unit,
    onOpenServiceCheck: () -> Unit,
    onOpenProviders: () -> Unit,
) {
    val deviceClass = LocalDeviceClass.current
    val isTv = deviceClass == UiDeviceClass.TV
    val columns = if (deviceClass == UiDeviceClass.TV) 3 else 2

    var searchQuery by remember { mutableStateOf("") }
    var sortMode by remember { mutableIntStateOf(0) } // 0 = Default, 1 = Latency, 2 = Name
    var onlyAvailable by remember { mutableStateOf(false) }
    var expandedGroups by remember { mutableStateOf<Set<String>>(emptySet()) }
    var didAutoExpandFirst by remember { mutableStateOf(false) }

    val visibleGroups = remember(slice.proxyGroups, slice.routingMode) {
        slice.proxyGroups.filter { g ->
            !g.hidden &&
                g.name != "DIRECT" &&
                g.name != "REJECT" &&
                (slice.routingMode == RoutingMode.GLOBAL || g.name != "GLOBAL")
        }
    }
    val groupIconsByName = remember(slice.proxyGroups) {
        buildMap {
            for (g in slice.proxyGroups) {
                val icon = g.icon?.trim()
                if (!icon.isNullOrEmpty()) put(g.name, icon)
            }
        }
    }
    val anyGroupHasIcon = remember(visibleGroups) {
        visibleGroups.any { !it.icon.isNullOrBlank() }
    }

    LaunchedEffect(visibleGroups) {
        if (!didAutoExpandFirst && visibleGroups.isNotEmpty()) {
            expandedGroups = setOf(visibleGroups.first().name)
            didAutoExpandFirst = true
        } else if (visibleGroups.isNotEmpty()) {
            val validNames = visibleGroups.mapTo(HashSet(visibleGroups.size)) { it.name }
            val cleaned = expandedGroups.intersect(validNames)
            if (cleaned.size != expandedGroups.size) {
                expandedGroups = cleaned
            }
        }
    }

    val preparedGroups = remember(visibleGroups, slice.proxyNodes, searchQuery, sortMode, onlyAvailable) {
        val q = searchQuery.trim().lowercase()
        visibleGroups.mapNotNull { group ->
            val groupNameMatches = q.isNotEmpty() && group.name.lowercase().contains(q)
            val filtered = group.all.filter { nodeName ->
                val matchesSearch = q.isEmpty() || groupNameMatches || nodeName.lowercase().contains(q)
                if (!matchesSearch) return@filter false
                if (!onlyAvailable) return@filter true
                val d = slice.proxyNodes[nodeName]?.delay
                d == null || d > 0
            }
            if (q.isNotEmpty() && filtered.isEmpty()) {
                return@mapNotNull null
            }
            val sorted = when (sortMode) {
                1 -> filtered.sortedBy { name ->
                    val d = slice.proxyNodes[name]?.delay
                    if (d == null || d <= 0) Int.MAX_VALUE else d
                }
                2 -> filtered.sortedBy { it.lowercase() }
                else -> filtered
            }
            PreparedProxyGroup(group = group, nodes = sorted)
        }
    }

    // Flatten headers + chunked node rows once per state change (zero chunking/map lookups in LazyColumn).
    val flatItems = remember(
        preparedGroups,
        slice.proxyNodes,
        slice.testingGroups,
        slice.protocolsHidden,
        groupIconsByName,
        expandedGroups,
        searchQuery,
        columns,
    ) {
        val searchActive = searchQuery.isNotBlank()
        buildList(preparedGroups.size * 6) {
            preparedGroups.forEachIndexed { idx, prepared ->
                val group = prepared.group
                val isExpanded = searchActive || group.name in expandedGroups
                add(
                    ProxyListItem.GroupHeader(
                        key = "hdr:${group.name}",
                        groupName = group.name,
                        groupType = group.type,
                        currentNode = group.now,
                        iconUrl = group.icon,
                        visibleCount = prepared.nodes.size,
                        expanded = isExpanded,
                        isTesting = group.name in slice.testingGroups,
                        topSpacing = idx > 0,
                    ),
                )
                if (isExpanded && prepared.nodes.isNotEmpty()) {
                    val nodes = prepared.nodes
                    val totalRows = (nodes.size + columns - 1) / columns
                    for (rowIdx in 0 until totalRows) {
                        val start = rowIdx * columns
                        val end = minOf(start + columns, nodes.size)
                        val cells = ArrayList<ProxyNodeCell>(end - start)
                        for (i in start until end) {
                            val nodeName = nodes[i]
                            val info = slice.proxyNodes[nodeName]
                            val nodeSubtitle = if (slice.protocolsHidden) {
                                ""
                            } else {
                                val baseType = info?.type?.ifBlank { "Proxy" } ?: "Proxy"
                                if (info?.udp == true) "$baseType · UDP" else baseType
                            }
                            val nodeIconUrl = info?.icon?.takeIf { it.isNotBlank() }
                                ?: groupIconsByName[nodeName]
                            cells.add(
                                ProxyNodeCell(
                                    groupName = group.name,
                                    nodeName = nodeName,
                                    subtitle = nodeSubtitle,
                                    delayMs = info?.delay,
                                    iconUrl = nodeIconUrl,
                                    selected = group.now == nodeName,
                                ),
                            )
                        }
                        add(
                            ProxyListItem.NodeRow(
                                key = "row:${group.name}:$rowIdx",
                                cells = cells,
                                isLastRowInGroup = rowIdx == totalRows - 1,
                            ),
                        )
                    }
                }
            }
        }
    }

    val onToggleExpand = remember {
        { groupName: String ->
            expandedGroups = if (groupName in expandedGroups) {
                expandedGroups - groupName
            } else {
                expandedGroups + groupName
            }
        }
    }

    val allExpanded = remember(visibleGroups, expandedGroups) {
        visibleGroups.isNotEmpty() && visibleGroups.all { it.name in expandedGroups }
    }
    val totalNodes = remember(visibleGroups) { visibleGroups.sumOf { it.all.size } }
    val subtitle = if (visibleGroups.isNotEmpty()) {
        val groupsLabel = trCount(visibleGroups.size, "группа", "группы", "групп", "group", "groups")
        val nodesLabel = trCount(totalNodes, "узел", "узла", "узлов", "node", "nodes")
        "$groupsLabel · $nodesLabel"
    } else {
        null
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
            SectionTitle(
                title = tr("Прокси", "Proxies"),
                subtitle = subtitle,
                modifier = Modifier.weight(1f).padding(end = 8.dp),
            )
            Row(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                QzyriumFocusableChip(
                    label = tr("Сервисы", "Check"),
                    icon = Icons.Rounded.Public,
                    active = false,
                    onClick = onOpenServiceCheck,
                )
                QzyriumFocusableChip(
                    label = if (slice.testingAllGroups) tr("Тест…", "Testing…") else tr("Пинг", "Ping"),
                    icon = Icons.Rounded.Bolt,
                    active = true,
                    onClick = onTestAllDelays,
                )
            }
        }

        if (!isTv && visibleGroups.isNotEmpty()) {
            QzyriumSearchBar(
                value = searchQuery,
                onValueChange = { searchQuery = it },
                placeholder = tr("Поиск групп и серверов…", "Search groups and servers…"),
            )
        }

        if (visibleGroups.isNotEmpty() || slice.proxyPort != null) {
            LazyRow(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                if (slice.proxyPort != null) {
                    item(key = "tb-providers") {
                        QzyriumFocusableChip(
                            label = tr("Провайдеры", "Providers"),
                            icon = Icons.Rounded.Storage,
                            active = false,
                            ghost = true,
                            onClick = onOpenProviders,
                        )
                    }
                }
                if (visibleGroups.isNotEmpty()) {
                    item(key = "tb-expand") {
                        QzyriumFocusableChip(
                            label = if (allExpanded) tr("Свернуть", "Collapse") else tr("Развернуть", "Expand"),
                            icon = if (allExpanded) Icons.Rounded.UnfoldLess else Icons.Rounded.UnfoldMore,
                            active = false,
                            ghost = true,
                            onClick = {
                                expandedGroups = if (allExpanded) {
                                    emptySet()
                                } else {
                                    visibleGroups.mapTo(HashSet(visibleGroups.size)) { it.name }
                                }
                            },
                        )
                    }
                    item(key = "tb-sort") {
                        QzyriumFocusableChip(
                            label = when (sortMode) {
                                1 -> tr("По пингу", "Latency")
                                2 -> tr("По имени", "A–Z")
                                else -> tr("По порядку", "Default")
                            },
                            icon = Icons.AutoMirrored.Rounded.Sort,
                            active = sortMode != 0,
                            ghost = true,
                            onClick = { sortMode = (sortMode + 1) % 3 },
                        )
                    }
                    item(key = "tb-avail") {
                        QzyriumFocusableChip(
                            label = tr("Доступные", "Available"),
                            icon = Icons.Rounded.CheckCircleOutline,
                            active = onlyAvailable,
                            ghost = true,
                            onClick = { onlyAvailable = !onlyAvailable },
                        )
                    }
                }
            }
        }

        if (flatItems.isEmpty()) {
            QzyriumEmptyState(
                icon = Icons.Rounded.Dns,
                title = if (visibleGroups.isEmpty()) {
                    tr("Нет доступных серверов", "No proxy servers")
                } else {
                    tr("Ничего не найдено", "No matches")
                },
                subtitle = if (visibleGroups.isEmpty()) {
                    tr(
                        "Добавьте профиль подписки или подключите VPN.",
                        "Import a subscription profile or connect VPN.",
                    )
                } else {
                    tr("Попробуйте изменить поисковый запрос или фильтр.", "Try adjusting your search or filter.")
                },
            )
        } else {
            LazyColumn(
                modifier = Modifier.fillMaxSize(),
                contentPadding = PaddingValues(bottom = 20.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                items(
                    items = flatItems,
                    key = { it.key },
                    contentType = { it.contentType },
                ) { item ->
                    when (item) {
                        is ProxyListItem.GroupHeader -> {
                            ProxyGroupHeaderRow(
                                item = item,
                                isTv = isTv,
                                proxyPort = slice.proxyPort,
                                showIconPlaceholder = anyGroupHasIcon,
                                onToggleExpand = onToggleExpand,
                                onTestGroup = onTestGroupDelays,
                            )
                        }
                        is ProxyListItem.NodeRow -> {
                            ProxyNodeRowItem(
                                cells = item.cells,
                                columns = columns,
                                isLastRowInGroup = item.isLastRowInGroup,
                                proxyPort = slice.proxyPort,
                                isTv = isTv,
                                onSelectNode = onSelectNode,
                            )
                        }
                    }
                }
            }
        }
    }
}

/**
 * Distinct card-styled collapsible proxy group header that stands out clearly against the page background.
 */
@Composable
private fun ProxyGroupHeaderRow(
    item: ProxyListItem.GroupHeader,
    isTv: Boolean,
    proxyPort: Int?,
    showIconPlaceholder: Boolean,
    onToggleExpand: (String) -> Unit,
    onTestGroup: (String) -> Unit,
) {
    val c = LocalQzyriumColors.current
    var headerFocused by remember { mutableStateOf(false) }

    val cardBg = when {
        headerFocused -> mixColor(c.primary, 0.12f, c.card)
        item.expanded -> mixColor(c.primary, 0.04f, c.card)
        else -> c.card
    }
    val borderColor = when {
        headerFocused -> c.primary
        item.expanded -> c.primary.copy(alpha = 0.42f)
        else -> c.border.copy(alpha = 0.85f)
    }
    val borderWidth = if (headerFocused) 1.8.dp else 1.dp

    val headerModifier = Modifier
        .fillMaxWidth()
        .padding(top = if (item.topSpacing) 4.dp else 0.dp)
        .clip(HeaderCardShape)
        .background(cardBg)
        .border(borderWidth, borderColor, HeaderCardShape)
        .padding(horizontal = if (isTv) 14.dp else 12.dp, vertical = if (isTv) 11.dp else 10.dp)

    val toggleClick = remember(item.groupName, onToggleExpand) {
        { onToggleExpand(item.groupName) }
    }

    Row(
        modifier = headerModifier,
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        val clickMod = if (isTv) {
            Modifier
                .weight(1f)
                .dpadClickable(
                    onFocusChange = { headerFocused = it },
                    onClick = toggleClick,
                )
        } else {
            Modifier
                .weight(1f)
                .clickable(onClick = toggleClick)
        }
        Row(
            modifier = clickMod,
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Box(
                modifier = Modifier
                    .size(28.dp)
                    .clip(ChevronBadgeShape)
                    .background(if (item.expanded || headerFocused) c.primarySoft else c.muted.copy(alpha = 0.72f)),
                contentAlignment = Alignment.Center,
            ) {
                Icon(
                    imageVector = if (item.expanded) Icons.Rounded.ExpandMore else Icons.Rounded.ChevronRight,
                    contentDescription = if (item.expanded) tr("Свернуть", "Collapse") else tr("Развернуть", "Expand"),
                    tint = if (item.expanded || headerFocused) c.primary else c.mutedForeground,
                    modifier = Modifier.size(18.dp),
                )
            }
            if (!item.iconUrl.isNullOrBlank() || showIconPlaceholder) {
                ProxyIconImage(
                    iconUrl = item.iconUrl,
                    size = if (isTv) 36.dp else 32.dp,
                    cornerRadius = 8.dp,
                    proxyPort = proxyPort,
                    showFallbackPlaceholder = showIconPlaceholder,
                )
            }
            Column(
                modifier = Modifier.weight(1f),
                verticalArrangement = Arrangement.spacedBy(3.dp),
            ) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(7.dp),
                ) {
                    Text(
                        text = item.groupName,
                        fontSize = if (isTv) 17.sp else 16.sp,
                        fontWeight = FontWeight.SemiBold,
                        color = c.foreground,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f, fill = false),
                    )
                    if (item.groupType.isNotBlank()) {
                        Text(
                            text = item.groupType,
                            fontSize = 11.sp,
                            fontWeight = FontWeight.Medium,
                            color = c.mutedForeground,
                            maxLines = 1,
                            softWrap = false,
                            modifier = Modifier
                                .clip(TypeBadgeShape)
                                .background(c.muted.copy(alpha = 0.78f))
                                .padding(horizontal = 6.dp, vertical = 1.dp),
                        )
                    }
                }
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    if (item.currentNode.isNotBlank()) {
                        Box(
                            modifier = Modifier
                                .size(6.dp)
                                .clip(CircleShape)
                                .background(c.primary),
                        )
                        Text(
                            text = item.currentNode,
                            fontSize = 13.sp,
                            fontWeight = FontWeight.Medium,
                            color = c.primary,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.weight(1f, fill = false),
                        )
                        Text(
                            text = "·",
                            fontSize = 13.sp,
                            color = c.mutedForeground,
                        )
                    }
                    Text(
                        text = trCount(item.visibleCount, "узел", "узла", "узлов", "node", "nodes"),
                        fontSize = 13.sp,
                        color = c.mutedForeground,
                        maxLines = 1,
                        softWrap = false,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }

        GroupPingButton(
            groupName = item.groupName,
            isTesting = item.isTesting,
            isTv = isTv,
            onTestGroup = onTestGroup,
        )
    }
}

/**
 * Isolated spinning button so 60fps rotation during latency testing never recomposes the group header.
 */
@Composable
private fun GroupPingButton(
    groupName: String,
    isTesting: Boolean,
    isTv: Boolean,
    onTestGroup: (String) -> Unit,
) {
    val c = LocalQzyriumColors.current
    var focused by remember { mutableStateOf(false) }

    val spinState = if (isTesting) {
        val transition = rememberInfiniteTransition(label = "groupPingSpin")
        transition.animateFloat(
            initialValue = 0f,
            targetValue = 360f,
            animationSpec = infiniteRepeatable(
                animation = tween(900, easing = LinearEasing),
                repeatMode = RepeatMode.Restart,
            ),
            label = "angle",
        )
    } else {
        null
    }

    val bg = when {
        focused -> c.primary.copy(alpha = 0.20f)
        isTesting -> c.primarySoft
        else -> c.muted.copy(alpha = 0.65f)
    }
    val tint = if (focused || isTesting) c.primary else c.mutedForeground
    val onClick = remember(groupName, isTesting, onTestGroup) {
        { if (!isTesting) onTestGroup(groupName) }
    }
    val baseMod = Modifier.size(if (isTv) 40.dp else 34.dp)
    val interactiveMod = if (isTv) {
        baseMod
            .dpadFocusableSurface(
                focused = focused,
                shape = CircleShape,
                backgroundColor = bg,
                focusedBackgroundColor = bg,
                focusedBorderColor = c.primary,
                focusedBorderWidth = 1.8.dp,
            )
            .dpadClickable(onFocusChange = { focused = it }, onClick = onClick)
    } else {
        baseMod
            .clip(CircleShape)
            .background(bg)
            .clickable(onClick = onClick)
    }

    Box(
        modifier = interactiveMod,
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            imageVector = if (isTesting) Icons.Rounded.Sync else Icons.Rounded.Bolt,
            contentDescription = tr("Тест пинга группы", "Test group latency"),
            tint = tint,
            modifier = Modifier
                .size(18.dp)
                .graphicsLayer {
                    rotationZ = spinState?.value ?: 0f
                },
        )
    }
}

@Composable
private fun ProxyNodeRowItem(
    cells: List<ProxyNodeCell>,
    columns: Int,
    isLastRowInGroup: Boolean,
    proxyPort: Int?,
    isTv: Boolean,
    onSelectNode: (group: String, node: String) -> Unit,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(bottom = if (isLastRowInGroup) 4.dp else 0.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        for (cell in cells) {
            ProxyNodeTile(
                cell = cell,
                proxyPort = proxyPort,
                isTv = isTv,
                onSelectNode = onSelectNode,
                modifier = Modifier.weight(1f),
            )
        }
        val emptySlots = columns - cells.size
        if (emptySlots > 0) {
            for (i in 0 until emptySlots) {
                Spacer(Modifier.weight(1f))
            }
        }
    }
}

/**
 * Lightweight, scroll-optimized proxy tile (no Surface / animateColorAsState / TV key-event overhead on phones).
 */
@Composable
private fun ProxyNodeTile(
    cell: ProxyNodeCell,
    proxyPort: Int?,
    isTv: Boolean,
    onSelectNode: (group: String, node: String) -> Unit,
    modifier: Modifier = Modifier,
) {
    val c = LocalQzyriumColors.current
    var focused by remember { mutableStateOf(false) }

    val bgColor = when {
        isTv && focused -> mixColor(c.primary, 0.12f, c.card)
        cell.selected -> mixColor(c.primary, 0.08f, c.card)
        else -> c.card
    }
    val borderColor = when {
        isTv && focused -> c.primary
        cell.selected -> c.primary.copy(alpha = 0.60f)
        else -> c.border.copy(alpha = 0.55f)
    }
    val borderWidth = when {
        isTv && focused -> 2.dp
        cell.selected -> 1.25.dp
        else -> 1.dp
    }

    val clickAction = remember(cell.groupName, cell.nodeName, onSelectNode) {
        { onSelectNode(cell.groupName, cell.nodeName) }
    }
    val tileModifier = modifier
        .clip(TileCardShape)
        .background(bgColor)
        .border(borderWidth, borderColor, TileCardShape)
        .let { m ->
            if (isTv) {
                m.dpadClickable(onFocusChange = { focused = it }, onClick = clickAction)
            } else {
                m.clickable(onClick = clickAction)
            }
        }
        .padding(if (isTv) 13.dp else 12.dp)

    Column(modifier = tileModifier) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(7.dp),
        ) {
            if (!cell.iconUrl.isNullOrBlank()) {
                ProxyIconImage(
                    iconUrl = cell.iconUrl,
                    size = if (isTv) 22.dp else 20.dp,
                    cornerRadius = 5.dp,
                    proxyPort = proxyPort,
                )
            } else if (cell.selected) {
                Box(
                    modifier = Modifier
                        .size(6.dp)
                        .clip(CircleShape)
                        .background(c.primary),
                )
            }
            Text(
                text = cell.nodeName,
                fontSize = if (isTv) 16.sp else 15.sp,
                fontWeight = if (cell.selected) FontWeight.SemiBold else FontWeight.Medium,
                color = if (cell.selected) c.primary else c.foreground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        Spacer(Modifier.height(6.dp))
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = if (cell.subtitle.isNotBlank()) Arrangement.SpaceBetween else Arrangement.End,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (cell.subtitle.isNotBlank()) {
                Text(
                    text = cell.subtitle,
                    fontSize = 13.sp,
                    color = c.mutedForeground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f).padding(end = 6.dp),
                )
            }
            DelayBadge(delayMs = cell.delayMs)
        }
    }
}

@Composable
private fun ServiceCheckModal(
    slice: ServiceCheckSlice,
    onSelectTab: (String) -> Unit,
    onRecheck: () -> Unit,
    onDismiss: () -> Unit,
    onNotifyCopied: (String) -> Unit,
) {
    val c = LocalQzyriumColors.current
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
                    .background(c.muted.copy(alpha = 0.45f))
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
                                backgroundColor = c.muted.copy(alpha = 0.75f),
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
                val detailText = res.statusText.trim()
                Row(
                    modifier = Modifier
                        .tvFocusableListRow(
                            focusableWhenReadOnly = isTv,
                            cornerRadius = 8.dp,
                            baseColor = c.muted.copy(alpha = 0.28f),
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
                        if (detailText.isNotEmpty() && !detailText.equals(badgeText, ignoreCase = true)) {
                            Text(
                                text = detailText,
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
                        text = "${res.latencyMs} ms",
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

private fun formatProviderTimestamp(raw: String): String {
    val trimmed = raw.trim()
    if (trimmed.isEmpty() || trimmed.startsWith("0001-01-01")) return ""
    return trimmed.substringBefore('.').substringBefore('Z').replace('T', ' ')
}

@Composable
private fun ProvidersModal(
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
                    val updatedLabel = formatProviderTimestamp(provider.updatedAt)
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
                    val updatedLabel = formatProviderTimestamp(provider.updatedAt)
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
                        baseColor = c.muted.copy(alpha = 0.32f),
                        surfaceColor = c.popover,
                        focusedBorderWidth = 1.5.dp,
                    )
                } else {
                    Modifier
                        .clip(RoundedCornerShape(10.dp))
                        .background(c.muted.copy(alpha = 0.32f))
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
                    backgroundColor = c.muted.copy(alpha = 0.78f),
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
                onClick = { if (!updating) onRefresh() },
            )
        }
    }
}
