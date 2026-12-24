package com.qzyrium.vpn.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.qzyrium.vpn.data.GlobeLocations
import com.qzyrium.vpn.data.NavDestination
import com.qzyrium.vpn.data.ProfileItem
import com.qzyrium.vpn.data.RoutingMode
import com.qzyrium.vpn.data.VpnConnectionState
import com.qzyrium.vpn.ui.QzyriumUiState
import com.qzyrium.vpn.ui.components.ProfileAvatar
import com.qzyrium.vpn.ui.components.QzyriumGlobe
import com.qzyrium.vpn.ui.components.SectionTitle
import com.qzyrium.vpn.ui.theme.LocalDeviceClass
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.UiDeviceClass
import com.qzyrium.vpn.ui.theme.cardBorderColor
import com.qzyrium.vpn.R
import com.qzyrium.vpn.ui.theme.resStr
import kotlinx.coroutines.flow.StateFlow

@Immutable
internal data class DashboardUiSlice(
    val vpnState: VpnConnectionState,
    val vpnConnectedSinceMs: Long?,
    val vpnErrorMessage: String?,
    val routingMode: RoutingMode,
    val enableTun: Boolean,
    val mixedPort: Int,
    val dashboardSheetCollapsed: Boolean,
    val globeTwinkle: Boolean,
    val activeProfile: ProfileItem?,
    val globeLocations: GlobeLocations,
    val primaryGroupName: String,
    val primaryGroupIcon: String?,
    val selectedNodeName: String?,
    val selectedNodeIcon: String?,
    val selectedNodeDelay: Int?,
    val proxyPort: Int?,
) {
    val connected: Boolean get() = vpnState == VpnConnectionState.CONNECTED
}

/**
 * Dashboard ported 1-to-1 from Desktop `crates/qzyrium-gpui/src/pages/dashboard/mod.rs`:
 * - Widescreen Tablet: Full-bleed edge-to-edge 3D Dotted Globe + floating heading + right
 *   floating Control Panel Card (`304dp`) + interactive bottom route pills.
 * - Android TV: 10-foot 2-column living-room cockpit with focus-driven globe preview.
 * - Phone: Full-bleed 3D Globe with pinch-to-zoom + interactive route strip + draggable spring sheet.
 */
@Composable
fun DashboardScreen(
    state: QzyriumUiState,
    globeLocationsFlow: StateFlow<GlobeLocations>,
    onToggleVpn: () -> Unit,
    onSelectMode: (RoutingMode) -> Unit,
    onNavigate: (NavDestination) -> Unit,
    onSetSheetCollapsed: (Boolean) -> Unit,
    onOpenTvImport: () -> Unit,
    onGlobeVisibilityChanged: (Boolean) -> Unit = {},
) {
    DisposableEffect(Unit) {
        onGlobeVisibilityChanged(true)
        onDispose {
            onGlobeVisibilityChanged(false)
        }
    }

    // Isolate DashboardScreenContent from unrelated 1-second connection/log/rules ticks in QzyriumUiState.
    val globeLocations by globeLocationsFlow.collectAsStateWithLifecycle()
    val activeProfile = state.activeProfile
    val connected = state.vpn.state == VpnConnectionState.CONNECTED
    val primaryGroup = remember(state.proxyGroups) { state.primaryProxyGroup() }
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

    val slice = remember(
        state.vpn.state,
        state.vpn.connectedSinceMs,
        state.vpn.errorMessage,
        state.settings.mode,
        state.settings.enableTun,
        state.settings.mixedPort,
        state.settings.dashboardSheetCollapsed,
        state.settings.globeTwinkle,
        activeProfile,
        globeLocations,
        primaryGroup?.name,
        primaryGroupIcon,
        selectedNodeName,
        selectedNodeIcon,
        selectedNodeDelay,
        proxyPort,
    ) {
        DashboardUiSlice(
            vpnState = state.vpn.state,
            vpnConnectedSinceMs = state.vpn.connectedSinceMs,
            vpnErrorMessage = state.vpn.errorMessage,
            routingMode = state.settings.mode,
            enableTun = state.settings.enableTun,
            mixedPort = state.settings.mixedPort,
            dashboardSheetCollapsed = state.settings.dashboardSheetCollapsed,
            globeTwinkle = state.settings.globeTwinkle,
            activeProfile = activeProfile,
            globeLocations = globeLocations,
            primaryGroupName = primaryGroup?.name.orEmpty(),
            primaryGroupIcon = primaryGroupIcon,
            selectedNodeName = selectedNodeName,
            selectedNodeIcon = selectedNodeIcon,
            selectedNodeDelay = selectedNodeDelay,
            proxyPort = proxyPort,
        )
    }

    DashboardScreenContent(
        slice = slice,
        onToggleVpn = onToggleVpn,
        onSelectMode = onSelectMode,
        onNavigate = onNavigate,
        onSetSheetCollapsed = onSetSheetCollapsed,
        onOpenTvImport = onOpenTvImport,
    )
}

@Composable
private fun DashboardScreenContent(
    slice: DashboardUiSlice,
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

    var highlightedRouteId by remember { mutableStateOf<String?>(null) }
    var powerPreviewActive by remember { mutableStateOf(false) }

    LaunchedEffect(slice.connected, slice.globeLocations.routes) {
        if (!slice.connected) {
            highlightedRouteId = null
        } else if (highlightedRouteId != null && slice.globeLocations.routes.none { it.id == highlightedRouteId }) {
            highlightedRouteId = null
        }
    }

    val toggleHighlightRoute: (String) -> Unit = { routeId ->
        highlightedRouteId = if (highlightedRouteId == routeId) null else routeId
    }

    LaunchedEffect(deviceClass) {
        if (deviceClass == UiDeviceClass.TV) {
            runCatching { powerFocusRequester.requestFocus() }
        }
    }

    if (isTv) {
        TvDashboardLayout(
            slice = slice,
            powerFocusRequester = powerFocusRequester,
            powerPreviewActive = powerPreviewActive,
            onPowerPreviewChanged = { powerPreviewActive = it },
            onToggleVpn = onToggleVpn,
            onSelectMode = onSelectMode,
            onNavigate = onNavigate,
            onOpenTvImport = onOpenTvImport,
        )
    } else if (isWide) {
        val hasRoutes = slice.globeLocations.routes.isNotEmpty() || slice.globeLocations.pendingNodes.isNotEmpty()
        val noteText = globeStatusNoteText(slice.globeLocations.statusNote)

        // Full-bleed edge-to-edge globe layout matching Desktop `dashboard/mod.rs` (`b7f4642`).
        // Fall back to stacked phone sheet when portrait tablet / foldable / split-screen is narrow.
        BoxWithConstraints(
            modifier = Modifier
                .fillMaxSize()
                .clipToBounds(),
        ) {
            if (maxWidth < 680.dp) {
                PhoneDashboardSheetLayout(
                    slice = slice,
                    powerFocusRequester = powerFocusRequester,
                    highlightedRouteId = highlightedRouteId,
                    powerPreviewActive = powerPreviewActive,
                    onToggleHighlightRoute = toggleHighlightRoute,
                    onPowerPreviewChanged = { powerPreviewActive = it },
                    onToggleVpn = onToggleVpn,
                    onNavigate = onNavigate,
                    onSetSheetCollapsed = onSetSheetCollapsed,
                )
            } else {
                val panelWidth = (maxWidth * 0.34f).coerceIn(268.dp, 312.dp)
                val reservedEnd = panelWidth + 20.dp

                QzyriumGlobe(
                    connected = slice.connected,
                    globeLocations = slice.globeLocations,
                    interactive = true,
                    autoRotate = false,
                    twinkleEnabled = slice.globeTwinkle,
                    highlightedRouteId = highlightedRouteId,
                    powerPreviewActive = powerPreviewActive,
                    reservedEndDp = reservedEnd,
                    reservedTopDp = 56.dp,
                    reservedBottomDp = 16.dp,
                    modifier = Modifier.fillMaxSize(),
                )

                // Floating header over the globe
                Row(
                    modifier = Modifier
                        .align(Alignment.TopStart)
                        .fillMaxWidth()
                        .padding(horizontal = 20.dp, vertical = 14.dp),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    SectionTitle(
                        title = resStr(R.string.dashboard_overview),
                        modifier = Modifier.weight(1f, fill = false).padding(end = 12.dp),
                    )
                    slice.activeProfile?.let { prof ->
                        val chipShape = RoundedCornerShape(10.dp)
                        Row(
                            modifier = Modifier
                                .widthIn(max = 220.dp)
                                .clip(chipShape)
                                .background(c.card.copy(alpha = 0.92f))
                                .border(1.dp, cardBorderColor(c), chipShape)
                                .clickable { onNavigate(NavDestination.PROFILES) }
                                .padding(horizontal = 10.dp, vertical = 5.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            ProfileAvatar(
                                logo = prof.logo,
                                isRemote = !prof.url.isNullOrBlank(),
                                size = 16.dp,
                                proxyPort = slice.proxyPort,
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

                // Bottom-center route pills in the unobstructed left globe area
                if (slice.connected && hasRoutes) {
                    Box(
                        modifier = Modifier
                            .align(Alignment.BottomCenter)
                            .fillMaxWidth()
                            .padding(start = 16.dp, end = reservedEnd, bottom = 12.dp),
                        contentAlignment = Alignment.Center,
                    ) {
                        GlobeRoutesFooter(
                            routes = slice.globeLocations.routes,
                            pendingNodes = slice.globeLocations.pendingNodes,
                            highlightedRouteId = highlightedRouteId,
                            onToggleRoute = toggleHighlightRoute,
                            horizontal = false,
                        )
                    }
                }

                // Right floating Control Panel Card + quiet status note underneath
                Box(
                    modifier = Modifier
                        .align(Alignment.CenterEnd)
                        .width(reservedEnd)
                        .fillMaxHeight()
                        .padding(end = 20.dp, top = 56.dp, bottom = 12.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    Column(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalAlignment = Alignment.CenterHorizontally,
                    ) {
                        DesktopControlPanelCard(
                            slice = slice,
                            powerFocusRequester = powerFocusRequester,
                            onToggleVpn = onToggleVpn,
                            onNavigate = onNavigate,
                            onPowerPreviewChanged = { powerPreviewActive = it },
                            modifier = Modifier
                                .weight(1f, fill = false)
                                .fillMaxWidth(),
                        )
                        if (!noteText.isNullOrBlank()) {
                            Text(
                                text = noteText,
                                fontSize = 11.sp,
                                lineHeight = 15.sp,
                                color = c.mutedForeground,
                                textAlign = TextAlign.Center,
                                maxLines = 2,
                                overflow = TextOverflow.Ellipsis,
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .heightIn(min = 24.dp)
                                    .padding(top = 6.dp, start = 8.dp, end = 8.dp),
                            )
                        }
                    }
                }
            }
        }
    } else {
        PhoneDashboardSheetLayout(
            slice = slice,
            powerFocusRequester = powerFocusRequester,
            highlightedRouteId = highlightedRouteId,
            powerPreviewActive = powerPreviewActive,
            onToggleHighlightRoute = toggleHighlightRoute,
            onPowerPreviewChanged = { powerPreviewActive = it },
            onToggleVpn = onToggleVpn,
            onNavigate = onNavigate,
            onSetSheetCollapsed = onSetSheetCollapsed,
        )
    }
}
