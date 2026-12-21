package com.qzyrium.vpn.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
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
import com.qzyrium.vpn.ui.theme.tr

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
    onGlobeVisibilityChanged: (Boolean) -> Unit = {},
) {
    DisposableEffect(Unit) {
        onGlobeVisibilityChanged(true)
        onDispose {
            onGlobeVisibilityChanged(false)
        }
    }

    // Isolate DashboardScreenContent from unrelated 1-second connection/log/rules ticks in QzyriumUiState.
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
        state.globeLocations,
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
            globeLocations = state.globeLocations,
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

    LaunchedEffect(deviceClass) {
        if (deviceClass == UiDeviceClass.TV) {
            runCatching { powerFocusRequester.requestFocus() }
        }
    }

    if (isTv) {
        TvDashboardLayout(
            slice = slice,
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
                slice.activeProfile?.let { prof ->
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
                        connected = slice.connected,
                        globeLocations = slice.globeLocations,
                        interactive = true,
                        autoRotate = false,
                        twinkleEnabled = slice.globeTwinkle,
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
                        slice = slice,
                        powerFocusRequester = powerFocusRequester,
                        onToggleVpn = onToggleVpn,
                        onNavigate = onNavigate,
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
            }
        }
    } else {
        PhoneDashboardSheetLayout(
            slice = slice,
            powerFocusRequester = powerFocusRequester,
            onToggleVpn = onToggleVpn,
            onNavigate = onNavigate,
            onSetSheetCollapsed = onSetSheetCollapsed,
        )
    }
}
