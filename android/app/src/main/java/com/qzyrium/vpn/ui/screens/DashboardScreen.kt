package com.qzyrium.vpn.ui.screens

import androidx.annotation.DrawableRes
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.spring
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.ArrowDownward
import androidx.compose.material.icons.rounded.ArrowUpward
import androidx.compose.material.icons.rounded.ChevronRight
import androidx.compose.material.icons.rounded.QrCode2
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.unit.Velocity
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.repeatOnLifecycle
import com.qzyrium.vpn.NativeCore
import com.qzyrium.vpn.R
import com.qzyrium.vpn.ui.theme.LocalIsRussian
import com.qzyrium.vpn.data.NavDestination
import com.qzyrium.vpn.data.RoutingMode
import com.qzyrium.vpn.data.VpnConnectionState
import com.qzyrium.vpn.data.formatBytes
import com.qzyrium.vpn.data.formatDuration
import com.qzyrium.vpn.data.formatSpeed
import com.qzyrium.vpn.ui.QzyriumUiState
import com.qzyrium.vpn.ui.components.DelayBadge
import com.qzyrium.vpn.ui.components.DesktopPowerButton
import com.qzyrium.vpn.ui.components.ProfileAvatar
import com.qzyrium.vpn.ui.components.ProxyIconImage
import com.qzyrium.vpn.ui.components.QzyriumFocusableCard
import com.qzyrium.vpn.ui.components.QzyriumFocusableChip
import com.qzyrium.vpn.ui.components.QzyriumGlobe
import com.qzyrium.vpn.ui.components.SectionTitle
import com.qzyrium.vpn.ui.components.SubscriptionUsageBar
import com.qzyrium.vpn.ui.components.dpadClickable
import com.qzyrium.vpn.ui.theme.LocalDeviceClass
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.UiDeviceClass
import com.qzyrium.vpn.ui.theme.mixColor
import com.qzyrium.vpn.ui.theme.tr
import com.qzyrium.vpn.vpn.VpnIpcClient
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlin.math.roundToInt

/**
 * Dashboard ported 1-to-1 from Desktop `crates/qzyrium-gpui/src/pages/dashboard.rs`:
 * - Widescreen (TV / Tablet): Full-bleed 3D Dotted Globe + right floating Control Panel Card (`304dp`).
 * - Phone: Dynamic 3D Globe on top + draggable/collapsible bottom Control Sheet that smoothly
 *   expands or shrinks the Globe as you pull it up/down or tap the drag handle.
 */
@Composable
fun DashboardScreen(
    state: QzyriumUiState,
    onToggleVpn: () -> Unit,
    onSelectMode: (RoutingMode) -> Unit,
    onNavigate: (NavDestination) -> Unit,
    onSetSheetCollapsed: (Boolean) -> Unit,
    onOpenTvImport: () -> Unit,
) {
    val c = LocalQzyriumColors.current
    val deviceClass = LocalDeviceClass.current
    val isWide = deviceClass != UiDeviceClass.PHONE
    val isTv = deviceClass == UiDeviceClass.TV
    val powerFocusRequester = remember { FocusRequester() }

    LaunchedEffect(deviceClass) {
        if (deviceClass == UiDeviceClass.TV) {
            runCatching { powerFocusRequester.requestFocus() }
        }
    }

    val connected = state.vpn.state == VpnConnectionState.CONNECTED
    val primaryGroup = remember(state.proxyGroups) {
        val visible = state.proxyGroups.filter { g ->
            !g.hidden && g.name != "GLOBAL" && g.name != "DIRECT" && g.name != "REJECT"
        }
        visible.firstOrNull { it.type.equals("Selector", ignoreCase = true) }
            ?: visible.firstOrNull()
            ?: state.proxyGroups.firstOrNull()
    }
    val selectedNodeName = primaryGroup?.now?.takeIf { it.isNotBlank() }
    val selectedNodeDelay = selectedNodeName?.let { state.proxyNodes[it]?.delay }
    val groupIconsByName = remember(state.proxyGroups) {
        state.proxyGroups.mapNotNull { g ->
            g.icon?.trim()?.takeIf { it.isNotEmpty() }?.let { g.name to it }
        }.toMap()
    }
    val primaryGroupIcon = primaryGroup?.icon?.takeIf { it.isNotBlank() }
    val selectedNodeIcon = selectedNodeName?.let { node ->
        state.proxyNodes[node]?.icon?.takeIf { it.isNotBlank() } ?: groupIconsByName[node]
    }
    val proxyPort = if (connected) state.settings.mixedPort else null

    if (isTv) {
        TvDashboardLayout(
            state = state,
            connected = connected,
            selectedNodeName = selectedNodeName,
            selectedNodeDelay = selectedNodeDelay,
            powerFocusRequester = powerFocusRequester,
            onToggleVpn = onToggleVpn,
            onSelectMode = onSelectMode,
            onNavigate = onNavigate,
            onOpenTvImport = onOpenTvImport,
        )
    } else if (isWide) {
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(horizontal = 20.dp, vertical = 16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                SectionTitle(title = tr("Обзор", "Overview"))
                state.activeProfile?.let { prof ->
                    Row(
                        modifier = Modifier
                            .clip(RoundedCornerShape(8.dp))
                            .background(c.card)
                            .clickable { onNavigate(NavDestination.PROFILES) }
                            .padding(horizontal = 10.dp, vertical = 5.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        ProfileAvatar(
                            logo = prof.logo,
                            isRemote = !prof.url.isNullOrBlank(),
                            size = 16.dp,
                        )
                        Text(
                            text = prof.name,
                            fontSize = 14.sp,
                            color = c.mutedForeground,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }

            Row(
                modifier = Modifier
                    .weight(1f)
                    .fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(16.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Box(
                    modifier = Modifier
                        .weight(1f)
                        .fillMaxHeight(),
                    contentAlignment = Alignment.Center,
                ) {
                    QzyriumGlobe(
                        connected = connected,
                        globeLocations = state.globeLocations,
                        interactive = true,
                        autoRotate = false,
                        modifier = Modifier.fillMaxSize(),
                    )
                }

                Box(
                    modifier = Modifier
                        .width(304.dp)
                        .fillMaxHeight(),
                    contentAlignment = Alignment.Center,
                ) {
                    DesktopControlPanelCard(
                        state = state,
                        connected = connected,
                        primaryGroupName = primaryGroup?.name.orEmpty(),
                        primaryGroupIcon = primaryGroupIcon,
                        selectedNodeName = selectedNodeName,
                        selectedNodeIcon = selectedNodeIcon,
                        selectedNodeDelay = selectedNodeDelay,
                        proxyPort = proxyPort,
                        powerFocusRequester = powerFocusRequester,
                        onToggleVpn = onToggleVpn,
                        onNavigate = onNavigate,
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
            }
        }
    } else {
        // Phone: Zero-layout-pass GPU-driven 3D Globe + silky spring bottom control sheet
        BoxWithConstraints(
            modifier = Modifier
                .fillMaxSize()
                .background(c.background)
                .clipToBounds(),
        ) {
            val totalHeight = maxHeight
            val minPanelHeight = 134.dp.coerceAtMost((totalHeight * 0.45f).coerceAtLeast(108.dp))
            val maxPanelHeight = (totalHeight * 0.68f)
                .coerceAtLeast(minPanelHeight)
                .coerceAtMost(508.dp)
            val travelDp = (maxPanelHeight - minPanelHeight).coerceAtLeast(1.dp)
            val globeMaxHeight = (totalHeight - minPanelHeight).coerceAtLeast(140.dp)

            val density = LocalDensity.current
            val travelPx = with(density) { travelDp.toPx() }
            val scope = rememberCoroutineScope()

            val panelExpanded = !state.settings.dashboardSheetCollapsed
            val currentPanelExpanded by rememberUpdatedState(panelExpanded)
            // 0f = collapsed, 1f = expanded; single Animatable avoids jump on drag release
            val sheetProgress = remember { Animatable(if (panelExpanded) 1f else 0f) }
            var userDragging by remember { mutableStateOf(false) }
            var dragStartedExpanded by remember { mutableStateOf(panelExpanded) }
            val sheetSpring = remember {
                spring<Float>(
                    dampingRatio = Spring.DampingRatioNoBouncy,
                    stiffness = Spring.StiffnessMediumLow,
                )
            }

            LaunchedEffect(panelExpanded) {
                val target = if (panelExpanded) 1f else 0f
                if (!userDragging && !sheetProgress.isRunning && kotlin.math.abs(sheetProgress.value - target) > 0.001f) {
                    sheetProgress.animateTo(target, animationSpec = sheetSpring)
                }
            }

            val animateSheetTo: (Boolean, Float) -> Unit = { expand, initialVel ->
                onSetSheetCollapsed(!expand)
                scope.launch {
                    sheetProgress.animateTo(
                        targetValue = if (expand) 1f else 0f,
                        animationSpec = sheetSpring,
                        initialVelocity = initialVel.coerceIn(-4f, 4f),
                    )
                }
            }

            // Globe stays fixed full-size in place while the bottom sheet slides cleanly over it
            Box(
                modifier = Modifier
                    .align(Alignment.TopCenter)
                    .fillMaxWidth()
                    .height(globeMaxHeight)
                    .padding(horizontal = 8.dp, vertical = 4.dp),
                contentAlignment = Alignment.Center,
            ) {
                QzyriumGlobe(
                    connected = connected,
                    globeLocations = state.globeLocations,
                    interactive = true,
                    autoRotate = false,
                    modifier = Modifier.fillMaxSize(),
                )
            }

            val isCollapsedLayerVisible by remember {
                derivedStateOf { sheetProgress.value < 0.45f }
            }
            val isExpandedLayerActive by remember {
                derivedStateOf { sheetProgress.value > 0.02f }
            }
            val bodyScrollState = rememberScrollState()

            val settleSheet: (Float) -> Unit = { velY ->
                userDragging = false
                val velProgress = if (travelPx > 1f) -velY / travelPx else 0f
                val progress = sheetProgress.value
                val nextExpanded = when {
                    velProgress > 0.35f -> true
                    velProgress < -0.35f -> false
                    dragStartedExpanded -> progress > 0.65f
                    else -> progress >= 0.35f
                }
                animateSheetTo(nextExpanded, velProgress)
            }

            // NestedScrollConnection lets the user pull the expanded sheet down from ANYWHERE inside
            // the card (as long as the inner body is at the top of scroll) — never disabled mid-drag
            // so onPreFling ALWAYS fires and smoothly settles the sheet all the way up or down.
            val sheetNestedScroll = remember(travelPx, bodyScrollState) {
                object : NestedScrollConnection {
                    override fun onPreScroll(available: Offset, source: NestedScrollSource): Offset {
                        if (source != NestedScrollSource.UserInput || travelPx <= 1f) return Offset.Zero
                        val dy = available.y
                        val cur = sheetProgress.value
                        // While sheet is partially open/closed, OR pulling down from top of scroll
                        val shouldConsume = (cur < 0.999f && dy != 0f) ||
                            (cur >= 0.999f && dy > 0f && bodyScrollState.value == 0)
                        if (!shouldConsume) return Offset.Zero
                        if (!userDragging) {
                            userDragging = true
                            dragStartedExpanded = cur >= 0.5f || currentPanelExpanded
                        }
                        val next = (cur - dy / travelPx).coerceIn(0f, 1f)
                        val consumedY = (cur - next) * travelPx
                        scope.launch { sheetProgress.snapTo(next) }
                        return Offset(0f, consumedY)
                    }

                    override fun onPostScroll(
                        consumed: Offset,
                        available: Offset,
                        source: NestedScrollSource,
                    ): Offset {
                        if (source != NestedScrollSource.UserInput || travelPx <= 1f) return Offset.Zero
                        val dy = available.y
                        if (dy > 0f && bodyScrollState.value == 0) {
                            val cur = sheetProgress.value
                            if (!userDragging) {
                                userDragging = true
                                dragStartedExpanded = cur >= 0.5f || currentPanelExpanded
                            }
                            val next = (cur - dy / travelPx).coerceIn(0f, 1f)
                            val consumedY = (cur - next) * travelPx
                            scope.launch { sheetProgress.snapTo(next) }
                            return Offset(0f, consumedY)
                        }
                        return Offset.Zero
                    }

                    override suspend fun onPreFling(available: Velocity): Velocity {
                        val cur = sheetProgress.value
                        val draggingSheet = userDragging ||
                            cur in 0.001f..0.999f ||
                            (cur >= 0.999f && bodyScrollState.value == 0 && available.y > 220f)
                        if (!draggingSheet) return Velocity.Zero
                        settleSheet(available.y)
                        return Velocity(0f, available.y)
                    }
                }
            }

            // Persistent draggable state on the always-mounted sheet Column so dragging from the
            // collapsed bar or handle is NEVER cancelled when CollapsedControlBar fades out at 0.45f.
            val sheetDragState = rememberDraggableState { delta ->
                if (travelPx > 1f) {
                    val next = (sheetProgress.value - delta / travelPx).coerceIn(0f, 1f)
                    scope.launch { sheetProgress.snapTo(next) }
                }
            }

            // Sheet keeps fixed maxPanelHeight and moves via placement-only IntOffset (zero re-layout!)
            Column(
                modifier = Modifier
                    .align(Alignment.BottomCenter)
                    .fillMaxWidth()
                    .height(maxPanelHeight)
                    .offset { IntOffset(0, ((1f - sheetProgress.value) * travelPx).roundToInt()) }
                    .padding(horizontal = 10.dp)
                    .clip(RoundedCornerShape(topStart = 20.dp, topEnd = 20.dp))
                    .background(c.card)
                    .nestedScroll(sheetNestedScroll)
                    .draggable(
                        state = sheetDragState,
                        orientation = Orientation.Vertical,
                        onDragStarted = {
                            userDragging = true
                            dragStartedExpanded = sheetProgress.value >= 0.5f
                            scope.launch { sheetProgress.stop() }
                        },
                        onDragStopped = { velocity ->
                            settleSheet(velocity)
                        },
                    ),
            ) {
                // Generous 44dp accessible drag/tap handle at top of sheet
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(44.dp)
                        .clickable { animateSheetTo(sheetProgress.value < 0.5f, 0f) },
                    contentAlignment = Alignment.Center,
                ) {
                    Box(
                        modifier = Modifier
                            .width(44.dp)
                            .height(4.5.dp)
                            .clip(RoundedCornerShape(99.dp))
                            .background(c.mutedForeground.copy(alpha = 0.42f)),
                    )
                }

                Box(
                    modifier = Modifier
                        .weight(1f)
                        .fillMaxWidth(),
                ) {
                    // Expanded content mounted only when active -> prevents collapsed TalkBack/focus bleed
                    if (isExpandedLayerActive) {
                        Box(
                            modifier = Modifier
                                .fillMaxSize()
                                .graphicsLayer {
                                    val p = sheetProgress.value
                                    alpha = ((p - 0.16f) / 0.84f).coerceIn(0f, 1f)
                                    translationY = (1f - p) * 18f * density.density
                                },
                        ) {
                            DesktopControlPanelBody(
                                state = state,
                                connected = connected,
                                primaryGroupName = primaryGroup?.name.orEmpty(),
                                primaryGroupIcon = primaryGroupIcon,
                                selectedNodeName = selectedNodeName,
                                selectedNodeIcon = selectedNodeIcon,
                                selectedNodeDelay = selectedNodeDelay,
                                proxyPort = proxyPort,
                                powerFocusRequester = powerFocusRequester,
                                onToggleVpn = onToggleVpn,
                                onNavigate = onNavigate,
                                compact = true,
                                liveMetricsActive = isExpandedLayerActive,
                                modifier = Modifier
                                    .fillMaxSize()
                                    .verticalScroll(bodyScrollState, enabled = true),
                            )
                        }
                    }

                    // Collapsed bar sits at top of sheet and crossfades out smoothly on GPU
                    if (isCollapsedLayerVisible) {
                        Box(
                            modifier = Modifier
                                .align(Alignment.TopCenter)
                                .fillMaxWidth()
                                .height((minPanelHeight - 44.dp).coerceAtLeast(68.dp))
                                .graphicsLayer {
                                    val p = sheetProgress.value
                                    alpha = (1f - p * 2.4f).coerceIn(0f, 1f)
                                    translationY = -p * 10f * density.density
                                },
                        ) {
                            CollapsedControlBar(
                                state = state,
                                onToggleVpn = onToggleVpn,
                                onExpand = { animateSheetTo(true, 0f) },
                            )
                        }
                    }
                }
            }
        }
    }
}

/**
 * Isolated 1-second session duration text so timer ticks never recompose the Globe or parent layout.
 */
@Composable
private fun SessionDurationText(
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
private fun CollapsedControlBar(
    state: QzyriumUiState,
    onToggleVpn: () -> Unit,
    onExpand: () -> Unit,
) {
    val c = LocalQzyriumColors.current
    val running = state.vpn.state == VpnConnectionState.CONNECTED
    val switching = state.vpn.state == VpnConnectionState.CONNECTING
    val isError = state.vpn.state == VpnConnectionState.ERROR

    val statusLabel = when (state.vpn.state) {
        VpnConnectionState.CONNECTING -> tr("Подождите…", "Please wait…")
        VpnConnectionState.ERROR -> tr("Ошибка", "Error")
        VpnConnectionState.CONNECTED -> tr("Подключено", "Connected")
        VpnConnectionState.DISCONNECTED -> tr("Отключено", "Disconnected")
    }
    val statusColor = when {
        switching || running -> c.primary
        isError -> c.destructive
        else -> c.mutedForeground
    }

    Row(
        modifier = Modifier
            .fillMaxSize()
            .padding(start = 16.dp, end = 10.dp, top = 2.dp, bottom = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Column(
            modifier = Modifier
                .weight(1f)
                .fillMaxHeight()
                .clickable(onClick = onExpand)
                .padding(end = 8.dp),
            verticalArrangement = Arrangement.Center,
        ) {
            Text(
                text = statusLabel,
                fontSize = 16.sp,
                fontWeight = FontWeight.SemiBold,
                color = statusColor,
                maxLines = 1,
            )
            if (running) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    SessionDurationText(
                        connected = true,
                        connectedSinceMs = state.vpn.connectedSinceMs,
                        fontSize = 13.sp,
                    )
                    CollapsedTrafficSpeedText()
                }
            } else {
                val activeProfile = state.activeProfile
                if (activeProfile != null) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(5.dp),
                    ) {
                        ProfileAvatar(
                            logo = activeProfile.logo,
                            isRemote = !activeProfile.url.isNullOrBlank(),
                            size = 16.dp,
                        )
                        Text(
                            text = activeProfile.name,
                            fontSize = 13.sp,
                            color = c.mutedForeground,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                } else {
                    Text(
                        text = tr("Потяните вверх для деталей", "Pull up for details"),
                        fontSize = 13.sp,
                        color = c.mutedForeground,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }

        DesktopPowerButton(
            state = state.vpn.state,
            onClick = onToggleVpn,
            size = 64.dp,
        )
    }
}

@Composable
private fun DesktopControlPanelCard(
    state: QzyriumUiState,
    connected: Boolean,
    primaryGroupName: String,
    primaryGroupIcon: String?,
    selectedNodeName: String?,
    selectedNodeIcon: String?,
    selectedNodeDelay: Int?,
    proxyPort: Int?,
    powerFocusRequester: FocusRequester,
    onToggleVpn: () -> Unit,
    onNavigate: (NavDestination) -> Unit,
    modifier: Modifier = Modifier,
) {
    val c = LocalQzyriumColors.current
    Column(
        modifier = modifier
            .clip(RoundedCornerShape(16.dp))
            .background(c.card)
            .verticalScroll(rememberScrollState()),
    ) {
        DesktopControlPanelBody(
            state = state,
            connected = connected,
            primaryGroupName = primaryGroupName,
            primaryGroupIcon = primaryGroupIcon,
            selectedNodeName = selectedNodeName,
            selectedNodeIcon = selectedNodeIcon,
            selectedNodeDelay = selectedNodeDelay,
            proxyPort = proxyPort,
            powerFocusRequester = powerFocusRequester,
            onToggleVpn = onToggleVpn,
            onNavigate = onNavigate,
            compact = false,
        )
    }
}

@Composable
private fun DesktopControlPanelBody(
    state: QzyriumUiState,
    connected: Boolean,
    primaryGroupName: String,
    primaryGroupIcon: String?,
    selectedNodeName: String?,
    selectedNodeIcon: String?,
    selectedNodeDelay: Int?,
    proxyPort: Int?,
    powerFocusRequester: FocusRequester,
    onToggleVpn: () -> Unit,
    onNavigate: (NavDestination) -> Unit,
    compact: Boolean,
    modifier: Modifier = Modifier,
    liveMetricsActive: Boolean = true,
) {
    val c = LocalQzyriumColors.current
    val isRu = LocalIsRussian.current
    val running = state.vpn.state == VpnConnectionState.CONNECTED
    val switching = state.vpn.state == VpnConnectionState.CONNECTING
    val isError = state.vpn.state == VpnConnectionState.ERROR

    val statusLabel = when (state.vpn.state) {
        VpnConnectionState.CONNECTING -> tr("Подождите…", "Please wait…")
        VpnConnectionState.ERROR -> state.vpn.errorMessage?.let { NativeCore.localizeCoreError(it, isRu) }
            ?: tr("Ошибка подключения", "Connection error")
        VpnConnectionState.CONNECTED -> tr("Подключено", "Connected")
        VpnConnectionState.DISCONNECTED -> tr("Отключено", "Disconnected")
    }
    val statusColor = when {
        switching || running -> c.primary
        isError -> c.destructive
        else -> c.mutedForeground
    }

    Column(modifier = modifier) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 18.dp, vertical = if (compact) 8.dp else 14.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(if (compact) 6.dp else 10.dp),
        ) {
            Text(
                text = statusLabel,
                fontSize = 16.sp,
                fontWeight = FontWeight.Medium,
                color = statusColor,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )

            DesktopPowerButton(
                state = state.vpn.state,
                onClick = onToggleVpn,
                size = if (compact) 110.dp else 132.dp,
                modifier = Modifier.focusRequester(powerFocusRequester),
            )

            SessionDurationText(
                connected = running && liveMetricsActive,
                connectedSinceMs = state.vpn.connectedSinceMs,
                fontSize = if (compact) 21.sp else 24.sp,
                inactiveAlpha = 0.18f,
            )
        }

        // 2. Session Traffic Metrics
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp, vertical = if (compact) 6.dp else 10.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Text(
                text = tr("Трафик сессии", "Session traffic"),
                fontSize = 13.sp,
                fontWeight = FontWeight.Medium,
                color = c.mutedForeground,
                maxLines = 1,
            )

            SessionTrafficColumns(running = running && liveMetricsActive)
        }

        // 3. Proxy Node Selector (moved cleanly inside main panel)
        if (selectedNodeName != null) {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 14.dp, vertical = if (compact) 4.dp else 6.dp),
            ) {
                PanelRouteSelectorRow(
                    groupName = primaryGroupName,
                    groupIcon = primaryGroupIcon,
                    nodeName = selectedNodeName,
                    nodeIcon = selectedNodeIcon,
                    proxyPort = proxyPort,
                    delayMs = selectedNodeDelay,
                    onClick = { onNavigate(NavDestination.PROXIES) },
                )
            }
        }

        // 4. Active Profile & Subscription Usage Bar
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp, vertical = if (compact) 8.dp else 10.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            val active = state.activeProfile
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
                        text = if (state.settings.enableTun) "TUN" else ":${state.settings.mixedPort}",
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
                    text = tr("Профиль подписки не добавлен", "No subscription profile"),
                    fontSize = 14.sp,
                    color = c.mutedForeground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                QzyriumFocusableChip(
                    label = tr("Добавить профиль", "Add Profile"),
                    active = true,
                    icon = Icons.Rounded.QrCode2,
                    onClick = { onNavigate(NavDestination.PROFILES) },
                    modifier = Modifier.fillMaxWidth(),
                )
            }
        }
    }
}

@Composable
private fun CollapsedTrafficSpeedText() {
    val c = LocalQzyriumColors.current
    val traffic by VpnIpcClient.traffic.collectAsStateWithLifecycle()
    Text(
        text = "· ↓ ${formatSpeed(traffic.down)} ↑ ${formatSpeed(traffic.up)}",
        fontSize = 13.sp,
        fontFamily = FontFamily.Monospace,
        color = c.mutedForeground,
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
    )
}

@Composable
private fun SessionTrafficColumns(running: Boolean) {
    val traffic by VpnIpcClient.traffic.collectAsStateWithLifecycle()
    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        TrafficColumn(
            isDownload = true,
            label = tr("Загрузка", "Download"),
            totalText = formatBytes(if (running) traffic.sessionDownload else 0L),
            speedText = formatSpeed(if (running) traffic.down else 0L),
            modifier = Modifier.weight(1f),
        )
        TrafficColumn(
            isDownload = false,
            label = tr("Отдача", "Upload"),
            totalText = formatBytes(if (running) traffic.sessionUpload else 0L),
            speedText = formatSpeed(if (running) traffic.up else 0L),
            modifier = Modifier.weight(1f),
        )
    }
}

@Composable
private fun TvHeroTrafficStats(connected: Boolean) {
    val c = LocalQzyriumColors.current
    val traffic by VpnIpcClient.traffic.collectAsStateWithLifecycle()
    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = "↓ ${formatBytes(if (connected) traffic.sessionDownload else 0L)}",
                fontSize = 16.sp,
                fontWeight = FontWeight.Medium,
                color = c.foreground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                text = formatSpeed(if (connected) traffic.down else 0L),
                fontSize = 13.sp,
                color = c.mutedForeground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = "↑ ${formatBytes(if (connected) traffic.sessionUpload else 0L)}",
                fontSize = 16.sp,
                fontWeight = FontWeight.Medium,
                color = c.foreground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                text = formatSpeed(if (connected) traffic.up else 0L),
                fontSize = 13.sp,
                color = c.mutedForeground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

@Composable
private fun TrafficColumn(
    isDownload: Boolean,
    label: String,
    totalText: String,
    speedText: String,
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
            fontSize = 19.sp,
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
    val bgColor = if (focused) mixColor(c.primary, 0.14f, c.secondary) else c.secondary
    val borderColor = if (focused) c.primary else c.border

    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(12.dp))
            .background(bgColor)
            .border(1.dp, borderColor, RoundedCornerShape(12.dp))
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

/**
 * 10-foot Living-Room Android TV Dashboard designed specifically for 16:9 TV screens (`960x540dp`)
 * and D-Pad remote navigation: zero clipping, zero scrolling, every action 1 D-Pad step away.
 */
@Composable
private fun TvDashboardLayout(
    state: QzyriumUiState,
    connected: Boolean,
    selectedNodeName: String?,
    selectedNodeDelay: Int?,
    powerFocusRequester: FocusRequester,
    onToggleVpn: () -> Unit,
    onSelectMode: (RoutingMode) -> Unit,
    onNavigate: (NavDestination) -> Unit,
    onOpenTvImport: () -> Unit,
) {
    val c = LocalQzyriumColors.current
    val isRu = LocalIsRussian.current
    val switching = state.vpn.state == VpnConnectionState.CONNECTING
    val isError = state.vpn.state == VpnConnectionState.ERROR
    val statusLabel = when (state.vpn.state) {
        VpnConnectionState.CONNECTING -> tr("Подключение…", "Connecting…")
        VpnConnectionState.ERROR -> state.vpn.errorMessage?.let { NativeCore.localizeCoreError(it, isRu) }
            ?: tr("Ошибка подключения", "Connection error")
        VpnConnectionState.CONNECTED -> tr("Защищено", "Connected")
        VpnConnectionState.DISCONNECTED -> tr("Отключено", "Disconnected")
    }
    val statusColor = when {
        switching || connected -> c.primary
        isError -> c.destructive
        else -> c.mutedForeground
    }
    val mode = state.settings.mode
    val isGlobal = mode == RoutingMode.GLOBAL
    val modeSubtitle = when (mode) {
        RoutingMode.GLOBAL -> tr("Глобальный", "Global")
        RoutingMode.DIRECT -> tr("Напрямую", "Direct")
        RoutingMode.RULE -> tr("По правилам", "Rule mode")
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(horizontal = 24.dp, vertical = 14.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        // Clean Top Header Bar (no control instruction text!)
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            SectionTitle(title = tr("Обзор", "Overview"))
            Row(
                modifier = Modifier
                    .clip(RoundedCornerShape(8.dp))
                    .background(c.card)
                    .border(1.dp, c.border, RoundedCornerShape(8.dp))
                    .padding(horizontal = 10.dp, vertical = 5.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                val activeProfile = state.activeProfile
                if (activeProfile != null) {
                    ProfileAvatar(
                        logo = activeProfile.logo,
                        isRemote = !activeProfile.url.isNullOrBlank(),
                        size = 16.dp,
                    )
                } else {
                    Icon(
                        painter = painterResource(id = R.drawable.ic_tabler_files),
                        contentDescription = null,
                        tint = c.mutedForeground,
                        modifier = Modifier.size(14.dp),
                    )
                }
                Text(
                    text = activeProfile?.name ?: tr("Нет профиля", "No profile"),
                    fontSize = 14.sp,
                    color = if (activeProfile != null) c.primary else c.mutedForeground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }

        // Main 16:9 2-Column Living-Room Grid (fits 100% without scrolling!)
        Row(
            modifier = Modifier
                .weight(1f)
                .fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(18.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            // Left Hero: Clean 3D Globe
            Box(
                modifier = Modifier
                    .weight(0.45f)
                    .fillMaxHeight(),
                contentAlignment = Alignment.Center,
            ) {
                QzyriumGlobe(
                    connected = connected,
                    globeLocations = state.globeLocations,
                    interactive = false,
                    autoRotate = true,
                    modifier = Modifier.fillMaxSize(),
                )
            }

            // Right Cockpit: Hero Horizontal Power Card + 2x2 Big TV Remote Tiles
            Column(
                modifier = Modifier
                    .weight(0.55f)
                    .fillMaxHeight()
                    .verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(12.dp, Alignment.CenterVertically),
            ) {
                // Hero Connect Card (Horizontal layout so it never clips on 540dp TV screens)
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(16.dp))
                        .background(c.card)
                        .padding(horizontal = 20.dp, vertical = 16.dp),
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(20.dp),
                    ) {
                        DesktopPowerButton(
                            state = state.vpn.state,
                            onClick = onToggleVpn,
                            size = 112.dp,
                            modifier = Modifier.focusRequester(powerFocusRequester),
                        )

                        Column(
                            modifier = Modifier.weight(1f),
                            verticalArrangement = Arrangement.spacedBy(4.dp),
                        ) {
                            Text(
                                text = statusLabel,
                                fontSize = 20.sp,
                                fontWeight = FontWeight.SemiBold,
                                color = statusColor,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            SessionDurationText(
                                connected = connected,
                                connectedSinceMs = state.vpn.connectedSinceMs,
                                fontSize = 26.sp,
                                inactiveAlpha = 0.25f,
                            )
                            Spacer(Modifier.height(4.dp))
                            TvHeroTrafficStats(connected = connected)
                        }
                    }

                    state.activeProfile?.usage?.let { usage ->
                        Spacer(Modifier.height(4.dp))
                        SubscriptionUsageBar(usage = usage)
                    }
                }

                // 2x2 Big TV Remote Action Tiles (each 1 D-Pad step away!)
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    TvQuickActionTile(
                        iconRes = R.drawable.ic_tabler_files,
                        title = if (state.activeProfile == null) {
                            tr("Импорт QR", "QR Import")
                        } else {
                            tr("Профили", "Profiles")
                        },
                        subtitle = state.activeProfile?.name ?: tr("С телефона по Wi-Fi", "From Phone Wi-Fi"),
                        highlight = state.activeProfile == null,
                        onClick = {
                            if (state.activeProfile == null) onOpenTvImport() else onNavigate(NavDestination.PROFILES)
                        },
                        modifier = Modifier.weight(1f),
                    )
                    TvQuickActionTile(
                        iconRes = R.drawable.ic_tabler_server_2,
                        title = tr("Серверы", "Proxies"),
                        subtitle = selectedNodeName ?: tr("Выбрать узел", "Choose server"),
                        badgeDelayMs = selectedNodeDelay,
                        highlight = false,
                        onClick = { onNavigate(NavDestination.PROXIES) },
                        modifier = Modifier.weight(1f),
                    )
                }

                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    TvQuickActionTile(
                        iconRes = if (isGlobal) R.drawable.ic_tabler_world else R.drawable.ic_tabler_route,
                        title = tr("Режим", "Routing"),
                        subtitle = modeSubtitle,
                        highlight = false,
                        onClick = {
                            val nextMode = when (mode) {
                                RoutingMode.RULE -> RoutingMode.GLOBAL
                                RoutingMode.GLOBAL -> RoutingMode.DIRECT
                                RoutingMode.DIRECT -> RoutingMode.RULE
                            }
                            onSelectMode(nextMode)
                        },
                        modifier = Modifier.weight(1f),
                    )
                    TvQuickActionTile(
                        iconRes = R.drawable.ic_tabler_settings,
                        title = tr("Туннель", "Tunnel"),
                        subtitle = if (state.settings.enableTun) "TUN · VPN" else "Proxy :${state.settings.mixedPort}",
                        highlight = false,
                        onClick = { onNavigate(NavDestination.SETTINGS) },
                        modifier = Modifier.weight(1f),
                    )
                }
            }
        }
    }
}

@Composable
private fun TvQuickActionTile(
    @DrawableRes iconRes: Int,
    title: String,
    subtitle: String,
    highlight: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    badgeDelayMs: Int? = null,
) {
    val c = LocalQzyriumColors.current
    QzyriumFocusableCard(
        modifier = modifier,
        selected = highlight,
        cornerRadius = 14.dp,
        contentPadding = 14.dp,
        onClick = onClick,
    ) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Icon(
                painter = painterResource(id = iconRes),
                contentDescription = null,
                tint = c.primary,
                modifier = Modifier.size(20.dp),
            )
            Column(modifier = Modifier.weight(1f)) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Text(
                        text = title,
                        fontSize = 16.sp,
                        fontWeight = FontWeight.SemiBold,
                        color = c.foreground,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f, fill = false),
                    )
                    if (badgeDelayMs != null) {
                        DelayBadge(delayMs = badgeDelayMs)
                    }
                }
                Spacer(Modifier.height(2.dp))
                Text(
                    text = subtitle,
                    fontSize = 14.sp,
                    color = if (highlight) c.primary else c.mutedForeground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}
