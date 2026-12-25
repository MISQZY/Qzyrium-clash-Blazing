package com.qzyrium.vpn.ui.components

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.focusable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.qzyrium.vpn.ui.theme.LocalDeviceClass
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.ScienceGothicFontFamily
import com.qzyrium.vpn.ui.theme.UiDeviceClass
import com.qzyrium.vpn.ui.theme.cardBorderColor
import com.qzyrium.vpn.ui.theme.ensureReadableContrast
import com.qzyrium.vpn.ui.theme.mixColor
import com.qzyrium.vpn.ui.theme.tonalControlBg

/**
 * Unified Touch + Android TV D-Pad interactive modifier.
 * Relies on Compose's native `.clickable()` single focus target + D-Pad center/Enter handling
 * (avoids double focus targets and stuck KeyUp events).
 */
fun Modifier.dpadClickable(
    enabled: Boolean = true,
    onFocusChange: (Boolean) -> Unit = {},
    onClick: () -> Unit,
): Modifier = this
    .onFocusChanged { onFocusChange(it.isFocused || it.hasFocus) }
    .clickable(enabled = enabled, onClick = onClick)

/**
 * Clips, fills background, and draws an optional D-pad focus/resting border for interactive surfaces.
 */
fun Modifier.dpadFocusableSurface(
    focused: Boolean,
    shape: Shape = RoundedCornerShape(10.dp),
    backgroundColor: Color = Color.Transparent,
    focusedBackgroundColor: Color = backgroundColor,
    borderColor: Color? = null,
    focusedBorderColor: Color? = null,
    borderWidth: Dp = 1.dp,
    focusedBorderWidth: Dp = 1.8.dp,
): Modifier {
    val activeBorderColor = if (focused) focusedBorderColor else borderColor
    val activeBorderWidth = if (focused) focusedBorderWidth else borderWidth
    return this
        .clip(shape)
        .background(if (focused) focusedBackgroundColor else backgroundColor)
        .then(
            if (activeBorderColor != null) {
                Modifier.border(activeBorderWidth, activeBorderColor, shape)
            } else {
                Modifier
            },
        )
}

/**
 * Reusable TV/touch list row modifier with D-pad focus highlight, border, and click or read-only focus support.
 */
@Composable
fun Modifier.tvFocusableListRow(
    onClick: (() -> Unit)? = null,
    focusableWhenReadOnly: Boolean = false,
    cornerRadius: Dp = 10.dp,
    baseColor: Color = Color.Transparent,
    surfaceColor: Color = LocalQzyriumColors.current.card,
    focusedMixWeight: Float = 0.14f,
    focusedBorderWidth: Dp = 1.8.dp,
): Modifier {
    val c = LocalQzyriumColors.current
    var focused by remember { mutableStateOf(false) }
    val shape = RoundedCornerShape(cornerRadius)
    val interactive = when {
        onClick != null -> Modifier.dpadClickable(onFocusChange = { focused = it }, onClick = onClick)
        focusableWhenReadOnly -> Modifier
            .onFocusChanged { focused = it.isFocused }
            .focusable()
        else -> Modifier
    }
    return this
        .fillMaxWidth()
        .dpadFocusableSurface(
            focused = focused,
            shape = shape,
            backgroundColor = baseColor,
            focusedBackgroundColor = mixColor(c.primary, focusedMixWeight, surfaceColor),
            focusedBorderColor = c.primary,
            focusedBorderWidth = focusedBorderWidth,
        )
        .then(interactive)
}

/**
 * Reusable D-pad focusable toggle row with title, optional description, and non-focusable switch.
 */
@Composable
fun QzyriumToggleRow(
    title: String,
    checked: Boolean,
    onToggle: () -> Unit,
    modifier: Modifier = Modifier,
    description: String? = null,
    titleColor: Color = LocalQzyriumColors.current.foreground,
    titleFontSize: TextUnit = 15.sp,
    titleFontWeight: FontWeight = FontWeight.Medium,
    horizontalPadding: Dp = 6.dp,
    verticalPadding: Dp = 8.dp,
    focusedMixWeight: Float = 0.08f,
    focusedBorderWidth: Dp = 1.5.dp,
    cornerRadius: Dp = 8.dp,
) {
    val c = LocalQzyriumColors.current
    Row(
        modifier = modifier
            .tvFocusableListRow(
                onClick = onToggle,
                cornerRadius = cornerRadius,
                focusedMixWeight = focusedMixWeight,
                focusedBorderWidth = focusedBorderWidth,
            )
            .padding(horizontal = horizontalPadding, vertical = verticalPadding),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(
            modifier = Modifier.weight(1f).padding(end = 12.dp),
            verticalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            Text(
                text = title,
                fontSize = titleFontSize,
                lineHeight = 20.sp,
                fontWeight = titleFontWeight,
                color = titleColor,
            )
            if (!description.isNullOrBlank()) {
                Text(
                    text = description,
                    fontSize = 13.sp,
                    lineHeight = 18.sp,
                    color = c.mutedForeground,
                )
            }
        }
        DesktopSwitch(checked = checked, onCheckedChange = null, focusable = false)
    }
}

/**
 * Quiet section label sitting directly on the canvas above a grouped surface or control.
 */
@Composable
fun QzyriumSectionLabel(
    title: String,
    modifier: Modifier = Modifier,
    trailing: (@Composable () -> Unit)? = null,
) {
    val c = LocalQzyriumColors.current
    Row(
        modifier = modifier
            .fillMaxWidth()
            .padding(horizontal = 4.dp),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            text = title,
            fontSize = 13.sp,
            fontWeight = FontWeight.SemiBold,
            color = c.mutedForeground,
            letterSpacing = 0.3.sp,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f, fill = false).padding(end = 8.dp),
        )
        trailing?.invoke()
    }
}

@Composable
fun SectionTitle(
    title: String,
    modifier: Modifier = Modifier,
    subtitle: String? = null,
) {
    val c = LocalQzyriumColors.current
    val isTv = LocalDeviceClass.current == UiDeviceClass.TV
    Column(modifier = modifier) {
        Text(
            text = title,
            fontSize = if (isTv) 24.sp else 22.sp,
            fontFamily = ScienceGothicFontFamily,
            fontWeight = FontWeight.SemiBold,
            color = c.foreground,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        if (!subtitle.isNullOrBlank()) {
            Spacer(Modifier.height(2.dp))
            Text(
                text = subtitle,
                fontSize = 14.sp,
                color = c.mutedForeground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

/**
 * Clean tonal grouped container with a subtle border for lists, settings, presets, and rules.
 * Keeps grouped cards visually separated from light backgrounds without harsh outlines.
 */
@Composable
fun QzyriumGroupedSurface(
    modifier: Modifier = Modifier,
    cornerRadius: Dp = 14.dp,
    content: @Composable ColumnScope.() -> Unit,
) {
    val c = LocalQzyriumColors.current
    Surface(
        modifier = modifier
            .fillMaxWidth()
            .seasonalSnowdriftCap(c, cornerRadius),
        shape = RoundedCornerShape(cornerRadius),
        color = c.card,
        border = BorderStroke(1.dp, cardBorderColor(c)),
    ) {
        Column(modifier = Modifier.fillMaxWidth(), content = content)
    }
}

/**
 * Open-canvas quiet empty state (never wraps empty text inside a bordered rectangle).
 */
@Composable
fun QzyriumEmptyState(
    icon: ImageVector,
    title: String,
    modifier: Modifier = Modifier,
    subtitle: String? = null,
) {
    val c = LocalQzyriumColors.current
    Column(
        modifier = modifier
            .fillMaxWidth()
            .padding(horizontal = 24.dp, vertical = 40.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Box(
            modifier = Modifier
                .size(48.dp)
                .clip(CircleShape)
                .background(c.card),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                imageVector = icon,
                contentDescription = null,
                tint = c.mutedForeground,
                modifier = Modifier.size(22.dp),
            )
        }
        Text(
            text = title,
            fontSize = 16.sp,
            fontWeight = FontWeight.Medium,
            color = c.foreground,
            textAlign = TextAlign.Center,
        )
        if (!subtitle.isNullOrBlank()) {
            Text(
                text = subtitle,
                fontSize = 14.sp,
                color = c.mutedForeground,
                textAlign = TextAlign.Center,
            )
        }
    }
}

/**
 * Borderless circular ghost icon button (replaces harsh 34dp square outlined icon boxes).
 */
@Composable
fun QzyriumIconButton(
    icon: ImageVector,
    contentDescription: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    tint: Color? = null,
    active: Boolean = false,
    enabled: Boolean = true,
    size: Dp = 36.dp,
    iconSize: Dp = 19.dp,
    rotationDegrees: Float = 0f,
) {
    val c = LocalQzyriumColors.current
    var focused by remember { mutableStateOf(false) }

    val bg = when {
        focused -> c.primary.copy(alpha = 0.20f)
        active -> c.primarySoft
        else -> Color.Transparent
    }
    val resolvedTint = when {
        !enabled -> c.mutedForeground.copy(alpha = 0.4f)
        focused -> c.primary
        tint != null -> tint
        active -> c.primary
        else -> c.mutedForeground
    }

    Box(
        modifier = modifier
            .size(size)
            .dpadFocusableSurface(
                focused = focused,
                shape = CircleShape,
                backgroundColor = bg,
                focusedBackgroundColor = bg,
                focusedBorderColor = c.primary,
                focusedBorderWidth = 1.8.dp,
            )
            .dpadClickable(
                enabled = enabled,
                onFocusChange = { focused = it },
                onClick = onClick,
            ),
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            imageVector = icon,
            contentDescription = contentDescription,
            tint = resolvedTint,
            modifier = Modifier
                .size(iconSize)
                .graphicsLayer { rotationZ = rotationDegrees },
        )
    }
}

/**
 * Lightweight tonal surface card with a subtle resting border for light-theme separation.
 * Supports keyboard and TV D-pad focus highlight whenever interactive (`onClick != null`).
 */
@Composable
fun QzyriumFocusableCard(
    modifier: Modifier = Modifier,
    selected: Boolean = false,
    onClick: (() -> Unit)? = null,
    cornerRadius: Dp = 14.dp,
    contentPadding: Dp = 14.dp,
    content: @Composable ColumnScope.() -> Unit,
) {
    val c = LocalQzyriumColors.current
    val isTv = LocalDeviceClass.current == UiDeviceClass.TV
    val shape = RoundedCornerShape(cornerRadius)

    if (onClick != null) {
        var focused by remember { mutableStateOf(false) }
        val borderWidth = when {
            focused -> 2.dp
            selected -> 1.2.dp
            else -> 1.dp
        }
        val borderColor = when {
            focused -> c.primary
            selected -> c.primary.copy(alpha = 0.55f)
            else -> cardBorderColor(c)
        }
        val targetBg = when {
            focused -> mixColor(c.primary, 0.10f, c.card)
            selected -> mixColor(c.primary, 0.07f, c.card)
            else -> c.card
        }
        val bgColor = if (isTv) {
            animateColorAsState(
                targetValue = targetBg,
                animationSpec = tween(120),
                label = "cardBg",
            ).value
        } else {
            targetBg
        }
        Column(
            modifier = modifier
                .clip(shape)
                .background(bgColor)
                .border(borderWidth, borderColor, shape)
                .seasonalSnowdriftCap(c, cornerRadius)
                .dpadClickable(onFocusChange = { focused = it }, onClick = onClick)
                .padding(contentPadding),
            content = content,
        )
    } else {
        val bgColor = if (selected) mixColor(c.primary, 0.07f, c.card) else c.card
        val borderWidth = if (selected) 1.2.dp else 1.dp
        val borderColor = if (selected) c.primary.copy(alpha = 0.55f) else cardBorderColor(c)
        Column(
            modifier = modifier
                .clip(shape)
                .background(bgColor)
                .border(borderWidth, borderColor, shape)
                .seasonalSnowdriftCap(c, cornerRadius)
                .padding(contentPadding),
            content = content,
        )
    }
}

/**
 * Clean action pill with clear visual hierarchy:
 * - Primary (`active = true`): solid fill, no border (white focus ring on TV).
 * - Secondary (`active = false, ghost = false`): soft tonal fill, no border (primary focus ring on TV).
 * - Ghost (`ghost = true`): transparent quiet control for secondary toolbars.
 */
@Composable
fun QzyriumFocusableChip(
    label: String,
    active: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    accentColor: Color? = null,
    icon: ImageVector? = null,
    ghost: Boolean = false,
    loading: Boolean = false,
    cornerRadius: Dp = 10.dp,
) {
    val c = LocalQzyriumColors.current
    val isTv = LocalDeviceClass.current == UiDeviceClass.TV
    var focused by remember { mutableStateOf(false) }

    val activeBg = accentColor ?: c.primary
    val activeFg = remember(activeBg, accentColor, c.primaryForeground, c.destructiveForeground, c.isDark) {
        ensureReadableContrast(
            fg = if (accentColor == c.destructive) c.destructiveForeground else c.primaryForeground,
            bg = activeBg,
            minRatio = 4.5f,
            backdrop = if (c.isDark) Color(0xFF14171A) else Color(0xFFF6F7F9),
        )
    }
    val bgColor = when {
        active && ghost -> activeBg.copy(alpha = 0.16f)
        active && focused -> mixColor(c.foreground, 0.14f, activeBg)
        active -> activeBg
        focused -> c.primary.copy(alpha = 0.18f)
        ghost -> Color.Transparent
        accentColor != null -> accentColor.copy(alpha = 0.12f)
        else -> tonalControlBg(c)
    }
    val fgColor = when {
        active && ghost -> activeBg
        active -> activeFg
        accentColor != null -> accentColor
        focused -> c.foreground
        ghost -> c.mutedForeground
        else -> c.foreground
    }

    Row(
        modifier = modifier
            .dpadFocusableSurface(
                focused = focused,
                shape = RoundedCornerShape(cornerRadius),
                backgroundColor = bgColor,
                focusedBackgroundColor = bgColor,
                focusedBorderColor = if (active && !ghost) c.foreground else c.primary,
                focusedBorderWidth = 1.8.dp,
            )
            .dpadClickable(onFocusChange = { focused = it }, onClick = { if (!loading) onClick() })
            .padding(
                horizontal = if (isTv) 14.dp else if (ghost) 9.dp else 12.dp,
                vertical = if (isTv) 9.dp else if (ghost) 6.dp else 8.dp,
            ),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterHorizontally),
    ) {
        if (loading) {
            CircularProgressIndicator(
                modifier = Modifier.size(14.dp),
                strokeWidth = 2.dp,
                color = fgColor,
            )
        } else if (icon != null) {
            Icon(
                imageVector = icon,
                contentDescription = null,
                tint = fgColor,
                modifier = Modifier.size(if (isTv) 16.dp else 15.dp),
            )
        }
        Text(
            text = label,
            fontSize = if (isTv) 15.sp else 14.sp,
            fontWeight = if (active) FontWeight.SemiBold else FontWeight.Medium,
            color = fgColor,
            maxLines = 1,
            softWrap = false,
            overflow = TextOverflow.Ellipsis,
        )
    }
}
