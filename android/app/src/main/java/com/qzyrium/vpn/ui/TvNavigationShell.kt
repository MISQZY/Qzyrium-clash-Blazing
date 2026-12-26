package com.qzyrium.vpn.ui

import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.calculateEndPadding
import androidx.compose.foundation.layout.calculateStartPadding
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredWidth
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.material3.VerticalDivider
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.qzyrium.vpn.R
import com.qzyrium.vpn.data.NavDestination
import com.qzyrium.vpn.data.RoutingMode
import com.qzyrium.vpn.data.VpnConnectionState
import com.qzyrium.vpn.ui.components.DesktopRoutingToggle
import com.qzyrium.vpn.ui.components.VpnStatusDot
import com.qzyrium.vpn.ui.components.dpadClickable
import com.qzyrium.vpn.ui.components.dpadFocusableSurface
import com.qzyrium.vpn.ui.components.tourTarget
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.ScienceGothicFontFamily
import com.qzyrium.vpn.ui.theme.VpnStatusStyle
import com.qzyrium.vpn.ui.theme.dividerColor
import com.qzyrium.vpn.ui.theme.vpnStatusPresentation
import com.qzyrium.vpn.ui.theme.resStr

/**
 * Authentic Android TV Overlay Rail shell: content never jumps or reflows when the rail opens.
 */
@Composable
internal fun TvOverlayNavigationShell(
    state: QzyriumUiState,
    sidebarHasFocus: Boolean,
    sidebarFocusRequester: FocusRequester,
    onFocusStateChange: (Boolean) -> Unit,
    onSelect: (NavDestination) -> Unit,
    onSelectMode: (RoutingMode) -> Unit,
    contentBody: @Composable (Modifier) -> Unit,
) {
    val c = LocalQzyriumColors.current
    val focusManager = LocalFocusManager.current
    val layoutDir = LocalLayoutDirection.current
    val overscanH = if (state.settings.tvOverscanPadding) 28.dp else 0.dp
    val overscanV = if (state.settings.tvOverscanPadding) 16.dp else 0.dp
    val safePadding = WindowInsets.safeDrawing.asPaddingValues()
    val startInset = maxOf(overscanH, safePadding.calculateStartPadding(layoutDir))
    val endInset = maxOf(overscanH, safePadding.calculateEndPadding(layoutDir))
    val topInset = maxOf(overscanV, safePadding.calculateTopPadding())
    val bottomInset = maxOf(overscanV, safePadding.calculateBottomPadding())
    val railCollapsedWidth = 68.dp + startInset
    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(c.background),
    ) {
        // Fixed-width content slot (never shifts or clips when sidebar opens!)
        contentBody(
            Modifier
                .fillMaxSize()
                .padding(start = railCollapsedWidth, end = endInset, top = topInset, bottom = bottomInset),
        )

        TvRailScrim(
            visible = sidebarHasFocus,
            startPadding = railCollapsedWidth,
            onDismiss = { focusManager.clearFocus() },
        )

        // Edge-to-edge sidebar background overlaying left edge cleanly
        Row(
            modifier = Modifier
                .align(Alignment.CenterStart)
                .fillMaxHeight(),
        ) {
            DesktopSidebar(
                active = state.activeDestination,
                vpnState = state.vpn.state,
                enableTun = state.settings.enableTun,
                mode = state.settings.mode,
                updateVersion = state.appUpdateVersion,
                collapsibleTvRail = true,
                sidebarHasFocus = sidebarHasFocus,
                extraStartPadding = startInset,
                extraTopPadding = topInset,
                extraBottomPadding = bottomInset,
                sidebarFocusRequester = sidebarFocusRequester,
                onFocusStateChange = onFocusStateChange,
                onSelect = onSelect,
                onSelectMode = onSelectMode,
            )
            VerticalDivider(thickness = 1.dp, color = c.sidebarBorder)
        }
    }
}

@Composable
private fun TvRailScrim(
    visible: Boolean,
    startPadding: Dp,
    onDismiss: () -> Unit,
) {
    val scrimAlpha by animateFloatAsState(
        targetValue = if (visible) 0.42f else 0f,
        animationSpec = tween(180),
        label = "tvScrim",
    )
    if (scrimAlpha > 0.01f) {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .padding(start = startPadding)
                .graphicsLayer { alpha = scrimAlpha }
                .background(Color.Black)
                .pointerInput(onDismiss) {
                    detectTapGestures { onDismiss() }
                },
        )
    }
}

@OptIn(ExperimentalComposeUiApi::class)
@Composable
internal fun DesktopSidebar(
    active: NavDestination,
    vpnState: VpnConnectionState,
    enableTun: Boolean,
    mode: RoutingMode,
    updateVersion: String?,
    collapsibleTvRail: Boolean,
    sidebarHasFocus: Boolean,
    extraStartPadding: Dp,
    extraTopPadding: Dp,
    extraBottomPadding: Dp,
    sidebarFocusRequester: FocusRequester,
    onFocusStateChange: (Boolean) -> Unit,
    onSelect: (NavDestination) -> Unit,
    onSelectMode: (RoutingMode) -> Unit,
    modifier: Modifier = Modifier,
) {
    val c = LocalQzyriumColors.current
    val expanded = !collapsibleTvRail || sidebarHasFocus
    val sidebarWidth by animateDpAsState(
        targetValue = (if (expanded) 224.dp else 68.dp) + extraStartPadding,
        animationSpec = tween(180),
        label = "tvRailWidth",
    )
    val expandedAlpha by animateFloatAsState(
        targetValue = if (expanded) 1f else 0f,
        animationSpec = tween(180),
        label = "tvRailAlpha",
    )
    val showLabels = sidebarWidth >= (150.dp + extraStartPadding)
    val statusText = vpnStatusPresentation(
        state = vpnState,
        style = VpnStatusStyle.SIDEBAR,
        enableTun = enableTun,
    ).label

    Column(
        modifier = modifier
            .width(sidebarWidth)
            .fillMaxHeight()
            .onFocusChanged { onFocusStateChange(it.hasFocus) }
            .background(c.sidebar)
            .padding(
                start = (if (expanded) 10.dp else 8.dp) + extraStartPadding,
                end = if (expanded) 10.dp else 8.dp,
                top = 10.dp + extraTopPadding,
                bottom = 10.dp + extraBottomPadding,
            ),
        horizontalAlignment = if (expanded) Alignment.Start else Alignment.CenterHorizontally,
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .height(40.dp)
                .padding(horizontal = if (expanded) 8.dp else 0.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = if (expanded) Arrangement.spacedBy(10.dp) else Arrangement.Center,
        ) {
            Image(
                painter = painterResource(id = R.drawable.ic_brand_druse),
                contentDescription = "Qzyrium",
                modifier = Modifier.size(26.dp),
            )
            if (showLabels) {
                Text(
                    text = "Qzyrium",
                    fontSize = 17.sp,
                    fontFamily = ScienceGothicFontFamily,
                    fontWeight = FontWeight.SemiBold,
                    color = c.sidebarForeground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }

        Spacer(Modifier.height(10.dp))

        Column(
            modifier = Modifier
                .weight(1f)
                .tourTarget("navigation")
                .verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(5.dp),
        ) {
            DESKTOP_WORKSPACE_ITEMS.forEach { item ->
                DesktopSidebarNavRow(
                    item = item,
                    selected = active == item.dest,
                    showLabel = showLabels,
                    focusRequester = if (active == item.dest) sidebarFocusRequester else null,
                    onClick = { onSelect(item.dest) },
                )
            }
        }

        Spacer(Modifier.height(8.dp))

        if (!updateVersion.isNullOrBlank()) {
            var updFocused by remember { mutableStateOf(false) }
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(40.dp)
                    .dpadFocusableSurface(
                        focused = updFocused,
                        shape = RoundedCornerShape(10.dp),
                        backgroundColor = c.primary.copy(alpha = 0.14f),
                        focusedBackgroundColor = c.primary.copy(alpha = 0.24f),
                        borderColor = null,
                        focusedBorderColor = c.primary,
                        focusedBorderWidth = 2.dp,
                    )
                    .dpadClickable(
                        onFocusChange = { updFocused = it },
                        onClick = { onSelect(NavDestination.SETTINGS) },
                    )
                    .padding(horizontal = if (showLabels) 10.dp else 0.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = if (showLabels) Arrangement.spacedBy(10.dp) else Arrangement.Center,
            ) {
                Icon(
                    imageVector = Icons.Rounded.Download,
                    contentDescription = resStr(R.string.settings_system_update_v_available, updateVersion),
                    tint = c.primary,
                    modifier = Modifier.size(18.dp),
                )
                if (showLabels) {
                    Text(
                        text = "v$updateVersion",
                        fontSize = 14.sp,
                        fontWeight = FontWeight.SemiBold,
                        color = c.primary,
                        maxLines = 1,
                        softWrap = false,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
            Spacer(Modifier.height(6.dp))
        }

        DesktopSidebarNavRow(
            item = SETTINGS_ITEM,
            selected = active == NavDestination.SETTINGS,
            showLabel = showLabels,
            focusRequester = if (active == NavDestination.SETTINGS) sidebarFocusRequester else null,
            onClick = { onSelect(NavDestination.SETTINGS) },
        )

        Spacer(Modifier.height(10.dp))
        HorizontalDivider(thickness = 0.5.dp, color = dividerColor(c))
        Spacer(Modifier.height(10.dp))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(36.dp)
                .clipToBounds(),
        ) {
            if (expandedAlpha < 0.99f) {
                Box(
                    modifier = Modifier
                        .fillMaxSize()
                        .graphicsLayer { alpha = 1f - expandedAlpha },
                    contentAlignment = Alignment.Center,
                ) {
                    VpnStatusDot(state = vpnState)
                }
            }
            // Keep DesktopRoutingToggle stably mounted during rail width animation so D-pad focus never drops.
            // Gate each button via canFocus/enabled instead of a 204dp FocusRequester.Cancel wrapper.
            Row(
                modifier = Modifier
                    .align(Alignment.CenterStart)
                    .requiredWidth(204.dp)
                    .graphicsLayer { alpha = expandedAlpha }
                    .padding(horizontal = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    modifier = Modifier.weight(1f),
                ) {
                    VpnStatusDot(state = vpnState)
                    Text(
                        text = statusText,
                        fontSize = 13.sp,
                        color = c.mutedForeground,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                DesktopRoutingToggle(
                    selected = mode,
                    onSelect = onSelectMode,
                    enabled = expanded,
                    modifier = if (!collapsibleTvRail) Modifier.tourTarget("routing") else Modifier,
                )
            }
        }
    }
}

@Composable
private fun DesktopSidebarNavRow(
    item: NavItemSpec,
    selected: Boolean,
    showLabel: Boolean,
    focusRequester: FocusRequester?,
    onClick: () -> Unit,
) {
    val c = LocalQzyriumColors.current
    var focused by remember { mutableStateOf(false) }

    val baseMod = if (focusRequester != null) {
        Modifier.focusRequester(focusRequester)
    } else {
        Modifier
    }

    Row(
        modifier = baseMod
            .fillMaxWidth()
            .height(42.dp)
            .dpadFocusableSurface(
                focused = focused,
                shape = RoundedCornerShape(8.dp),
                backgroundColor = if (selected) c.sidebarAccent else Color.Transparent,
                focusedBackgroundColor = c.primary.copy(alpha = 0.18f),
                borderColor = if (selected && !showLabel) c.primary.copy(alpha = 0.45f) else null,
                focusedBorderColor = c.primary,
                borderWidth = 1.dp,
                focusedBorderWidth = 2.dp,
            )
            .dpadClickable(onFocusChange = { focused = it }, onClick = onClick)
            .padding(horizontal = if (showLabel) 10.dp else 0.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = if (showLabel) Arrangement.spacedBy(10.dp) else Arrangement.Center,
    ) {
        Icon(
            painter = painterResource(id = item.iconRes),
            contentDescription = resStr(item.labelRes),
            tint = if (selected || focused) c.sidebarPrimary else c.mutedForeground,
            modifier = Modifier.size(19.dp),
        )
        if (showLabel) {
            Text(
                text = resStr(item.labelRes),
                fontSize = 15.sp,
                fontWeight = if (selected || focused) FontWeight.SemiBold else FontWeight.Normal,
                color = if (selected || focused) c.foreground else c.mutedForeground,
                maxLines = 1,
                softWrap = false,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}
