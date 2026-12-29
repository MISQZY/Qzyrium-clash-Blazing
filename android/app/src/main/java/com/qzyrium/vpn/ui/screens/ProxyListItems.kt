package com.qzyrium.vpn.ui.screens

import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Bolt
import androidx.compose.material.icons.rounded.ChevronRight
import androidx.compose.material.icons.rounded.PushPin
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Sync
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.qzyrium.vpn.ui.components.DelayBadge
import com.qzyrium.vpn.ui.components.ProxyIconImage
import com.qzyrium.vpn.ui.components.dpadClickable
import com.qzyrium.vpn.ui.components.dpadFocusableSurface
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.cardBorderColor
import com.qzyrium.vpn.ui.theme.mixColor
import com.qzyrium.vpn.ui.theme.tonalControlBg
import com.qzyrium.vpn.ui.theme.tonalTrackBg
import com.qzyrium.vpn.R
import com.qzyrium.vpn.ui.theme.resStr
import com.qzyrium.vpn.ui.theme.resPlural

private val HeaderCardShape = RoundedCornerShape(14.dp)
private val TileCardShape = RoundedCornerShape(12.dp)
private val TypeBadgeShape = RoundedCornerShape(6.dp)

@Immutable
internal data class ProxyNodeCell(
    val groupName: String,
    val nodeName: String,
    val subtitle: String,
    val delayMs: Int?,
    val iconUrl: String?,
    val selected: Boolean,
    val fixed: Boolean = false,
)

@Immutable
internal sealed interface ProxyListItem {
    val key: String
    val contentType: Int

    @Immutable
    data class GroupHeader(
        override val key: String,
        val groupName: String,
        val groupType: String,
        val currentNode: String,
        val isFixed: Boolean = false,
        val iconUrl: String?,
        val visibleCount: Int,
        val expanded: Boolean,
        val isTesting: Boolean,
        val topSpacing: Boolean,
    ) : ProxyListItem {
        override val contentType: Int get() = 1
    }

    @Immutable
    data class NodeRow(
        override val key: String,
        val cells: List<ProxyNodeCell>,
        val isLastRowInGroup: Boolean,
    ) : ProxyListItem {
        override val contentType: Int get() = 2
    }
}

/**
 * Distinct card-styled collapsible proxy group header that stands out clearly against the page background.
 */
@Composable
internal fun ProxyGroupHeaderRow(
    item: ProxyListItem.GroupHeader,
    isTv: Boolean,
    proxyPort: Int?,
    showIconPlaceholder: Boolean,
    onToggleExpand: (String) -> Unit,
    onClearFixed: (String) -> Unit,
    onTestGroup: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    val c = LocalQzyriumColors.current
    var headerFocused by remember { mutableStateOf(false) }

    val cardBg = when {
        headerFocused -> mixColor(c.primary, 0.12f, c.card)
        item.expanded -> mixColor(c.primary, 0.035f, c.card)
        else -> c.card
    }
    val borderColor = if (headerFocused) c.primary else cardBorderColor(c)
    val borderWidth = if (headerFocused) 1.8.dp else 1.dp

    val toggleClick = remember(item.groupName, onToggleExpand) {
        { onToggleExpand(item.groupName) }
    }

    val containerModifier = modifier
        .fillMaxWidth()
        .padding(top = if (item.topSpacing) 4.dp else 0.dp)
        .clip(HeaderCardShape)
        .background(cardBg)
        .border(borderWidth, borderColor, HeaderCardShape)
        .let { m -> if (!isTv) m.clickable(onClick = toggleClick) else m }

    Box(modifier = containerModifier) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = if (isTv) 14.dp else 12.dp, vertical = if (isTv) 11.dp else 10.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            val clickMod = if (isTv) {
                val interactionSource = remember { MutableInteractionSource() }
                Modifier
                    .weight(1f)
                    .onFocusChanged { headerFocused = it.isFocused || it.hasFocus }
                    .clickable(
                        interactionSource = interactionSource,
                        indication = null,
                        onClick = toggleClick,
                    )
            } else {
                Modifier.weight(1f)
            }
            Row(
                modifier = clickMod,
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Box(
                    modifier = Modifier
                        .size(28.dp)
                        .clip(CircleShape)
                        .background(if (headerFocused) c.primarySoft else Color.Transparent),
                    contentAlignment = Alignment.Center,
                ) {
                    val chevronRotation by animateFloatAsState(
                        targetValue = if (item.expanded) 90f else 0f,
                        animationSpec = tween(durationMillis = 200),
                        label = "groupChevron",
                    )
                    Icon(
                        imageVector = Icons.Rounded.ChevronRight,
                        contentDescription = if (item.expanded) resStr(R.string.proxies_collapse) else resStr(R.string.proxies_expand),
                        tint = if (item.expanded || headerFocused) c.primary else c.mutedForeground,
                        modifier = Modifier
                            .size(18.dp)
                            .graphicsLayer { rotationZ = chevronRotation },
                    )
                }
                if (!item.iconUrl.isNullOrBlank() || showIconPlaceholder) {
                    ProxyIconImage(
                        iconUrl = item.iconUrl,
                        size = if (isTv) 36.dp else 32.dp,
                        cornerRadius = 8.dp,
                        proxyPort = proxyPort,
                        showFallbackPlaceholder = showIconPlaceholder,
                    )
                }
                Column(
                    modifier = Modifier.weight(1f),
                    verticalArrangement = Arrangement.spacedBy(3.dp),
                ) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(7.dp),
                    ) {
                        Text(
                            text = item.groupName,
                            fontSize = if (isTv) 17.sp else 16.sp,
                            fontWeight = FontWeight.SemiBold,
                            color = c.foreground,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.weight(1f, fill = false),
                        )
                        if (item.groupType.isNotBlank()) {
                            Text(
                                text = item.groupType,
                                fontSize = 11.sp,
                                fontWeight = FontWeight.Medium,
                                color = c.mutedForeground,
                                maxLines = 1,
                                softWrap = false,
                                modifier = Modifier
                                    .clip(TypeBadgeShape)
                                    .background(tonalControlBg(c))
                                    .padding(horizontal = 6.dp, vertical = 1.dp),
                            )
                        }
                        if (item.isFixed) {
                            Box(
                                modifier = Modifier
                                    .size(20.dp)
                                    .clip(TypeBadgeShape)
                                    .background(c.warning.copy(alpha = 0.14f)),
                                contentAlignment = Alignment.Center,
                            ) {
                                Icon(
                                    imageVector = Icons.Rounded.PushPin,
                                    contentDescription = null,
                                    tint = c.warning,
                                    modifier = Modifier.size(12.dp),
                                )
                            }
                        }
                    }
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        if (item.currentNode.isNotBlank()) {
                            Text(
                                text = item.currentNode,
                                fontSize = 13.sp,
                                fontWeight = FontWeight.Medium,
                                color = c.primary,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                                modifier = Modifier.weight(1f, fill = false),
                            )
                            Text(
                                text = "·",
                                fontSize = 13.sp,
                                color = c.mutedForeground,
                            )
                        }
                        Text(
                            text = resPlural(R.plurals.proxies_nodes_count, item.visibleCount, item.visibleCount),
                            fontSize = 13.sp,
                            color = c.mutedForeground,
                            maxLines = 1,
                            softWrap = false,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }

            if (item.isFixed) {
                GroupResetAutoButton(
                    groupName = item.groupName,
                    isTv = isTv,
                    onClearFixed = onClearFixed,
                )
            }

            GroupPingButton(
                groupName = item.groupName,
                isTesting = item.isTesting,
                isTv = isTv,
                onTestGroup = onTestGroup,
            )
        }

        if (item.isTesting) {
            GroupTestingProgressBar(
                modifier = Modifier
                    .align(Alignment.BottomCenter)
                    .fillMaxWidth()
                    .height(2.dp),
            )
        }
    }
}

@Composable
private fun GroupTestingProgressBar(modifier: Modifier = Modifier) {
    val c = LocalQzyriumColors.current
    val trackColor = tonalTrackBg(c)
    val fillColor = c.primary
    val transition = rememberInfiniteTransition(label = "groupTestProgress")
    val progress by transition.animateFloat(
        initialValue = -0.35f,
        targetValue = 1.0f,
        animationSpec = infiniteRepeatable(
            animation = tween(durationMillis = 1050, easing = LinearEasing),
            repeatMode = RepeatMode.Restart,
        ),
        label = "barOffset",
    )
    Canvas(modifier = modifier) {
        drawRect(color = trackColor, size = size)
        val segW = size.width * 0.35f
        val startX = size.width * progress
        val clampedLeft = startX.coerceAtLeast(0f)
        val clampedRight = (startX + segW).coerceAtMost(size.width)
        if (clampedRight > clampedLeft) {
            drawRect(
                color = fillColor,
                topLeft = Offset(clampedLeft, 0f),
                size = Size(clampedRight - clampedLeft, size.height),
            )
        }
    }
}

@Composable
private fun GroupResetAutoButton(
    groupName: String,
    isTv: Boolean,
    onClearFixed: (String) -> Unit,
) {
    val c = LocalQzyriumColors.current
    var focused by remember { mutableStateOf(false) }
    val bg = if (focused) c.warning.copy(alpha = 0.24f) else c.warning.copy(alpha = 0.14f)
    val onClick = remember(groupName, onClearFixed) {
        { onClearFixed(groupName) }
    }
    val shape = CircleShape
    val baseMod = Modifier.heightIn(min = 34.dp)
    val interactiveMod = if (isTv) {
        baseMod
            .dpadFocusableSurface(
                focused = focused,
                shape = shape,
                backgroundColor = bg,
                focusedBackgroundColor = bg,
                focusedBorderColor = c.warning,
                focusedBorderWidth = 1.8.dp,
            )
            .dpadClickable(onFocusChange = { focused = it }, onClick = onClick)
    } else {
        baseMod
            .clip(shape)
            .background(bg)
            .clickable(onClick = onClick)
    }

    Row(
        modifier = interactiveMod.padding(horizontal = 10.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Icon(
            imageVector = Icons.Rounded.Refresh,
            contentDescription = resStr(R.string.proxy_list_items_reset_to_auto_desc),
            tint = c.warning,
            modifier = Modifier.size(14.dp),
        )
        Text(
            text = resStr(R.string.proxy_list_items_reset_to_auto),
            fontSize = 12.sp,
            fontWeight = FontWeight.Medium,
            color = c.warning,
            maxLines = 1,
            softWrap = false,
        )
    }
}

/**
 * Isolated spinning button so 60fps rotation during latency testing never recomposes the group header.
 */
@Composable
private fun GroupPingButton(
    groupName: String,
    isTesting: Boolean,
    isTv: Boolean,
    onTestGroup: (String) -> Unit,
) {
    val c = LocalQzyriumColors.current
    var focused by remember { mutableStateOf(false) }

    val spinState = if (isTesting) {
        val transition = rememberInfiniteTransition(label = "groupPingSpin")
        transition.animateFloat(
            initialValue = 0f,
            targetValue = 360f,
            animationSpec = infiniteRepeatable(
                animation = tween(900, easing = LinearEasing),
                repeatMode = RepeatMode.Restart,
            ),
            label = "angle",
        )
    } else {
        null
    }

    val bg = when {
        focused -> c.primary.copy(alpha = 0.20f)
        isTesting -> c.primarySoft
        else -> tonalControlBg(c)
    }
    val tint = if (focused || isTesting) c.primary else c.mutedForeground
    val onClick = remember(groupName, onTestGroup) {
        { onTestGroup(groupName) }
    }
    val baseMod = Modifier.size(40.dp)
    val interactiveMod = if (isTv) {
        baseMod
            .dpadFocusableSurface(
                focused = focused,
                shape = CircleShape,
                backgroundColor = bg,
                focusedBackgroundColor = bg,
                focusedBorderColor = c.primary,
                focusedBorderWidth = 1.8.dp,
            )
            .dpadClickable(onFocusChange = { focused = it }, onClick = onClick)
    } else {
        baseMod
            .clip(CircleShape)
            .background(bg)
            .clickable(onClick = onClick)
    }

    Box(
        modifier = interactiveMod,
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            imageVector = if (isTesting) Icons.Rounded.Sync else Icons.Rounded.Bolt,
            contentDescription = if (isTesting) {
                resStr(R.string.proxy_list_items_cancel_group_latency_test)
            } else {
                resStr(R.string.proxy_list_items_test_group_latency)
            },
            tint = tint,
            modifier = Modifier
                .size(18.dp)
                .graphicsLayer {
                    rotationZ = spinState?.value ?: 0f
                },
        )
    }
}

@Composable
internal fun ProxyNodeRowItem(
    cells: List<ProxyNodeCell>,
    columns: Int,
    isLastRowInGroup: Boolean,
    proxyPort: Int?,
    isTv: Boolean,
    onSelectNode: (group: String, node: String) -> Unit,
    onClearFixed: (group: String) -> Unit,
    modifier: Modifier = Modifier,
) {
    Row(
        modifier = modifier
            .fillMaxWidth()
            .padding(bottom = if (isLastRowInGroup) 4.dp else 0.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        for (cell in cells) {
            ProxyNodeTile(
                cell = cell,
                proxyPort = proxyPort,
                isTv = isTv,
                onSelectNode = onSelectNode,
                onClearFixed = onClearFixed,
                modifier = Modifier.weight(1f),
            )
        }
        val emptySlots = columns - cells.size
        if (emptySlots > 0) {
            for (i in 0 until emptySlots) {
                Spacer(Modifier.weight(1f))
            }
        }
    }
}

/**
 * Lightweight, scroll-optimized proxy tile (no Surface / animateColorAsState / TV key-event overhead on phones).
 */
@Composable
private fun ProxyNodeTile(
    cell: ProxyNodeCell,
    proxyPort: Int?,
    isTv: Boolean,
    onSelectNode: (group: String, node: String) -> Unit,
    onClearFixed: (group: String) -> Unit,
    modifier: Modifier = Modifier,
) {
    val c = LocalQzyriumColors.current
    var focused by remember { mutableStateOf(false) }

    val highlightAccent = if (cell.fixed) c.warning else c.primary
    val bgColor = when {
        isTv && focused -> mixColor(highlightAccent, 0.12f, c.card)
        cell.fixed || cell.selected -> mixColor(highlightAccent, 0.08f, c.card)
        else -> c.card
    }
    val borderColor = when {
        isTv && focused -> highlightAccent
        cell.fixed || cell.selected -> highlightAccent.copy(alpha = 0.60f)
        else -> cardBorderColor(c)
    }
    val borderWidth = when {
        isTv && focused -> 2.dp
        cell.fixed || cell.selected -> 1.25.dp
        else -> 1.dp
    }

    val clickAction = remember(cell.groupName, cell.nodeName, onSelectNode) {
        { onSelectNode(cell.groupName, cell.nodeName) }
    }
    val unfixAction = remember(cell.groupName, onClearFixed) {
        { onClearFixed(cell.groupName) }
    }
    val tileModifier = modifier
        .clip(TileCardShape)
        .background(bgColor)
        .border(borderWidth, borderColor, TileCardShape)
        .let { m ->
            if (isTv) {
                m.dpadClickable(onFocusChange = { focused = it }, onClick = clickAction)
            } else {
                m.clickable(onClick = clickAction)
            }
        }
        .padding(if (isTv) 13.dp else 12.dp)

    Column(modifier = tileModifier) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .heightIn(min = if (isTv) 22.dp else 20.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(7.dp),
        ) {
            if (!cell.iconUrl.isNullOrBlank()) {
                ProxyIconImage(
                    iconUrl = cell.iconUrl,
                    size = if (isTv) 22.dp else 20.dp,
                    cornerRadius = 5.dp,
                    proxyPort = proxyPort,
                )
            }
            Text(
                text = cell.nodeName,
                fontSize = if (isTv) 16.sp else 15.sp,
                fontWeight = if (cell.fixed || cell.selected) FontWeight.SemiBold else FontWeight.Medium,
                color = when {
                    cell.fixed -> c.warning
                    cell.selected -> c.primary
                    else -> c.foreground
                },
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
            if (cell.fixed && !isTv) {
                Box(
                    modifier = Modifier
                        .size(22.dp)
                        .clip(CircleShape)
                        .background(c.warning.copy(alpha = 0.14f))
                        .clickable(onClick = unfixAction),
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(
                        imageVector = Icons.Rounded.Refresh,
                        contentDescription = resStr(R.string.proxy_list_items_reset_to_auto_desc),
                        tint = c.warning,
                        modifier = Modifier.size(13.dp),
                    )
                }
            }
        }
        Spacer(Modifier.height(6.dp))
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = if (cell.subtitle.isNotBlank()) Arrangement.SpaceBetween else Arrangement.End,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (cell.subtitle.isNotBlank()) {
                Text(
                    text = cell.subtitle,
                    fontSize = 13.sp,
                    color = c.mutedForeground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f).padding(end = 6.dp),
                )
            }
            DelayBadge(delayMs = cell.delayMs)
        }
    }
}
