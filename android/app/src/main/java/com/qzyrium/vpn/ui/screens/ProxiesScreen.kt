package com.qzyrium.vpn.ui.screens

import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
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
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.Sort
import androidx.compose.material.icons.rounded.Bolt
import androidx.compose.material.icons.rounded.CheckCircleOutline
import androidx.compose.material.icons.rounded.ChevronRight
import androidx.compose.material.icons.rounded.Dns
import androidx.compose.material.icons.rounded.ExpandMore
import androidx.compose.material.icons.rounded.Public
import androidx.compose.material.icons.rounded.Sync
import androidx.compose.material.icons.rounded.UnfoldLess
import androidx.compose.material.icons.rounded.UnfoldMore
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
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
import com.qzyrium.vpn.data.ProxyGroup
import com.qzyrium.vpn.data.ProxyNodeInfo
import com.qzyrium.vpn.data.RoutingMode
import com.qzyrium.vpn.data.VpnConnectionState
import com.qzyrium.vpn.data.countryCodeToFlag
import com.qzyrium.vpn.ui.QzyriumUiState
import com.qzyrium.vpn.ui.components.DelayBadge
import com.qzyrium.vpn.ui.components.ProxyIconImage
import com.qzyrium.vpn.ui.components.QzyriumEmptyState
import com.qzyrium.vpn.ui.components.QzyriumFocusableCard
import com.qzyrium.vpn.ui.components.QzyriumFocusableChip
import com.qzyrium.vpn.ui.components.QzyriumIconButton
import com.qzyrium.vpn.ui.components.QzyriumModalDialog
import com.qzyrium.vpn.ui.components.QzyriumSearchBar
import com.qzyrium.vpn.ui.components.SectionTitle
import com.qzyrium.vpn.ui.components.dpadClickable
import com.qzyrium.vpn.ui.theme.LocalDeviceClass
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.UiDeviceClass
import com.qzyrium.vpn.ui.theme.mixColor
import com.qzyrium.vpn.ui.theme.tr

private data class PreparedProxyGroup(
    val group: ProxyGroup,
    val nodes: List<String>,
)

@Composable
fun ProxiesScreen(
    state: QzyriumUiState,
    onSelectNode: (group: String, node: String) -> Unit,
    onTestGroupDelays: (groupName: String) -> Unit,
    onTestAllDelays: () -> Unit,
    onOpenServiceCheck: () -> Unit,
    onCloseServiceCheck: () -> Unit,
) {
    val c = LocalQzyriumColors.current
    val deviceClass = LocalDeviceClass.current
    val isTv = deviceClass == UiDeviceClass.TV
    val columns = when (deviceClass) {
        UiDeviceClass.TV -> 3
        UiDeviceClass.TABLET -> 2
        UiDeviceClass.PHONE -> 2
    }

    var searchQuery by remember { mutableStateOf("") }
    var sortMode by remember { mutableIntStateOf(0) } // 0 = Default, 1 = Latency, 2 = Name
    var onlyAvailable by remember { mutableStateOf(false) }
    var expandedGroups by remember { mutableStateOf<Set<String>>(emptySet()) }
    var didAutoExpandFirst by remember { mutableStateOf(false) }

    val visibleGroups = remember(state.proxyGroups, state.settings.mode) {
        state.proxyGroups.filter { g ->
            !g.hidden &&
                g.name != "DIRECT" &&
                g.name != "REJECT" &&
                (state.settings.mode == RoutingMode.GLOBAL || g.name != "GLOBAL")
        }
    }
    val proxyPort = if (state.vpn.state == VpnConnectionState.CONNECTED) state.settings.mixedPort else null
    val groupIconsByName = remember(state.proxyGroups) {
        state.proxyGroups.mapNotNull { g ->
            g.icon?.trim()?.takeIf { it.isNotEmpty() }?.let { g.name to it }
        }.toMap()
    }
    val anyGroupHasIcon = remember(visibleGroups) {
        visibleGroups.any { !it.icon.isNullOrBlank() }
    }

    LaunchedEffect(visibleGroups) {
        if (!didAutoExpandFirst && visibleGroups.isNotEmpty()) {
            expandedGroups = setOf(visibleGroups.first().name)
            didAutoExpandFirst = true
        } else if (visibleGroups.isNotEmpty()) {
            val validNames = visibleGroups.map { it.name }.toSet()
            val cleaned = expandedGroups.intersect(validNames)
            if (cleaned.size != expandedGroups.size) {
                expandedGroups = cleaned
            }
        }
    }

    val preparedGroups = remember(visibleGroups, state.proxyNodes, searchQuery, sortMode, onlyAvailable) {
        val q = searchQuery.trim().lowercase()
        visibleGroups.mapNotNull { group ->
            val groupNameMatches = q.isNotEmpty() && group.name.lowercase().contains(q)
            val filtered = group.all.filter { nodeName ->
                val matchesSearch = q.isEmpty() || groupNameMatches || nodeName.lowercase().contains(q)
                if (!matchesSearch) return@filter false
                if (!onlyAvailable) return@filter true
                val d = state.proxyNodes[nodeName]?.delay
                d == null || d > 0
            }
            if (q.isNotEmpty() && filtered.isEmpty()) {
                return@mapNotNull null
            }
            val sorted = when (sortMode) {
                1 -> filtered.sortedBy { name ->
                    val d = state.proxyNodes[name]?.delay
                    if (d == null || d <= 0) Int.MAX_VALUE else d
                }
                2 -> filtered.sortedBy { it.lowercase() }
                else -> filtered
            }
            PreparedProxyGroup(group = group, nodes = sorted)
        }
    }

    val allExpanded = visibleGroups.isNotEmpty() && visibleGroups.all { it.name in expandedGroups }
    val subtitle = if (visibleGroups.isNotEmpty()) {
        val totalNodes = visibleGroups.sumOf { it.all.size }
        fun ruPlural(n: Int, one: String, few: String, many: String): String {
            val mod100 = n % 100
            val mod10 = n % 10
            return when {
                mod100 in 11..14 -> many
                mod10 == 1 -> one
                mod10 in 2..4 -> few
                else -> many
            }
        }
        tr(
            "${visibleGroups.size} ${ruPlural(visibleGroups.size, "группа", "группы", "групп")} · $totalNodes ${ruPlural(totalNodes, "узел", "узла", "узлов")}",
            "${visibleGroups.size} ${if (visibleGroups.size == 1) "group" else "groups"} · $totalNodes ${if (totalNodes == 1) "node" else "nodes"}",
        )
    } else {
        null
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(horizontal = if (isTv) 28.dp else 16.dp, vertical = 14.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        // Header: Clean title + tonal secondary + solid primary CTA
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
                    label = if (state.testingAllGroups) tr("Тест…", "Testing…") else tr("Пинг", "Ping"),
                    icon = Icons.Rounded.Bolt,
                    active = true,
                    onClick = onTestAllDelays,
                )
            }
        }

        // Sleek borderless filled search pill (non-TV)
        if (!isTv && visibleGroups.isNotEmpty()) {
            QzyriumSearchBar(
                value = searchQuery,
                onValueChange = { searchQuery = it },
                placeholder = tr("Поиск групп и серверов…", "Search groups and servers…"),
            )
        }

        // Quiet borderless ghost toolbar controls (subordinate to proxy groups)
        if (visibleGroups.isNotEmpty()) {
            LazyRow(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                item {
                    QzyriumFocusableChip(
                        label = if (allExpanded) tr("Свернуть", "Collapse") else tr("Развернуть", "Expand"),
                        icon = if (allExpanded) Icons.Rounded.UnfoldLess else Icons.Rounded.UnfoldMore,
                        active = false,
                        ghost = true,
                        onClick = {
                            expandedGroups = if (allExpanded) {
                                emptySet()
                            } else {
                                visibleGroups.map { it.name }.toSet()
                            }
                        },
                    )
                }
                item {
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
                item {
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

        if (preparedGroups.isEmpty()) {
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
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                preparedGroups.forEachIndexed { idx, prepared ->
                    val group = prepared.group
                    val isExpanded = searchQuery.isNotBlank() || group.name in expandedGroups
                    val isTesting = group.name in state.testingGroups

                    if (idx > 0) {
                        item(key = "div:${group.name}") {
                            Spacer(Modifier.height(6.dp))
                        }
                    }

                    item(key = "hdr:${group.name}") {
                        ProxyGroupHeaderRow(
                            group = group,
                            visibleCount = prepared.nodes.size,
                            expanded = isExpanded,
                            isTesting = isTesting,
                            isTv = isTv,
                            proxyPort = proxyPort,
                            showIconPlaceholder = anyGroupHasIcon,
                            onToggleExpand = {
                                expandedGroups = if (group.name in expandedGroups) {
                                    expandedGroups - group.name
                                } else {
                                    expandedGroups + group.name
                                }
                            },
                            onTestGroup = { onTestGroupDelays(group.name) },
                        )
                    }

                    if (isExpanded) {
                        val rows = prepared.nodes.chunked(columns)
                        itemsIndexed(
                            items = rows,
                            key = { rowIdx, _ -> "row:${group.name}:$rowIdx" },
                        ) { _, rowNodes ->
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                            ) {
                                rowNodes.forEach { nodeName ->
                                    val info = state.proxyNodes[nodeName]
                                    val selected = group.now == nodeName
                                    val nodeIconUrl = info?.icon?.takeIf { it.isNotBlank() }
                                        ?: groupIconsByName[nodeName]
                                    ProxyNodeTile(
                                        nodeName = nodeName,
                                        info = info,
                                        iconUrl = nodeIconUrl,
                                        proxyPort = proxyPort,
                                        selected = selected,
                                        isTv = isTv,
                                        onClick = { onSelectNode(group.name, nodeName) },
                                        modifier = Modifier.weight(1f),
                                    )
                                }
                                repeat(columns - rowNodes.size) {
                                    Spacer(Modifier.weight(1f))
                                }
                            }
                        }
                        item(key = "sp:${group.name}") {
                            Spacer(Modifier.height(4.dp))
                        }
                    }
                }
            }
        }
    }

    if (state.serviceCheckOpen) {
        QzyriumModalDialog(
            title = tr("Проверка сервисов и IP", "Service Check & Exit IP"),
            onDismiss = onCloseServiceCheck,
            primaryActionLabel = if (state.serviceCheckRunning) null else tr("Повторить", "Recheck"),
            onPrimaryAction = if (state.serviceCheckRunning) null else onOpenServiceCheck,
        ) {
            state.serviceCheckIp?.let { ip ->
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
                        .clip(RoundedCornerShape(10.dp))
                        .background(c.muted.copy(alpha = 0.45f))
                        .padding(horizontal = 12.dp, vertical = 10.dp),
                    verticalArrangement = Arrangement.spacedBy(3.dp),
                ) {
                    Text(
                        text = ip.ip,
                        fontWeight = FontWeight.SemiBold,
                        fontFamily = FontFamily.Monospace,
                        color = c.primary,
                        fontSize = 15.sp,
                    )
                    if (locationLine.isNotEmpty()) {
                        Text(
                            text = locationLine,
                            fontSize = 13.sp,
                            color = c.mutedForeground,
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }
            if (state.serviceCheckRunning) {
                Text(
                    text = tr("Проверяем доступность сервисов…", "Checking streaming & AI services…"),
                    color = c.mutedForeground,
                    fontSize = 15.sp,
                )
            } else {
                for (res in state.serviceCheckResults) {
                    val regionFlag = countryCodeToFlag(res.region)
                    val regionLabel = when {
                        regionFlag.isNotEmpty() && res.region.isNotBlank() -> "$regionFlag ${res.region}"
                        res.region.isNotBlank() -> res.region
                        else -> ""
                    }
                    val badgeColor = when (res.statusKind) {
                        "available" -> c.primary
                        "restricted", "challenged" -> c.warning
                        else -> c.destructive
                    }
                    val badgeText = when (res.statusKind) {
                        "available" -> tr("Доступно", "Available")
                        "restricted" -> tr("Ограничено", "Restricted")
                        "challenged" -> tr("Капча", "CAPTCHA")
                        "unreachable" -> tr("Недоступно", "Unreachable")
                        else -> tr("Заблокировано", "Blocked")
                    }
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(8.dp))
                            .background(c.muted.copy(alpha = 0.28f))
                            .padding(horizontal = 10.dp, vertical = 8.dp),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            text = res.name,
                            fontSize = 14.sp,
                            fontWeight = FontWeight.Medium,
                            color = c.foreground,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.weight(1f),
                        )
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
                        Box(
                            modifier = Modifier
                                .clip(RoundedCornerShape(6.dp))
                                .background(badgeColor.copy(alpha = 0.14f))
                                .padding(horizontal = 7.dp, vertical = 3.dp),
                        ) {
                            Text(
                                text = badgeText,
                                fontSize = 12.sp,
                                fontWeight = FontWeight.Medium,
                                color = badgeColor,
                                maxLines = 1,
                                softWrap = false,
                            )
                        }
                    }
                }
            }
        }
    }
}

/**
 * Clean borderless collapsible category header (no square border box around header or ping icon).
 */
@Composable
private fun ProxyGroupHeaderRow(
    group: ProxyGroup,
    visibleCount: Int,
    expanded: Boolean,
    isTesting: Boolean,
    isTv: Boolean,
    proxyPort: Int?,
    showIconPlaceholder: Boolean,
    onToggleExpand: () -> Unit,
    onTestGroup: () -> Unit,
) {
    val c = LocalQzyriumColors.current
    var headerFocused by remember { mutableStateOf(false) }

    val spinAngle = if (isTesting) {
        val transition = rememberInfiniteTransition(label = "groupPingSpin")
        val a by transition.animateFloat(
            initialValue = 0f,
            targetValue = 360f,
            animationSpec = infiniteRepeatable(
                animation = tween(900, easing = LinearEasing),
                repeatMode = RepeatMode.Restart,
            ),
            label = "angle",
        )
        a
    } else {
        0f
    }

    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(12.dp))
            .background(
                when {
                    headerFocused -> mixColor(c.primary, 0.14f, c.card)
                    else -> Color.Transparent
                },
            )
            .then(
                if (headerFocused) Modifier.border(1.8.dp, c.primary, RoundedCornerShape(12.dp)) else Modifier,
            )
            .padding(horizontal = 4.dp, vertical = if (isTv) 10.dp else 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Row(
            modifier = Modifier
                .weight(1f)
                .dpadClickable(
                    onFocusChange = { headerFocused = it },
                    onClick = onToggleExpand,
                ),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Icon(
                imageVector = if (expanded) Icons.Rounded.ExpandMore else Icons.Rounded.ChevronRight,
                contentDescription = if (expanded) tr("Свернуть", "Collapse") else tr("Развернуть", "Expand"),
                tint = if (expanded || headerFocused) c.primary else c.mutedForeground,
                modifier = Modifier.size(20.dp),
            )
            if (!group.icon.isNullOrBlank() || showIconPlaceholder) {
                ProxyIconImage(
                    iconUrl = group.icon,
                    size = if (isTv) 36.dp else 32.dp,
                    cornerRadius = 8.dp,
                    proxyPort = proxyPort,
                    showFallbackPlaceholder = showIconPlaceholder,
                )
            }
            Column(
                modifier = Modifier.weight(1f),
                verticalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Text(
                        text = group.name,
                        fontSize = if (isTv) 18.sp else 17.sp,
                        fontWeight = FontWeight.SemiBold,
                        color = c.foreground,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f, fill = false),
                    )
                    Text(
                        text = group.type,
                        fontSize = 13.sp,
                        color = c.mutedForeground,
                        maxLines = 1,
                    )
                }
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    if (group.now.isNotBlank()) {
                        Box(
                            modifier = Modifier
                                .size(6.dp)
                                .clip(CircleShape)
                                .background(c.primary),
                        )
                        Text(
                            text = group.now,
                            fontSize = 14.sp,
                            fontWeight = FontWeight.Medium,
                            color = c.primary,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.weight(1f, fill = false),
                        )
                        Text(
                            text = "·",
                            fontSize = 14.sp,
                            color = c.mutedForeground,
                        )
                    }
                    Text(
                        text = "$visibleCount ${tr("узл.", "nodes")}",
                        fontSize = 14.sp,
                        color = c.mutedForeground,
                        maxLines = 1,
                    )
                }
            }
        }

        // Keep button focusable while testing so TV D-Pad focus isn't ejected; ViewModel deduplicates clicks.
        QzyriumIconButton(
            icon = if (isTesting) Icons.Rounded.Sync else Icons.Rounded.Bolt,
            contentDescription = tr("Тест пинга группы", "Test group latency"),
            active = isTesting,
            enabled = true,
            rotationDegrees = spinAngle,
            onClick = { if (!isTesting) onTestGroup() },
            size = if (isTv) 40.dp else 36.dp,
            iconSize = 18.dp,
        )
    }
}

@Composable
private fun ProxyNodeTile(
    nodeName: String,
    info: ProxyNodeInfo?,
    iconUrl: String?,
    proxyPort: Int?,
    selected: Boolean,
    isTv: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val c = LocalQzyriumColors.current
    QzyriumFocusableCard(
        modifier = modifier,
        selected = selected,
        cornerRadius = 12.dp,
        contentPadding = if (isTv) 13.dp else 12.dp,
        onClick = onClick,
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(7.dp),
        ) {
            if (!iconUrl.isNullOrBlank()) {
                ProxyIconImage(
                    iconUrl = iconUrl,
                    size = if (isTv) 22.dp else 20.dp,
                    cornerRadius = 5.dp,
                    proxyPort = proxyPort,
                )
            } else if (selected) {
                Box(
                    modifier = Modifier
                        .size(6.dp)
                        .clip(CircleShape)
                        .background(c.primary),
                )
            }
            Text(
                text = nodeName,
                fontSize = if (isTv) 16.sp else 15.sp,
                fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Medium,
                color = if (selected) c.primary else c.foreground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        Spacer(Modifier.height(6.dp))
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = buildString {
                    append(info?.type?.ifBlank { "Proxy" } ?: "Proxy")
                    if (info?.udp == true) append(" · UDP")
                },
                fontSize = 13.sp,
                color = c.mutedForeground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f).padding(end = 6.dp),
            )
            DelayBadge(delayMs = info?.delay)
        }
    }
}
