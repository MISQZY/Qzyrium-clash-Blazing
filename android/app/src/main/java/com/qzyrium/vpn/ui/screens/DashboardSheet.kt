package com.qzyrium.vpn.ui.screens

import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animate
import androidx.compose.animation.core.spring
import androidx.compose.foundation.background
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.Velocity
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.qzyrium.vpn.data.NavDestination
import com.qzyrium.vpn.data.formatSpeed
import com.qzyrium.vpn.ui.components.DesktopPowerButton
import com.qzyrium.vpn.ui.components.ProfileAvatar
import com.qzyrium.vpn.ui.components.QzyriumGlobe
import com.qzyrium.vpn.ui.components.tourTarget
import com.qzyrium.vpn.ui.theme.LocalIsRussian
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.VpnStatusStyle
import com.qzyrium.vpn.ui.theme.cardBorderColor
import com.qzyrium.vpn.ui.theme.phoneBottomBarBg
import com.qzyrium.vpn.ui.theme.vpnStatusPresentation
import com.qzyrium.vpn.vpn.VpnIpcClient
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlin.math.abs
import kotlin.math.roundToInt
import com.qzyrium.vpn.R
import com.qzyrium.vpn.ui.theme.resStr

/**
 * Phone Dashboard layout: zero-layout-pass GPU-driven 3D Globe + silky spring bottom control sheet.
 * Drag progress updates synchronously via a single [mutableFloatStateOf] with zero coroutine
 * allocations per pointer-move event.
 */
@OptIn(ExperimentalComposeUiApi::class)
@Composable
internal fun PhoneDashboardSheetLayout(
    slice: DashboardUiSlice,
    powerFocusRequester: FocusRequester,
    highlightedRouteId: String?,
    powerPreviewActive: Boolean,
    onToggleHighlightRoute: (String) -> Unit,
    onPowerPreviewChanged: (Boolean) -> Unit,
    onToggleVpn: () -> Unit,
    onNavigate: (NavDestination) -> Unit,
    onSetSheetCollapsed: (Boolean) -> Unit,
) {
    val c = LocalQzyriumColors.current
    BoxWithConstraints(
        modifier = Modifier
            .fillMaxSize()
            .clipToBounds(),
    ) {
        val totalHeight = maxHeight
        val minPanelHeight = 126.dp.coerceAtMost((totalHeight * 0.45f).coerceAtLeast(104.dp))
        val maxAllowedHeight = (totalHeight * 0.78f)
            .coerceAtLeast(minPanelHeight)
            .coerceAtMost(580.dp)

        val density = LocalDensity.current
        val minPanelHeightPx = with(density) { minPanelHeight.toPx() }
        val fallbackMaxPx = with(density) { maxAllowedHeight.toPx() }
        var sheetHeightPx by remember { mutableFloatStateOf(0f) }
        val travelPx = ((if (sheetHeightPx > 0f) sheetHeightPx else fallbackMaxPx) - minPanelHeightPx)
            .coerceAtLeast(1f)
        val scope = rememberCoroutineScope()

        val panelExpanded = !slice.dashboardSheetCollapsed
        val currentPanelExpanded by rememberUpdatedState(panelExpanded)
        // 0f = collapsed, 1f = expanded; synchronous state avoids launching a coroutine per pointer event
        val sheetProgress = remember { mutableFloatStateOf(if (panelExpanded) 1f else 0f) }
        var settleJob by remember { mutableStateOf<Job?>(null) }
        var userDragging by remember { mutableStateOf(false) }
        var dragStartedExpanded by remember { mutableStateOf(panelExpanded) }
        val sheetSpring = remember {
            spring<Float>(
                dampingRatio = Spring.DampingRatioNoBouncy,
                stiffness = Spring.StiffnessMediumLow,
            )
        }

        val cancelSettleAnimation: () -> Unit = {
            if (settleJob?.isActive == true) {
                settleJob?.cancel()
                settleJob = null
            }
        }

        val animateSheetTo: (Boolean, Float) -> Unit = { expand, initialVel ->
            onSetSheetCollapsed(!expand)
            cancelSettleAnimation()
            val target = if (expand) 1f else 0f
            settleJob = scope.launch {
                animate(
                    initialValue = sheetProgress.floatValue,
                    targetValue = target,
                    initialVelocity = initialVel.coerceIn(-4f, 4f),
                    animationSpec = sheetSpring,
                ) { value, _ ->
                    sheetProgress.floatValue = value
                }
            }
        }

        LaunchedEffect(panelExpanded) {
            val target = if (panelExpanded) 1f else 0f
            if (!userDragging && settleJob?.isActive != true && abs(sheetProgress.floatValue - target) > 0.001f) {
                animate(
                    initialValue = sheetProgress.floatValue,
                    targetValue = target,
                    animationSpec = sheetSpring,
                ) { value, _ ->
                    sheetProgress.floatValue = value
                }
            }
        }

        // Full-bleed 3D Globe so deep pinch-to-zoom expands seamlessly behind the bottom sheet.
        // Keep reservedBottomDp constant so the planet never shifts when routes appear/disappear.
        QzyriumGlobe(
            connected = slice.connected,
            globeLocations = slice.globeLocations,
            interactive = true,
            autoRotate = false,
            twinkleEnabled = slice.globeTwinkle,
            highlightedRouteId = highlightedRouteId,
            powerPreviewActive = powerPreviewActive,
            reservedBottomDp = minPanelHeight,
            modifier = Modifier.fillMaxSize(),
        )

        val isCollapsedLayerVisible by remember {
            derivedStateOf { sheetProgress.floatValue < 0.45f }
        }
        val isExpandedLayerActive by remember {
            derivedStateOf { sheetProgress.floatValue > 0.02f }
        }
        val bodyScrollState = rememberScrollState()
        LaunchedEffect(isExpandedLayerActive) {
            if (!isExpandedLayerActive && bodyScrollState.value > 0) {
                bodyScrollState.scrollTo(0)
            }
        }

        // Vertical globe route cards (matching Desktop globe_footer.rs) floating above the collapsed sheet
        val hasRoutes = slice.globeLocations.routes.isNotEmpty() || slice.globeLocations.pendingNodes.isNotEmpty()
        val noteText = globeStatusNoteText(slice.globeLocations.statusNote)
        if (isCollapsedLayerVisible && (slice.connected && hasRoutes || !noteText.isNullOrBlank())) {
            Box(
                modifier = Modifier
                    .align(Alignment.BottomCenter)
                    .fillMaxWidth()
                    .padding(start = 12.dp, end = 12.dp, bottom = minPanelHeight + 8.dp)
                    .graphicsLayer {
                        val p = sheetProgress.floatValue
                        alpha = (1f - p * 2.2f).coerceIn(0f, 1f)
                    },
                contentAlignment = Alignment.Center,
            ) {
                if (slice.connected && hasRoutes) {
                    GlobeRoutesFooter(
                        routes = slice.globeLocations.routes,
                        pendingNodes = slice.globeLocations.pendingNodes,
                        highlightedRouteId = highlightedRouteId,
                        onToggleRoute = onToggleHighlightRoute,
                        horizontal = false,
                    )
                } else if (!noteText.isNullOrBlank()) {
                    Text(
                        text = noteText,
                        fontSize = 11.sp,
                        color = c.mutedForeground,
                        textAlign = TextAlign.Center,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.padding(horizontal = 20.dp),
                    )
                }
            }
        }

        val settleSheet: (Float) -> Unit = { velY ->
            userDragging = false
            val velProgress = if (travelPx > 1f) -velY / travelPx else 0f
            val progress = sheetProgress.floatValue
            val nextExpanded = when {
                velProgress > 0.35f -> true
                velProgress < -0.35f -> false
                dragStartedExpanded -> progress > 0.65f
                else -> progress >= 0.35f
            }
            animateSheetTo(nextExpanded, velProgress)
        }
        val currentSettleSheet by rememberUpdatedState(settleSheet)

        // NestedScrollConnection lets the user pull the expanded sheet down from ANYWHERE inside
        // the card (as long as the inner body is at the top of scroll) — updates progress synchronously.
        val sheetNestedScroll = remember(travelPx, bodyScrollState) {
            object : NestedScrollConnection {
                override fun onPreScroll(available: Offset, source: NestedScrollSource): Offset {
                    if (source != NestedScrollSource.UserInput || travelPx <= 1f) return Offset.Zero
                    val dy = available.y
                    val cur = sheetProgress.floatValue
                    val shouldConsume = (cur < 0.999f && dy != 0f) ||
                        (cur >= 0.999f && dy > 0f && bodyScrollState.value == 0)
                    if (!shouldConsume) return Offset.Zero
                    if (!userDragging) {
                        cancelSettleAnimation()
                        userDragging = true
                        dragStartedExpanded = cur >= 0.5f || currentPanelExpanded
                    }
                    val next = (cur - dy / travelPx).coerceIn(0f, 1f)
                    val consumedY = (cur - next) * travelPx
                    sheetProgress.floatValue = next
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
                        val cur = sheetProgress.floatValue
                        if (!userDragging) {
                            cancelSettleAnimation()
                            userDragging = true
                            dragStartedExpanded = cur >= 0.5f || currentPanelExpanded
                        }
                        val next = (cur - dy / travelPx).coerceIn(0f, 1f)
                        val consumedY = (cur - next) * travelPx
                        sheetProgress.floatValue = next
                        return Offset(0f, consumedY)
                    }
                    return Offset.Zero
                }

                override suspend fun onPreFling(available: Velocity): Velocity {
                    val cur = sheetProgress.floatValue
                    val draggingSheet = userDragging ||
                        cur in 0.001f..0.999f ||
                        (cur >= 0.999f && bodyScrollState.value == 0 && available.y > 220f)
                    if (!draggingSheet) return Velocity.Zero
                    currentSettleSheet(available.y)
                    return Velocity(0f, available.y)
                }
            }
        }

        // Persistent draggable state on the always-mounted sheet Column — zero coroutine launch per move.
        val sheetDragState = rememberDraggableState { delta ->
            if (travelPx > 1f) {
                sheetProgress.floatValue = (sheetProgress.floatValue - delta / travelPx).coerceIn(0f, 1f)
            }
        }

        // Sheet measures to its exact intrinsic content height (bounded by maxAllowedHeight)
        // and moves via placement-only IntOffset (zero re-layout during drag!).
        // Full-width edge-to-edge with opaque surface and top-only contour stroke.
        val sheetShape = RoundedCornerShape(topStart = 24.dp, topEnd = 24.dp)
        val sheetCornerPx = with(density) { 24.dp.toPx() }
        val sheetStrokePx = with(density) { 1.dp.toPx() }
        val sheetBorderColor = cardBorderColor(c)
        val bottomBarBg = phoneBottomBarBg(c)
        val sheetBg = c.card
        Column(
            modifier = Modifier
                .align(Alignment.BottomCenter)
                .fillMaxWidth()
                .heightIn(min = minPanelHeight, max = maxAllowedHeight)
                .onSizeChanged { if (it.height > 0) sheetHeightPx = it.height.toFloat() }
                .offset { IntOffset(0, ((1f - sheetProgress.floatValue) * travelPx).roundToInt()) }
                .clip(sheetShape)
                .background(sheetBg)
                .drawWithCache {
                    val r = sheetCornerPx.coerceAtMost(size.width * 0.5f)
                    val halfStroke = sheetStrokePx * 0.5f
                    val borderPath = Path().apply {
                        moveTo(halfStroke, r)
                        arcTo(
                            rect = Rect(halfStroke, halfStroke, r * 2f - halfStroke, r * 2f - halfStroke),
                            startAngleDegrees = 180f,
                            sweepAngleDegrees = 90f,
                            forceMoveTo = false,
                        )
                        lineTo(size.width - r, halfStroke)
                        arcTo(
                            rect = Rect(
                                size.width - r * 2f + halfStroke,
                                halfStroke,
                                size.width - halfStroke,
                                r * 2f - halfStroke,
                            ),
                            startAngleDegrees = 270f,
                            sweepAngleDegrees = 90f,
                            forceMoveTo = false,
                        )
                    }
                    val borderStroke = Stroke(width = sheetStrokePx)
                    onDrawWithContent {
                        drawContent()
                        drawPath(
                            path = borderPath,
                            color = sheetBorderColor,
                            style = borderStroke,
                        )
                    }
                }
                .nestedScroll(sheetNestedScroll)
                .draggable(
                    state = sheetDragState,
                    orientation = Orientation.Vertical,
                    onDragStarted = {
                        cancelSettleAnimation()
                        userDragging = true
                        dragStartedExpanded = sheetProgress.floatValue >= 0.5f
                    },
                    onDragStopped = { velocity ->
                        settleSheet(velocity)
                    },
                ),
        ) {
            // Compact 30dp accessible drag/tap handle at top of sheet
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(30.dp)
                    .clickable { animateSheetTo(sheetProgress.floatValue < 0.5f, 0f) },
                contentAlignment = Alignment.Center,
            ) {
                Box(
                    modifier = Modifier
                        .width(44.dp)
                        .height(4.dp)
                        .clip(RoundedCornerShape(99.dp))
                        .background(c.mutedForeground.copy(alpha = 0.42f)),
                )
            }

            Box(
                modifier = Modifier
                    .weight(1f, fill = false)
                    .fillMaxWidth(),
            ) {
                // Keep expanded body mounted so the sheet sizes tightly to its exact content height.
                // Gate semantics, scrolling, and callbacks when collapsed, and release focus on collapse.
                val focusManager = LocalFocusManager.current
                LaunchedEffect(isExpandedLayerActive) {
                    if (!isExpandedLayerActive) {
                        focusManager.clearFocus(force = false)
                    }
                }
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .graphicsLayer {
                            val p = sheetProgress.floatValue
                            alpha = ((p - 0.16f) / 0.84f).coerceIn(0f, 1f)
                            translationY = (1f - p) * 18f * density.density
                        }
                        .then(if (!isExpandedLayerActive) Modifier.clearAndSetSemantics {} else Modifier)
                        .focusProperties {
                            enter = {
                                if (isExpandedLayerActive) FocusRequester.Default else FocusRequester.Cancel
                            }
                        }
                        .focusGroup(),
                ) {
                    DesktopControlPanelBody(
                        slice = slice,
                        powerFocusRequester = powerFocusRequester,
                        onToggleVpn = { if (isExpandedLayerActive) onToggleVpn() },
                        onNavigate = { dest -> if (isExpandedLayerActive) onNavigate(dest) },
                        compact = true,
                        liveMetricsActive = isExpandedLayerActive,
                        onPowerPreviewChanged = { preview ->
                            if (isExpandedLayerActive) onPowerPreviewChanged(preview)
                        },
                        modifier = Modifier
                            .fillMaxWidth()
                            .verticalScroll(bodyScrollState, enabled = isExpandedLayerActive),
                    )
                }

                // Collapsed bar sits at top of sheet and crossfades out smoothly on GPU
                if (isCollapsedLayerVisible) {
                    Box(
                        modifier = Modifier
                            .align(Alignment.TopCenter)
                            .fillMaxWidth()
                            .height((minPanelHeight - 30.dp).coerceAtLeast(68.dp))
                            .graphicsLayer {
                                val p = sheetProgress.floatValue
                                alpha = (1f - p * 2.4f).coerceIn(0f, 1f)
                                translationY = -p * 10f * density.density
                            },
                    ) {
                        CollapsedControlBar(
                            slice = slice,
                            onToggleVpn = onToggleVpn,
                            onExpand = { animateSheetTo(true, 0f) },
                            onPowerPreviewChanged = onPowerPreviewChanged,
                        )
                    }
                }
            }
        }

        // Smoothly feather the bottom of the sheet into the phone bottom navigation bar
        // in both collapsed and expanded positions.
        Box(
            modifier = Modifier
                .align(Alignment.BottomCenter)
                .fillMaxWidth()
                .height(14.dp)
                .background(
                    Brush.verticalGradient(
                        colors = listOf(Color.Transparent, bottomBarBg),
                    ),
                ),
        )
    }
}

@Composable
private fun CollapsedControlBar(
    slice: DashboardUiSlice,
    onToggleVpn: () -> Unit,
    onExpand: () -> Unit,
    onPowerPreviewChanged: (Boolean) -> Unit,
) {
    val c = LocalQzyriumColors.current
    val running = slice.connected
    val status = vpnStatusPresentation(
        state = slice.vpnState,
        style = VpnStatusStyle.DASHBOARD_COMPACT,
    )
    val statusLabel = status.label
    val statusColor = status.color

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
                        connectedSinceMs = slice.vpnConnectedSinceMs,
                        fontSize = 13.sp,
                    )
                    CollapsedTrafficSpeedText()
                }
            } else {
                val activeProfile = slice.activeProfile
                if (activeProfile != null) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(5.dp),
                    ) {
                        ProfileAvatar(
                            logo = activeProfile.logo,
                            isRemote = !activeProfile.url.isNullOrBlank(),
                            size = 16.dp,
                            proxyPort = slice.proxyPort,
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
                        text = resStr(R.string.dashboard_sheet_pull_up_for_details),
                        fontSize = 13.sp,
                        color = c.mutedForeground,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }

        DesktopPowerButton(
            state = slice.vpnState,
            onClick = onToggleVpn,
            modifier = if (slice.dashboardSheetCollapsed) Modifier.tourTarget("connect") else Modifier,
            size = 64.dp,
            onInteractionPreviewChanged = onPowerPreviewChanged,
        )
    }
}

@Composable
private fun CollapsedTrafficSpeedText() {
    val c = LocalQzyriumColors.current
    val isRu = LocalIsRussian.current
    val traffic by VpnIpcClient.traffic.collectAsStateWithLifecycle()
    Text(
        text = "· ↓ ${formatSpeed(traffic.down, isRu = isRu)} ↑ ${formatSpeed(traffic.up, isRu = isRu)}",
        fontSize = 13.sp,
        fontFamily = FontFamily.Monospace,
        color = c.mutedForeground,
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
    )
}
