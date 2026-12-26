package com.qzyrium.vpn.ui.screens

import androidx.annotation.DrawableRes
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.qzyrium.vpn.R
import com.qzyrium.vpn.data.NavDestination
import com.qzyrium.vpn.data.RoutingMode
import com.qzyrium.vpn.data.formatBytes
import com.qzyrium.vpn.data.formatSpeed
import com.qzyrium.vpn.ui.components.DelayBadge
import com.qzyrium.vpn.ui.components.DesktopPowerButton
import com.qzyrium.vpn.ui.components.ProfileAvatar
import com.qzyrium.vpn.ui.components.QzyriumFocusableCard
import com.qzyrium.vpn.ui.components.QzyriumGlobe
import com.qzyrium.vpn.ui.components.SectionTitle
import com.qzyrium.vpn.ui.components.SubscriptionUsageBar
import com.qzyrium.vpn.ui.components.tourTarget
import com.qzyrium.vpn.ui.theme.LocalIsRussian
import com.qzyrium.vpn.data.VpnConnectionState
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.VpnStatusStyle
import com.qzyrium.vpn.ui.theme.cardBorderColor
import com.qzyrium.vpn.ui.theme.vpnStatusPresentation
import com.qzyrium.vpn.vpn.VpnIpcClient
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.launch
import com.qzyrium.vpn.ui.theme.resStr

private const val TV_GLOBE_IDLE_TIMEOUT_MS = 60_000L

/**
 * 10-foot Living-Room Android TV Dashboard designed specifically for 16:9 TV screens (`960x540dp`)
 * and D-Pad remote navigation: zero clipping, zero scrolling, every action 1 D-Pad step away.
 */
@Composable
internal fun TvDashboardLayout(
    slice: DashboardUiSlice,
    powerFocusRequester: FocusRequester,
    powerPreviewActive: Boolean,
    onPowerPreviewChanged: (Boolean) -> Unit,
    onToggleVpn: () -> Unit,
    onSelectMode: (RoutingMode) -> Unit,
    onNavigate: (NavDestination) -> Unit,
    onOpenTvImport: () -> Unit,
) {
    val c = LocalQzyriumColors.current
    val connected = slice.connected
    val status = vpnStatusPresentation(
        state = slice.vpnState,
        style = VpnStatusStyle.TV_HERO,
        errorMessage = slice.vpnErrorMessage,
    )
    val statusLabel = status.label
    val statusColor = status.color
    val mode = slice.routingMode
    val isGlobal = mode == RoutingMode.GLOBAL
    val modeSubtitle = when (mode) {
        RoutingMode.GLOBAL -> resStr(R.string.adaptive_global)
        RoutingMode.DIRECT -> resStr(R.string.dashboard_tv_layout_direct)
        RoutingMode.RULE -> resStr(R.string.dashboard_tv_layout_rule_mode)
    }

    // Pause TV globe auto-rotation when VPN is disconnected or after 60s of remote inactivity
    // so low-end Android TV sticks do not continuously render 30 FPS idle frames.
    val tvActivityFlow = remember { MutableSharedFlow<Unit>(extraBufferCapacity = 1) }
    var globeAutoRotateActive by remember { mutableStateOf(connected) }
    LaunchedEffect(connected, slice.globeLocations.routes) {
        if (!connected) {
            globeAutoRotateActive = false
            return@LaunchedEffect
        }
        globeAutoRotateActive = true
        var idleJob = launch {
            delay(TV_GLOBE_IDLE_TIMEOUT_MS)
            globeAutoRotateActive = false
        }
        tvActivityFlow.collect {
            globeAutoRotateActive = true
            idleJob.cancel()
            idleJob = launch {
                delay(TV_GLOBE_IDLE_TIMEOUT_MS)
                globeAutoRotateActive = false
            }
        }
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .onPreviewKeyEvent { event ->
                if (connected && event.type == KeyEventType.KeyDown) {
                    tvActivityFlow.tryEmit(Unit)
                }
                false
            }
            .padding(horizontal = 24.dp, vertical = 14.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        // Clean Top Header Bar (no control instruction text!)
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            SectionTitle(title = resStr(R.string.dashboard_overview))
            Row(
                modifier = Modifier
                    .clip(RoundedCornerShape(8.dp))
                    .background(c.card)
                    .border(1.dp, cardBorderColor(c), RoundedCornerShape(8.dp))
                    .padding(horizontal = 10.dp, vertical = 5.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                val activeProfile = slice.activeProfile
                if (activeProfile != null) {
                    ProfileAvatar(
                        logo = activeProfile.logo,
                        isRemote = !activeProfile.url.isNullOrBlank(),
                        size = 16.dp,
                        proxyPort = slice.proxyPort,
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
                    text = activeProfile?.name ?: resStr(R.string.dashboard_tv_layout_no_profile),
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
                    globeLocations = slice.globeLocations,
                    interactive = false,
                    autoRotate = globeAutoRotateActive,
                    twinkleEnabled = slice.globeTwinkle,
                    powerPreviewActive = powerPreviewActive,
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
                            state = slice.vpnState,
                            onClick = onToggleVpn,
                            modifier = Modifier.tourTarget("connect"),
                            size = 112.dp,
                            focusRequester = powerFocusRequester,
                            onInteractionPreviewChanged = onPowerPreviewChanged,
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
                                maxLines = if (slice.vpnState == VpnConnectionState.ERROR) 3 else 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            SessionDurationText(
                                connected = connected,
                                connectedSinceMs = slice.vpnConnectedSinceMs,
                                fontSize = 26.sp,
                                inactiveAlpha = 0.25f,
                            )
                            Spacer(Modifier.height(4.dp))
                            TvHeroTrafficStats(connected = connected)
                        }
                    }

                    slice.activeProfile?.usage?.let { usage ->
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
                        title = if (slice.activeProfile == null) {
                            resStr(R.string.dashboard_tv_layout_qr_import)
                        } else {
                            resStr(R.string.dashboard_tv_layout_profiles)
                        },
                        subtitle = slice.activeProfile?.name ?: resStr(R.string.dashboard_tv_layout_from_phone_wi_fi),
                        highlight = slice.activeProfile == null,
                        onClick = {
                            if (slice.activeProfile == null) onOpenTvImport() else onNavigate(NavDestination.PROFILES)
                        },
                        modifier = Modifier.weight(1f),
                    )
                    TvQuickActionTile(
                        iconRes = R.drawable.ic_tabler_server_2,
                        title = resStr(R.string.dashboard_tv_layout_proxies),
                        subtitle = slice.selectedNodeName ?: resStr(R.string.dashboard_tv_layout_choose_server),
                        badgeDelayMs = slice.selectedNodeDelay,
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
                        title = resStr(R.string.dashboard_tv_layout_routing),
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
                        modifier = Modifier.weight(1f).tourTarget("routing"),
                    )
                    TvQuickActionTile(
                        iconRes = R.drawable.ic_tabler_settings,
                        title = resStr(R.string.dashboard_tv_layout_tunnel),
                        subtitle = if (slice.enableTun) "TUN · VPN" else "${resStr(R.string.settings_routing_proxy)} :${slice.mixedPort}",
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
private fun TvHeroTrafficStats(connected: Boolean) {
    val c = LocalQzyriumColors.current
    val isRu = LocalIsRussian.current
    val traffic by VpnIpcClient.traffic.collectAsStateWithLifecycle()
    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = "↓ ${formatBytes(if (connected) traffic.sessionDownload else 0L, isRu = isRu)}",
                fontSize = 16.sp,
                fontWeight = FontWeight.Medium,
                color = c.foreground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                text = formatSpeed(if (connected) traffic.down else 0L, isRu = isRu),
                fontSize = 13.sp,
                color = c.mutedForeground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = "↑ ${formatBytes(if (connected) traffic.sessionUpload else 0L, isRu = isRu)}",
                fontSize = 16.sp,
                fontWeight = FontWeight.Medium,
                color = c.foreground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                text = formatSpeed(if (connected) traffic.up else 0L, isRu = isRu),
                fontSize = 13.sp,
                color = c.mutedForeground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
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
