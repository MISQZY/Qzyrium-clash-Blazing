package com.qzyrium.vpn.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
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
import com.qzyrium.vpn.data.NavDestination
import com.qzyrium.vpn.data.VpnConnectionState
import com.qzyrium.vpn.data.formatBytes
import com.qzyrium.vpn.data.formatDuration
import com.qzyrium.vpn.data.formatSpeed
import com.qzyrium.vpn.ui.QzyriumUiState
import com.qzyrium.vpn.ui.components.DelayBadge
import com.qzyrium.vpn.ui.components.DesktopPowerButton
import com.qzyrium.vpn.ui.components.ProfileAvatar
import com.qzyrium.vpn.ui.components.ProxyIconImage
import com.qzyrium.vpn.ui.components.QzyriumFocusableChip
import com.qzyrium.vpn.ui.components.SubscriptionUsageBar
import com.qzyrium.vpn.ui.components.dpadClickable
import com.qzyrium.vpn.ui.components.dpadFocusableSurface
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.VpnStatusStyle
import com.qzyrium.vpn.ui.theme.mixColor
import com.qzyrium.vpn.ui.theme.tr
import com.qzyrium.vpn.ui.theme.vpnStatusPresentation
import com.qzyrium.vpn.vpn.VpnIpcClient
import kotlinx.coroutines.delay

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
internal fun DesktopControlPanelCard(
    state: QzyriumUiState,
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
internal fun DesktopControlPanelBody(
    state: QzyriumUiState,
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
    val running = state.vpn.state == VpnConnectionState.CONNECTED
    val status = vpnStatusPresentation(
        state = state.vpn.state,
        style = VpnStatusStyle.DASHBOARD,
        errorMessage = state.vpn.errorMessage,
    )
    val statusLabel = status.label
    val statusColor = status.color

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

    Row(
        modifier = Modifier
            .fillMaxWidth()
            .dpadFocusableSurface(
                focused = focused,
                shape = RoundedCornerShape(12.dp),
                backgroundColor = c.secondary,
                focusedBackgroundColor = mixColor(c.primary, 0.14f, c.secondary),
                borderColor = c.border,
                focusedBorderColor = c.primary,
                borderWidth = 1.dp,
                focusedBorderWidth = 1.dp,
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
