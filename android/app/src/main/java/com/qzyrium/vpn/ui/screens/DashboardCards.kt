package com.qzyrium.vpn.ui.screens

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ShowChart
import androidx.compose.material.icons.rounded.ArrowDownward
import androidx.compose.material.icons.rounded.ArrowUpward
import androidx.compose.material.icons.rounded.ChevronRight
import androidx.compose.material.icons.rounded.QrCode2
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.repeatOnLifecycle
import com.qzyrium.vpn.data.GlobeRoute
import com.qzyrium.vpn.data.NavDestination
import com.qzyrium.vpn.data.formatBytes
import com.qzyrium.vpn.data.formatDuration
import com.qzyrium.vpn.data.formatSpeed
import com.qzyrium.vpn.ui.components.DelayBadge
import com.qzyrium.vpn.ui.components.DesktopPowerButton
import com.qzyrium.vpn.ui.components.LiveTrafficChartCard
import com.qzyrium.vpn.ui.components.ProfileAvatar
import com.qzyrium.vpn.ui.components.ProxyIconImage
import com.qzyrium.vpn.ui.components.QzyriumFocusableChip
import com.qzyrium.vpn.ui.components.SubscriptionUsageBar
import com.qzyrium.vpn.ui.components.dpadClickable
import com.qzyrium.vpn.ui.components.dpadFocusableSurface
import com.qzyrium.vpn.ui.components.tourTarget
import com.qzyrium.vpn.ui.theme.LocalIsRussian
import com.qzyrium.vpn.data.VpnConnectionState
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.VpnStatusStyle
import com.qzyrium.vpn.ui.theme.baseGlobeRouteColors
import com.qzyrium.vpn.ui.theme.cardBorderColor
import com.qzyrium.vpn.ui.theme.dividerColor
import com.qzyrium.vpn.ui.theme.mixColor
import com.qzyrium.vpn.ui.theme.normalizeGlobeRouteColors
import com.qzyrium.vpn.ui.theme.tonalControlBg
import com.qzyrium.vpn.ui.theme.vpnStatusPresentation
import com.qzyrium.vpn.vpn.VpnIpcClient
import kotlinx.coroutines.delay
import com.qzyrium.vpn.R
import com.qzyrium.vpn.ui.theme.resStr

/**
 * Isolated 1-second session duration text so timer ticks never recompose the Globe or parent layout.
 */
@Composable
internal fun SessionDurationText(
    connected: Boolean,
    connectedSinceMs: Long?,
    fontSize: TextUnit,
    inactiveAlpha: Float = 0.20f,
) {
    val c = LocalQzyriumColors.current
    val lifecycleOwner = LocalLifecycleOwner.current
    var nowMs by remember(connectedSinceMs) { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(connected, connectedSinceMs, lifecycleOwner) {
        if (!connected || connectedSinceMs == null) return@LaunchedEffect
        // Pause the 1-second session clock automatically while the Activity is backgrounded (0 wakeups).
        lifecycleOwner.repeatOnLifecycle(Lifecycle.State.STARTED) {
            while (true) {
                nowMs = System.currentTimeMillis()
                delay(1000L)
            }
        }
    }
    val text = if (connected && connectedSinceMs != null) {
        formatDuration(nowMs - connectedSinceMs)
    } else {
        "00:00:00"
    }
    Text(
        text = text,
        fontSize = fontSize,
        fontFamily = FontFamily.Monospace,
        fontWeight = FontWeight.Normal,
        color = c.foreground,
        modifier = Modifier.alpha(if (connected) 1f else inactiveAlpha),
        maxLines = 1,
    )
}

@Composable
internal fun globeStatusNoteText(note: String?): String? = when (note) {
    "locating" -> resStr(R.string.dashboard_cards_locating_routes)
    "originUnavailable" -> resStr(R.string.dashboard_cards_origin_location_unavailable)
    "geoipUnavailable" -> resStr(R.string.dashboard_cards_geoip_database_unavailable)
    "direct" -> resStr(R.string.dashboard_cards_direct_connection)
    else -> null
}

@Composable
internal fun DesktopControlPanelCard(
    slice: DashboardUiSlice,
    powerFocusRequester: FocusRequester,
    onToggleVpn: () -> Unit,
    onNavigate: (NavDestination) -> Unit,
    modifier: Modifier = Modifier,
    onPowerPreviewChanged: (Boolean) -> Unit = {},
) {
    val c = LocalQzyriumColors.current
    val shape = RoundedCornerShape(16.dp)
    Column(
        modifier = modifier
            .clip(shape)
            .background(c.card.copy(alpha = 0.95f))
            .border(1.dp, cardBorderColor(c), shape)
            .verticalScroll(rememberScrollState()),
    ) {
        DesktopControlPanelBody(
            slice = slice,
            powerFocusRequester = powerFocusRequester,
            onToggleVpn = onToggleVpn,
            onNavigate = onNavigate,
            compact = false,
            onPowerPreviewChanged = onPowerPreviewChanged,
        )
    }
}

@Composable
internal fun DesktopControlPanelBody(
    slice: DashboardUiSlice,
    powerFocusRequester: FocusRequester,
    onToggleVpn: () -> Unit,
    onNavigate: (NavDestination) -> Unit,
    compact: Boolean,
    modifier: Modifier = Modifier,
    liveMetricsActive: Boolean = true,
    onPowerPreviewChanged: (Boolean) -> Unit = {},
) {
    val c = LocalQzyriumColors.current
    val running = slice.connected
    val status = vpnStatusPresentation(
        state = slice.vpnState,
        style = VpnStatusStyle.DASHBOARD,
        errorMessage = slice.vpnErrorMessage,
    )
    val statusLabel = status.label
    val statusColor = status.color
    var showTrafficChart by remember { mutableStateOf(false) }
    var trafficHeaderFocused by remember { mutableStateOf(false) }
    LaunchedEffect(running) {
        if (!running) showTrafficChart = false
    }

    Column(modifier = modifier) {
        // 1. Power section
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = if (compact) 16.dp else 18.dp, vertical = if (compact) 4.dp else 14.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(if (compact) 4.dp else 10.dp),
        ) {
            Text(
                text = statusLabel,
                fontSize = 16.sp,
                fontWeight = FontWeight.Medium,
                color = statusColor,
                maxLines = if (slice.vpnState == VpnConnectionState.ERROR) 3 else 1,
                overflow = TextOverflow.Ellipsis,
            )

            DesktopPowerButton(
                state = slice.vpnState,
                onClick = onToggleVpn,
                modifier = if (!compact || !slice.dashboardSheetCollapsed) Modifier.tourTarget("connect") else Modifier,
                size = if (compact) 96.dp else 132.dp,
                focusRequester = powerFocusRequester,
                onInteractionPreviewChanged = onPowerPreviewChanged,
            )

            SessionDurationText(
                connected = running && liveMetricsActive,
                connectedSinceMs = slice.vpnConnectedSinceMs,
                fontSize = if (compact) 20.sp else 24.sp,
                inactiveAlpha = 0.18f,
            )
        }

        HorizontalDivider(thickness = 0.8.dp, color = dividerColor(c))

        // 2. Session Traffic Metrics + on-demand expandable live 60s graph
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp, vertical = if (compact) 6.dp else 10.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(if (compact) 4.dp else 6.dp),
        ) {
            Row(
                modifier = Modifier
                    .dpadFocusableSurface(
                        focused = trafficHeaderFocused,
                        shape = RoundedCornerShape(8.dp),
                        backgroundColor = if (showTrafficChart && running) tonalControlBg(c) else Color.Transparent,
                        focusedBackgroundColor = tonalControlBg(c),
                        focusedBorderColor = c.primary,
                        focusedBorderWidth = 1.5.dp,
                    )
                    .then(
                        if (running && liveMetricsActive) {
                            Modifier.dpadClickable(
                                onFocusChange = { trafficHeaderFocused = it },
                                onClick = { showTrafficChart = !showTrafficChart },
                            )
                        } else {
                            Modifier
                        },
                    )
                    .padding(horizontal = 8.dp, vertical = 3.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(5.dp),
            ) {
                Text(
                    text = resStr(R.string.dashboard_cards_session_traffic),
                    fontSize = 13.sp,
                    fontWeight = FontWeight.Medium,
                    color = if (showTrafficChart && running) c.foreground else c.mutedForeground,
                    maxLines = 1,
                )
                if (running) {
                    Icon(
                        imageVector = Icons.AutoMirrored.Rounded.ShowChart,
                        contentDescription = resStr(R.string.dashboard_cards_traffic_graph),
                        tint = c.primary,
                        modifier = Modifier.size(14.dp),
                    )
                }
            }

            SessionTrafficColumns(running = running && liveMetricsActive, compact = compact)

            AnimatedVisibility(
                visible = running && liveMetricsActive && showTrafficChart,
                enter = expandVertically() + fadeIn(),
                exit = shrinkVertically() + fadeOut(),
            ) {
                LiveTrafficChartCard(modifier = Modifier.padding(top = 4.dp))
            }
        }

        HorizontalDivider(thickness = 0.8.dp, color = dividerColor(c))

        // 3. Proxy Node Selector (borderless tonal style matching Desktop `367a2ce`)
        val selectedNodeName = slice.selectedNodeName
        if (selectedNodeName != null) {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 14.dp, vertical = if (compact) 6.dp else 8.dp),
            ) {
                PanelRouteSelectorRow(
                    groupName = slice.primaryGroupName,
                    groupIcon = slice.primaryGroupIcon,
                    nodeName = selectedNodeName,
                    nodeIcon = slice.selectedNodeIcon,
                    proxyPort = slice.proxyPort,
                    delayMs = slice.selectedNodeDelay,
                    onClick = { onNavigate(NavDestination.PROXIES) },
                )
            }
        }

        // 4. Active Profile & Subscription Usage Bar
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(
                    start = 16.dp,
                    end = 16.dp,
                    top = if (compact) 6.dp else 10.dp,
                    bottom = if (compact) 16.dp else 10.dp,
                ),
            verticalArrangement = Arrangement.spacedBy(if (compact) 6.dp else 8.dp),
        ) {
            val active = slice.activeProfile
            if (active != null) {
                val isRemote = !active.url.isNullOrBlank()
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(8.dp))
                        .clickable { onNavigate(NavDestination.PROFILES) }
                        .padding(vertical = 2.dp),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Row(
                        modifier = Modifier
                            .weight(1f)
                            .padding(end = 8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        ProfileAvatar(
                            logo = active.logo,
                            isRemote = isRemote,
                            size = 24.dp,
                            showBadgeBackground = true,
                            proxyPort = slice.proxyPort,
                        )
                        Text(
                            text = active.name,
                            fontSize = 15.sp,
                            fontWeight = FontWeight.Medium,
                            color = c.foreground,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                    Text(
                        text = if (slice.enableTun) "TUN" else ":${slice.mixedPort}",
                        fontSize = 13.sp,
                        fontFamily = FontFamily.Monospace,
                        color = c.primary,
                        maxLines = 1,
                    )
                }
                active.usage?.let { usage ->
                    SubscriptionUsageBar(usage = usage)
                }
            } else {
                Text(
                    text = resStr(R.string.dashboard_cards_no_subscription_profile),
                    fontSize = 14.sp,
                    color = c.mutedForeground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                QzyriumFocusableChip(
                    label = resStr(R.string.dashboard_cards_add_profile),
                    active = true,
                    icon = Icons.Rounded.QrCode2,
                    onClick = { onNavigate(NavDestination.PROFILES) },
                    modifier = Modifier.fillMaxWidth(),
                )
            }
        }
    }
}

/**
 * Interactive route pills pinned over the globe footer matching Desktop `globe_footer.rs` (`367a2ce`).
 * Tapping a pill highlights/frames its 3D arc on the globe (tapping again unpins it).
 */
@Composable
internal fun GlobeRoutesFooter(
    routes: List<GlobeRoute>,
    pendingNodes: List<String>,
    highlightedRouteId: String?,
    onToggleRoute: (String) -> Unit,
    horizontal: Boolean,
    modifier: Modifier = Modifier,
) {
    if (routes.isEmpty() && pendingNodes.isEmpty()) return
    val c = LocalQzyriumColors.current
    val routeColors = remember(c.globeRoutes, c.globeActive, c.globeSurface, c.isDark) {
        c.globeRoutes.ifEmpty {
            normalizeGlobeRouteColors(baseGlobeRouteColors(c.isDark), c.globeActive, c.globeSurface, c.isDark)
        }
    }

    if (horizontal) {
        LazyRow(
            modifier = modifier.fillMaxWidth(),
            contentPadding = PaddingValues(horizontal = 12.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            items(routes, key = { it.id }) { route ->
                val rColor = routeColors[Math.floorMod(route.colorIndex, routeColors.size)]
                GlobeRoutePill(
                    route = route,
                    dotColor = rColor,
                    active = highlightedRouteId == route.id,
                    compact = true,
                    onClick = { onToggleRoute(route.id) },
                )
            }
            items(pendingNodes.size, key = { "pending-$it" }) { idx ->
                Text(
                    text = pendingNodes[idx],
                    fontSize = 11.sp,
                    color = c.mutedForeground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier
                        .clip(RoundedCornerShape(10.dp))
                        .background(c.card.copy(alpha = 0.85f))
                        .padding(horizontal = 10.dp, vertical = 6.dp),
                )
            }
        }
    } else {
        Column(
            modifier = modifier
                .widthIn(max = 340.dp)
                .fillMaxWidth()
                .heightIn(max = 114.dp)
                .verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            routes.forEach { route ->
                val rColor = routeColors[Math.floorMod(route.colorIndex, routeColors.size)]
                GlobeRoutePill(
                    route = route,
                    dotColor = rColor,
                    active = highlightedRouteId == route.id,
                    compact = false,
                    onClick = { onToggleRoute(route.id) },
                    modifier = Modifier.fillMaxWidth(),
                )
            }
            pendingNodes.forEach { name ->
                Text(
                    text = name,
                    fontSize = 11.sp,
                    color = c.mutedForeground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 8.dp, vertical = 6.dp),
                )
            }
        }
    }
}

@Composable
private fun GlobeRoutePill(
    route: GlobeRoute,
    dotColor: Color,
    active: Boolean,
    compact: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val c = LocalQzyriumColors.current
    var focused by remember { mutableStateOf(false) }
    val shape = RoundedCornerShape(10.dp)
    val bg = if (active) mixColor(c.primary, 0.12f, c.card) else c.card.copy(alpha = 0.92f)
    val borderColor = if (active || focused) c.primary.copy(alpha = 0.45f) else cardBorderColor(c)
    val msUnit = resStr(R.string.adaptive_indicators_ms)

    Row(
        modifier = modifier
            .then(if (compact) Modifier.widthIn(max = 220.dp) else Modifier.heightIn(min = 32.dp))
            .dpadFocusableSurface(
                focused = focused,
                shape = shape,
                backgroundColor = bg,
                focusedBackgroundColor = mixColor(c.primary, 0.14f, c.card),
                borderColor = borderColor,
                focusedBorderColor = c.primary,
                borderWidth = 1.dp,
                focusedBorderWidth = 1.5.dp,
            )
            .dpadClickable(onFocusChange = { focused = it }, onClick = onClick)
            .padding(horizontal = 10.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Box(
            modifier = Modifier
                .size(5.dp)
                .clip(CircleShape)
                .background(dotColor),
        )
        Text(
            text = route.name,
            fontSize = 12.sp,
            fontWeight = if (active) FontWeight.SemiBold else FontWeight.Normal,
            color = c.foreground,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f, fill = !compact),
        )
        val delayMs = route.delay
        if (delayMs != null && delayMs > 0) {
            Text(
                text = "$delayMs $msUnit",
                fontSize = 11.sp,
                fontFamily = FontFamily.Monospace,
                color = c.mutedForeground,
                maxLines = 1,
                softWrap = false,
            )
        }
    }
}

@Composable
private fun SessionTrafficColumns(running: Boolean, compact: Boolean = false) {
    val isRu = LocalIsRussian.current
    val traffic by VpnIpcClient.traffic.collectAsStateWithLifecycle()
    val totalFontSize = if (compact) 18.sp else 19.sp
    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        TrafficColumn(
            isDownload = true,
            label = resStr(R.string.traffic_chart_download),
            totalText = formatBytes(if (running) traffic.sessionDownload else 0L, isRu = isRu),
            speedText = formatSpeed(if (running) traffic.down else 0L, isRu = isRu),
            totalFontSize = totalFontSize,
            modifier = Modifier.weight(1f),
        )
        TrafficColumn(
            isDownload = false,
            label = resStr(R.string.traffic_chart_upload),
            totalText = formatBytes(if (running) traffic.sessionUpload else 0L, isRu = isRu),
            speedText = formatSpeed(if (running) traffic.up else 0L, isRu = isRu),
            totalFontSize = totalFontSize,
            modifier = Modifier.weight(1f),
        )
    }
}

@Composable
private fun TrafficColumn(
    isDownload: Boolean,
    label: String,
    totalText: String,
    speedText: String,
    totalFontSize: TextUnit = 19.sp,
    modifier: Modifier = Modifier,
) {
    val c = LocalQzyriumColors.current
    Column(
        modifier = modifier,
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Icon(
                imageVector = if (isDownload) Icons.Rounded.ArrowDownward else Icons.Rounded.ArrowUpward,
                contentDescription = label,
                tint = c.mutedForeground,
                modifier = Modifier.size(13.dp),
            )
            Text(
                text = label,
                fontSize = 13.sp,
                color = c.mutedForeground,
                maxLines = 1,
                softWrap = false,
            )
        }
        Text(
            text = totalText,
            fontSize = totalFontSize,
            fontWeight = FontWeight.Medium,
            color = c.foreground,
            maxLines = 1,
            softWrap = false,
            overflow = TextOverflow.Ellipsis,
        )
        Text(
            text = speedText,
            fontSize = 13.sp,
            color = c.mutedForeground,
            maxLines = 1,
            softWrap = false,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
private fun PanelRouteSelectorRow(
    groupName: String,
    groupIcon: String?,
    nodeName: String,
    nodeIcon: String?,
    proxyPort: Int?,
    delayMs: Int?,
    onClick: () -> Unit,
) {
    val c = LocalQzyriumColors.current
    var focused by remember { mutableStateOf(false) }
    val controlBg = tonalControlBg(c)

    Row(
        modifier = Modifier
            .fillMaxWidth()
            .dpadFocusableSurface(
                focused = focused,
                shape = RoundedCornerShape(12.dp),
                backgroundColor = controlBg,
                focusedBackgroundColor = mixColor(c.primary, 0.14f, controlBg),
                focusedBorderColor = c.primary,
                focusedBorderWidth = 1.5.dp,
            )
            .dpadClickable(onFocusChange = { focused = it }, onClick = onClick)
            .padding(horizontal = 12.dp, vertical = 9.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Row(
            modifier = Modifier.weight(1f),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            if (groupName.isNotBlank()) {
                if (!groupIcon.isNullOrBlank()) {
                    ProxyIconImage(
                        iconUrl = groupIcon,
                        size = 18.dp,
                        cornerRadius = 4.dp,
                        proxyPort = proxyPort,
                    )
                }
                Text(
                    text = groupName,
                    fontSize = 14.sp,
                    fontWeight = FontWeight.Medium,
                    color = c.foreground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    text = "·",
                    fontSize = 14.sp,
                    color = c.mutedForeground,
                )
            }
            if (!nodeIcon.isNullOrBlank()) {
                ProxyIconImage(
                    iconUrl = nodeIcon,
                    size = 18.dp,
                    cornerRadius = 4.dp,
                    proxyPort = proxyPort,
                )
            }
            Text(
                text = nodeName,
                fontSize = 14.sp,
                fontWeight = FontWeight.Medium,
                color = c.foreground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f, fill = false),
            )
        }
        if (delayMs != null) {
            DelayBadge(delayMs = delayMs)
        }
        Icon(
            imageVector = Icons.Rounded.ChevronRight,
            contentDescription = null,
            tint = c.mutedForeground,
            modifier = Modifier.size(16.dp),
        )
    }
}
