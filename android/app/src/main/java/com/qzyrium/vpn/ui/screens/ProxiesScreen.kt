package com.qzyrium.vpn.ui.screens

import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.Sort
import androidx.compose.material.icons.rounded.Bolt
import androidx.compose.material.icons.rounded.CheckCircleOutline
import androidx.compose.material.icons.rounded.Dns
import androidx.compose.material.icons.rounded.Public
import androidx.compose.material.icons.rounded.Storage
import androidx.compose.material.icons.rounded.UnfoldLess
import androidx.compose.material.icons.rounded.UnfoldMore
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.qzyrium.vpn.data.ProxyGroup
import com.qzyrium.vpn.data.ProxyNodeInfo
import com.qzyrium.vpn.data.RoutingMode
import com.qzyrium.vpn.data.VpnConnectionState
import com.qzyrium.vpn.data.primaryProxyGroup
import com.qzyrium.vpn.data.visibleGroups
import com.qzyrium.vpn.ui.QzyriumUiState
import com.qzyrium.vpn.ui.components.QzyriumEmptyState
import com.qzyrium.vpn.ui.components.QzyriumFocusableChip
import com.qzyrium.vpn.ui.components.QzyriumSearchBar
import com.qzyrium.vpn.ui.components.SectionTitle
import com.qzyrium.vpn.ui.components.tourTarget
import com.qzyrium.vpn.ui.theme.LocalDeviceClass
import com.qzyrium.vpn.ui.theme.UiDeviceClass
import com.qzyrium.vpn.R
import com.qzyrium.vpn.ui.theme.resStr
import com.qzyrium.vpn.ui.theme.resPlural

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
private data class PreparedProxyGroup(
    val group: ProxyGroup,
    val nodes: List<String>,
)

@Composable
fun ProxiesScreen(
    state: QzyriumUiState,
    onSelectNode: (group: String, node: String) -> Unit,
    onClearFixed: (group: String) -> Unit,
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
        onClearFixed = onClearFixed,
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
    onClearFixed: (group: String) -> Unit,
    onTestGroupDelays: (groupName: String) -> Unit,
    onTestAllDelays: () -> Unit,
    onOpenServiceCheck: () -> Unit,
    onOpenProviders: () -> Unit,
) {
    val deviceClass = LocalDeviceClass.current
    val isTv = deviceClass == UiDeviceClass.TV
    val screenWidthDp = androidx.compose.ui.platform.LocalConfiguration.current.screenWidthDp
    val columns = when {
        isTv -> 3
        deviceClass == UiDeviceClass.TABLET -> if (screenWidthDp >= 1000) 4 else 3
        screenWidthDp < 330 -> 1
        else -> 2
    }

    var searchQuery by remember { mutableStateOf("") }
    var sortMode by remember { mutableIntStateOf(0) } // 0 = Default, 1 = Latency, 2 = Name
    var onlyAvailable by remember { mutableStateOf(false) }
    var expandedGroups by remember { mutableStateOf<Set<String>>(emptySet()) }
    var didAutoExpandFirst by rememberSaveable { mutableStateOf(false) }

    val visibleGroups = remember(slice.proxyGroups, slice.routingMode) {
        slice.proxyGroups.visibleGroups(slice.routingMode)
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

    LaunchedEffect(visibleGroups, slice.routingMode) {
        if (!didAutoExpandFirst && visibleGroups.isNotEmpty()) {
            val primary = visibleGroups.primaryProxyGroup(slice.routingMode) ?: visibleGroups.first()
            expandedGroups = setOf(primary.name)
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
    val proxyFallback = resStr(R.string.settings_routing_proxy)
    val flatItems = remember(
        preparedGroups,
        slice.proxyNodes,
        slice.testingGroups,
        slice.protocolsHidden,
        groupIconsByName,
        expandedGroups,
        searchQuery,
        columns,
        proxyFallback,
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
                        isFixed = group.isManualOverrideType && !group.fixed.isNullOrBlank(),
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
                                val baseType = info?.type?.ifBlank { proxyFallback } ?: proxyFallback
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
                                    fixed = group.isManualOverrideType && group.fixed == nodeName,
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
        val groupsLabel = resPlural(R.plurals.proxies_groups_count, visibleGroups.size, visibleGroups.size)
        val nodesLabel = resPlural(R.plurals.proxies_nodes_count, totalNodes, totalNodes)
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
            modifier = Modifier.fillMaxWidth().tourTarget("proxies"),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            SectionTitle(
                title = resStr(R.string.proxies_proxies),
                subtitle = subtitle,
                modifier = Modifier.weight(1f).padding(end = 8.dp),
            )
            Row(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                QzyriumFocusableChip(
                    label = resStr(R.string.proxies_check),
                    icon = Icons.Rounded.Public,
                    active = false,
                    onClick = onOpenServiceCheck,
                )
                QzyriumFocusableChip(
                    label = if (slice.testingAllGroups) resStr(R.string.proxies_testing) else resStr(R.string.proxies_ping),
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
                placeholder = resStr(R.string.proxies_search_groups_and_servers),
            )
        }

        if (visibleGroups.isNotEmpty() || slice.proxyPort != null) {
            LazyRow(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                if (slice.proxyPort != null) {
                    item(key = "tb-providers") {
                        QzyriumFocusableChip(
                            label = resStr(R.string.proxies_providers),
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
                            label = if (allExpanded) resStr(R.string.proxies_collapse) else resStr(R.string.proxies_expand),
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
                                1 -> resStr(R.string.proxies_latency)
                                2 -> resStr(R.string.proxies_a_z)
                                else -> resStr(R.string.proxies_default_2)
                            },
                            icon = Icons.AutoMirrored.Rounded.Sort,
                            active = sortMode != 0,
                            ghost = true,
                            onClick = { sortMode = (sortMode + 1) % 3 },
                        )
                    }
                    item(key = "tb-avail") {
                        QzyriumFocusableChip(
                            label = resStr(R.string.proxies_available_2),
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
                    resStr(R.string.proxies_no_proxy_servers)
                } else {
                    resStr(R.string.proxies_no_matches)
                },
                subtitle = if (visibleGroups.isEmpty()) {
                    resStr(R.string.proxies_import_a_subscription_profile_or_connect)
                } else {
                    resStr(R.string.proxies_try_adjusting_your_search_or_filter)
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
                    val itemAnimMod = Modifier.animateItem(
                        fadeInSpec = tween(durationMillis = 220, delayMillis = 30, easing = FastOutSlowInEasing),
                        placementSpec = spring(
                            dampingRatio = Spring.DampingRatioNoBouncy,
                            stiffness = Spring.StiffnessMedium,
                        ),
                        fadeOutSpec = tween(durationMillis = 140, easing = FastOutSlowInEasing),
                    )
                    when (item) {
                        is ProxyListItem.GroupHeader -> {
                            ProxyGroupHeaderRow(
                                item = item,
                                isTv = isTv,
                                proxyPort = slice.proxyPort,
                                showIconPlaceholder = anyGroupHasIcon,
                                onToggleExpand = onToggleExpand,
                                onClearFixed = onClearFixed,
                                onTestGroup = onTestGroupDelays,
                                modifier = itemAnimMod,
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
                                onClearFixed = onClearFixed,
                                modifier = itemAnimMod,
                            )
                        }
                    }
                }
            }
        }
    }
}
