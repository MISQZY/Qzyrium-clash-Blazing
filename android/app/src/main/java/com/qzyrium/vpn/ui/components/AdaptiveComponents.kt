package com.qzyrium.vpn.ui.components

import android.graphics.Bitmap
import android.graphics.Canvas as AndroidCanvas
import android.graphics.Paint
import android.graphics.RadialGradient
import android.graphics.RectF
import android.graphics.Shader
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Code
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import com.qzyrium.vpn.R
import com.qzyrium.vpn.core.ProfileLogoCache
import com.qzyrium.vpn.data.RoutingMode
import com.qzyrium.vpn.data.SubscriptionUsage
import com.qzyrium.vpn.data.VpnConnectionState
import com.qzyrium.vpn.data.formatBytes
import com.qzyrium.vpn.tv.SimpleQrEncoder
import com.qzyrium.vpn.ui.theme.LocalDeviceClass
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.ScienceGothicFontFamily
import com.qzyrium.vpn.ui.theme.UiDeviceClass
import com.qzyrium.vpn.ui.theme.mixColor
import com.qzyrium.vpn.ui.theme.tr
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.min
import kotlin.math.pow
import kotlin.math.sin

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

/**
 * Clean borderless tonal grouped container for lists, settings, presets, and rules.
 * Replaces stacks of individually bordered cards.
 */
@Composable
fun QzyriumGroupedSurface(
    modifier: Modifier = Modifier,
    cornerRadius: Dp = 14.dp,
    content: @Composable ColumnScope.() -> Unit,
) {
    val c = LocalQzyriumColors.current
    Surface(
        modifier = modifier.fillMaxWidth(),
        shape = RoundedCornerShape(cornerRadius),
        color = c.card,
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
            .clip(CircleShape)
            .background(bg)
            .then(
                if (focused) Modifier.border(1.8.dp, c.primary, CircleShape) else Modifier,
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
 * Sleek native segmented control (single recessed track + smooth elevated active thumb).
 * Replaces rows of 2-3 separate bordered buttons.
 */
@Composable
fun QzyriumSegmentedControl(
    options: List<String>,
    selectedIndex: Int,
    onSelect: (Int) -> Unit,
    modifier: Modifier = Modifier,
    accentSelected: Boolean = false,
) {
    val c = LocalQzyriumColors.current
    val isTv = LocalDeviceClass.current == UiDeviceClass.TV

    Row(
        modifier = modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(10.dp))
            .background(c.muted.copy(alpha = 0.72f))
            .padding(3.dp),
        horizontalArrangement = Arrangement.spacedBy(3.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        options.forEachIndexed { idx, label ->
            val selected = idx == selectedIndex
            var focused by remember { mutableStateOf(false) }

            val bg = when {
                selected && accentSelected -> if (focused) mixColor(c.foreground, 0.14f, c.primary) else c.primary
                selected -> if (focused) mixColor(c.primary, 0.20f, c.card) else c.card
                focused -> c.primary.copy(alpha = 0.16f)
                else -> Color.Transparent
            }
            val fg = when {
                selected && accentSelected -> c.primaryForeground
                selected -> c.foreground
                focused -> c.foreground
                else -> c.mutedForeground
            }

            Box(
                modifier = Modifier
                    .weight(1f)
                    .clip(RoundedCornerShape(8.dp))
                    .background(bg)
                    .then(
                        if (focused) {
                            Modifier.border(
                                1.8.dp,
                                if (selected && accentSelected) c.foreground else c.primary,
                                RoundedCornerShape(8.dp),
                            )
                        } else {
                            Modifier
                        },
                    )
                    .dpadClickable(
                        onFocusChange = { focused = it },
                        onClick = { onSelect(idx) },
                    )
                    .padding(vertical = if (isTv) 10.dp else 8.dp, horizontal = 6.dp),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    text = label,
                    fontSize = if (isTv) 15.sp else 13.sp,
                    fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Medium,
                    color = fg,
                    maxLines = 1,
                    softWrap = false,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}

/**
 * Clean borderless filled search bar (no thick OutlinedTextField rectangle).
 */
@Composable
fun QzyriumSearchBar(
    value: String,
    onValueChange: (String) -> Unit,
    placeholder: String,
    modifier: Modifier = Modifier,
) {
    val c = LocalQzyriumColors.current
    var focused by remember { mutableStateOf(false) }

    Row(
        modifier = modifier
            .fillMaxWidth()
            .height(46.dp)
            .clip(RoundedCornerShape(12.dp))
            .background(c.card)
            .then(
                if (focused) Modifier.border(1.2.dp, c.primary.copy(alpha = 0.65f), RoundedCornerShape(12.dp)) else Modifier,
            )
            .padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Icon(
            imageVector = Icons.Rounded.Search,
            contentDescription = null,
            tint = if (focused) c.primary else c.mutedForeground,
            modifier = Modifier.size(18.dp),
        )
        Box(
            modifier = Modifier.weight(1f),
            contentAlignment = Alignment.CenterStart,
        ) {
            if (value.isEmpty()) {
                Text(
                    text = placeholder,
                    fontSize = 15.sp,
                    color = c.mutedForeground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            BasicTextField(
                value = value,
                onValueChange = onValueChange,
                singleLine = true,
                textStyle = TextStyle(
                    color = c.foreground,
                    fontSize = 15.sp,
                    fontFamily = FontFamily.SansSerif,
                ),
                cursorBrush = SolidColor(c.primary),
                modifier = Modifier
                    .fillMaxWidth()
                    .onFocusChanged { focused = it.isFocused },
            )
        }
        if (value.isNotEmpty()) {
            QzyriumIconButton(
                icon = Icons.Rounded.Close,
                contentDescription = tr("Очистить", "Clear"),
                onClick = { onValueChange("") },
                size = 28.dp,
                iconSize = 15.dp,
            )
        }
    }
}

/**
 * Clean modern modal dialog with a borderless circular `✕` close icon in the top-right corner
 * and no redundant bottom "Close/Cancel" button clutter.
 */
@Composable
fun QzyriumModalDialog(
    title: String,
    onDismiss: () -> Unit,
    primaryActionLabel: String? = null,
    onPrimaryAction: (() -> Unit)? = null,
    maxWidth: Dp = 460.dp,
    scrollable: Boolean = true,
    content: @Composable ColumnScope.() -> Unit,
) {
    val c = LocalQzyriumColors.current
    val isTv = LocalDeviceClass.current == UiDeviceClass.TV

    Dialog(
        onDismissRequest = onDismiss,
        properties = DialogProperties(usePlatformDefaultWidth = false),
    ) {
        Surface(
            modifier = Modifier
                .imePadding()
                .navigationBarsPadding()
                .padding(vertical = 12.dp)
                .fillMaxWidth(if (isTv) 0.56f else 0.92f)
                .widthIn(max = maxWidth)
                .heightIn(max = if (isTv) 480.dp else 640.dp),
            shape = RoundedCornerShape(20.dp),
            color = c.popover,
            border = BorderStroke(0.5.dp, c.border.copy(alpha = 0.5f)),
        ) {
            Column(modifier = Modifier.fillMaxWidth()) {
                // Header: Title on left + borderless circular `✕` in top-right
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(start = 20.dp, end = 12.dp, top = 14.dp, bottom = 10.dp),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = title,
                        fontSize = if (isTv) 19.sp else 18.sp,
                        fontWeight = FontWeight.SemiBold,
                        color = c.foreground,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f).padding(end = 8.dp),
                    )
                    QzyriumIconButton(
                        icon = Icons.Rounded.Close,
                        contentDescription = tr("Закрыть", "Close"),
                        onClick = onDismiss,
                        size = 40.dp,
                        iconSize = 18.dp,
                    )
                }

                val bodyMod = Modifier
                    .weight(1f, fill = false)
                    .fillMaxWidth()
                    .then(if (scrollable) Modifier.verticalScroll(rememberScrollState()) else Modifier)
                    .padding(horizontal = 20.dp, vertical = 12.dp)

                Column(
                    modifier = bodyMod,
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                    content = content,
                )

                if (primaryActionLabel != null && onPrimaryAction != null) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(start = 20.dp, end = 20.dp, bottom = 16.dp, top = 4.dp),
                        horizontalArrangement = Arrangement.End,
                    ) {
                        QzyriumFocusableChip(
                            label = primaryActionLabel,
                            active = true,
                            onClick = onPrimaryAction,
                        )
                    }
                }
            }
        }
    }
}

/**
 * Calm tonal surface card: NO default harsh gray border.
 * Border highlights cleanly ONLY when selected or focused on TV.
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
    var focused by remember { mutableStateOf(false) }

    val borderStroke = when {
        focused -> BorderStroke(2.dp, c.primary)
        selected -> BorderStroke(1.2.dp, c.primary.copy(alpha = 0.55f))
        else -> null
    }
    val bgColor by animateColorAsState(
        targetValue = when {
            focused -> mixColor(c.primary, 0.10f, c.card)
            selected -> mixColor(c.primary, 0.07f, c.card)
            else -> c.card
        },
        animationSpec = tween(120),
        label = "cardBg",
    )

    val shape = RoundedCornerShape(cornerRadius)
    val interactiveModifier = if (onClick != null) {
        modifier
            .clip(shape)
            .dpadClickable(onFocusChange = { focused = it }, onClick = onClick)
    } else {
        modifier
    }

    Surface(
        modifier = interactiveModifier,
        shape = shape,
        color = bgColor,
        border = borderStroke,
    ) {
        Column(
            modifier = Modifier.padding(contentPadding),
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
) {
    val c = LocalQzyriumColors.current
    val isTv = LocalDeviceClass.current == UiDeviceClass.TV
    var focused by remember { mutableStateOf(false) }

    val activeBg = accentColor ?: c.primary
    val activeFg = if (accentColor == c.destructive) c.destructiveForeground else c.primaryForeground
    val bgColor = when {
        active && ghost -> activeBg.copy(alpha = 0.16f)
        active && focused -> mixColor(c.foreground, 0.14f, activeBg)
        active -> activeBg
        focused -> c.primary.copy(alpha = 0.18f)
        ghost -> Color.Transparent
        accentColor != null -> accentColor.copy(alpha = 0.12f)
        else -> c.secondary.copy(alpha = 0.65f)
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
            .clip(RoundedCornerShape(10.dp))
            .background(bgColor)
            .then(
                if (focused) {
                    Modifier.border(
                        width = 1.8.dp,
                        color = if (active && !ghost) c.foreground else c.primary,
                        shape = RoundedCornerShape(10.dp),
                    )
                } else {
                    Modifier
                },
            )
            .dpadClickable(onFocusChange = { focused = it }, onClick = onClick)
            .padding(
                horizontal = if (isTv) 14.dp else if (ghost) 9.dp else 12.dp,
                vertical = if (isTv) 9.dp else if (ghost) 6.dp else 8.dp,
            ),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterHorizontally),
    ) {
        if (icon != null) {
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

/**
 * Flat-integrated glowing 4-state Power Button ported 1-to-1 from Desktop
 * `crates/qzyrium-gpui/src/components/power_button.rs`:
 * matte surface matching `c.card`, quiet border, tapered top-left neon rim arc,
 * and bold round-capped power symbol drawn directly on Canvas.
 */
private class CachedPowerButtonBitmap {
    var bitmap: Bitmap? = null
    var key: Int = 0
    var width: Int = 0
    var height: Int = 0

    fun getOrRender(
        w: Int,
        h: Int,
        btnDiameterPx: Float,
        density: Float,
        state: VpnConnectionState,
        focused: Boolean,
        isDark: Boolean,
        accent: Color,
        faceBg: Color,
        rimBorder: Color,
        foreground: Color,
        mutedForeground: Color,
        outerGlowAlpha: Float,
    ): Bitmap? {
        if (w <= 4 || h <= 4 || btnDiameterPx <= 4f) return null
        val running = state == VpnConnectionState.CONNECTED
        val switching = state == VpnConnectionState.CONNECTING
        var hash = w * 31 + h
        hash = hash * 31 + btnDiameterPx.toInt()
        hash = hash * 31 + state.ordinal
        hash = hash * 31 + if (focused) 1 else 0
        hash = hash * 31 + if (isDark) 1 else 0
        hash = hash * 31 + accent.toArgb()
        hash = hash * 31 + faceBg.toArgb()
        hash = hash * 31 + rimBorder.toArgb()
        hash = hash * 31 + foreground.toArgb()
        hash = hash * 31 + mutedForeground.toArgb()
        val existing = bitmap
        if (existing != null && !existing.isRecycled && width == w && height == h && key == hash) {
            return existing
        }
        val target = if (existing != null && !existing.isRecycled && width == w && height == h) {
            existing.eraseColor(android.graphics.Color.TRANSPARENT)
            existing
        } else {
            existing?.recycle()
            runCatching { Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888) }.getOrNull() ?: return null
        }

        val canvas = AndroidCanvas(target)
        val paint = Paint(Paint.ANTI_ALIAS_FLAG)
        val cx = w * 0.5f
        val cy = h * 0.5f
        val outerRadius = min(w, h) * 0.5f
        val btnRadius = btnDiameterPx * 0.5f
        val d = btnDiameterPx

        // 1. Soft directional outer halo shifted toward top-left neon highlight
        if (outerGlowAlpha > 0.005f) {
            val glowShift = btnRadius * 0.14f
            val gx = cx - glowShift
            val gy = cy - glowShift
            paint.style = Paint.Style.FILL
            paint.shader = RadialGradient(
                gx,
                gy,
                outerRadius.coerceAtLeast(1f),
                intArrayOf(
                    accent.copy(alpha = outerGlowAlpha).toArgb(),
                    accent.copy(alpha = outerGlowAlpha * 0.42f).toArgb(),
                    android.graphics.Color.TRANSPARENT,
                ),
                floatArrayOf(0f, 0.62f, 1f),
                Shader.TileMode.CLAMP,
            )
            canvas.drawCircle(gx, gy, outerRadius, paint)
            paint.shader = null
        }

        if (focused) {
            paint.style = Paint.Style.STROKE
            paint.strokeWidth = 2f * density
            paint.color = (if (running) foreground.copy(alpha = 0.85f) else accent.copy(alpha = 0.90f)).toArgb()
            canvas.drawCircle(cx, cy, btnRadius + 4f * density, paint)
        }

        // 2. Matte circular face + subtle border
        paint.style = Paint.Style.FILL
        paint.color = faceBg.toArgb()
        canvas.drawCircle(cx, cy, btnRadius, paint)

        paint.style = Paint.Style.STROKE
        paint.strokeWidth = 1f * density
        paint.color = rimBorder.toArgb()
        canvas.drawCircle(cx, cy, btnRadius - 0.5f * density, paint)

        // 3. Tapered top-left neon rim arc (clipped inside circular face)
        canvas.save()
        val clipPath = android.graphics.Path().apply {
            addCircle(cx, cy, btnRadius, android.graphics.Path.Direction.CW)
        }
        canvas.clipPath(clipPath)

        val arcColor: Color
        val coreAlpha: Float
        val bloomAlpha: Float
        when (state) {
            VpnConnectionState.CONNECTED -> {
                arcColor = accent
                coreAlpha = 1.0f
                bloomAlpha = if (focused) 1.0f else 0.92f
            }
            VpnConnectionState.ERROR -> {
                arcColor = accent
                coreAlpha = if (focused) 1.0f else 0.95f
                bloomAlpha = if (focused) 0.95f else 0.85f
            }
            VpnConnectionState.CONNECTING -> {
                arcColor = accent
                coreAlpha = 0.78f
                bloomAlpha = 0.70f
            }
            VpnConnectionState.DISCONNECTED -> {
                if (focused) {
                    arcColor = accent
                    coreAlpha = 0.82f
                    bloomAlpha = 0.65f
                } else {
                    arcColor = foreground
                    coreAlpha = if (isDark) 0.14f else 0.12f
                    bloomAlpha = 0.0f
                }
            }
        }

        paint.style = Paint.Style.STROKE
        paint.strokeCap = Paint.Cap.ROUND
        val arcRadius = (btnRadius - (d * 0.014f).coerceAtLeast(1.0f)).coerceAtLeast(2.0f)
        val startRad = (148.0 * PI / 180.0).toFloat()
        val endRad = (312.0 * PI / 180.0).toFloat()
        val steps = if (d >= 120f) 44 else 28
        val stepAngle = (endRad - startRad) / steps.toFloat()

        for (i in 0 until steps) {
            val t = (i + 0.5f) / steps.toFloat()
            val bell = sin(PI * t).toFloat().coerceAtLeast(0f).pow(1.65f)
            if (bell < 0.02f) continue

            val a0 = startRad + i * stepAngle
            val a1 = a0 + stepAngle * 1.14f
            val x0 = cx + arcRadius * cos(a0)
            val y0 = cy + arcRadius * sin(a0)
            val x1 = cx + arcRadius * cos(a1)
            val y1 = cy + arcRadius * sin(a1)

            if (bloomAlpha > 0.01f) {
                val bloomR = (arcRadius - (d * 0.015f).coerceAtLeast(0.8f)).coerceAtLeast(1.0f)
                paint.color = arcColor.copy(alpha = bell * bloomAlpha * 0.18f).toArgb()
                paint.strokeWidth = (d * 0.072f).coerceAtLeast(3.2f)
                canvas.drawLine(
                    cx + bloomR * cos(a0),
                    cy + bloomR * sin(a0),
                    cx + bloomR * cos(a1),
                    cy + bloomR * sin(a1),
                    paint,
                )
                paint.color = arcColor.copy(alpha = bell * bloomAlpha * 0.48f).toArgb()
                paint.strokeWidth = (d * 0.036f).coerceAtLeast(2.0f)
                canvas.drawLine(x0, y0, x1, y1, paint)
            }

            val coreW = (d * 0.021f).coerceAtLeast(1.3f) * (0.45f + 0.55f * bell)
            val coreCol = if (bloomAlpha > 0.01f) {
                mixColor(Color.White, (if (isDark) 0.52f else 0.30f) * bell, arcColor)
            } else {
                arcColor
            }
            paint.color = coreCol.copy(alpha = bell * coreAlpha).toArgb()
            paint.strokeWidth = coreW
            canvas.drawLine(x0, y0, x1, y1, paint)
        }
        canvas.restore()

        // 4. Static center power glyph (omitted while CONNECTING so live spinner draws on top)
        if (!switching) {
            val iconR = d * 0.21f
            val iconSw = (d * 0.056f).coerceAtLeast(2.4f)
            val iconColor: Color
            val iconGlow: Float
            when (state) {
                VpnConnectionState.CONNECTED -> {
                    iconColor = if (focused) mixColor(Color.White, 0.12f, accent) else accent
                    iconGlow = if (focused) 0.24f else 0.18f
                }
                VpnConnectionState.ERROR -> {
                    iconColor = accent
                    iconGlow = if (focused) 0.22f else 0.16f
                }
                else -> {
                    if (focused) {
                        iconColor = accent
                        iconGlow = 0.16f
                    } else {
                        iconColor = mixColor(foreground, 0.30f, mutedForeground)
                        iconGlow = 0.0f
                    }
                }
            }

            val arcRect = RectF(cx - iconR, cy - iconR, cx + iconR, cy + iconR)
            fun drawGlyph(sw: Float, col: Color) {
                paint.style = Paint.Style.STROKE
                paint.strokeCap = Paint.Cap.ROUND
                paint.strokeWidth = sw
                paint.color = col.toArgb()
                canvas.drawArc(arcRect, -50f, 280f, false, paint)
                canvas.drawLine(cx, cy - iconR * 1.14f, cx, cy - iconR * 0.08f, paint)
            }

            if (iconGlow > 0.01f) {
                drawGlyph(iconSw * 2.0f, accent.copy(alpha = iconGlow * 0.42f))
                drawGlyph(iconSw * 1.4f, accent.copy(alpha = iconGlow * 0.60f))
            }
            drawGlyph(iconSw, iconColor)
        }

        bitmap = target
        width = w
        height = h
        key = hash
        return target
    }

    fun recycle() {
        bitmap?.recycle()
        bitmap = null
        width = 0
        height = 0
        key = 0
    }
}

/**
 * Flat-integrated Qzyrium Power Button matching Desktop
 * `crates/qzyrium-gpui/src/components/power_button.rs`:
 * pre-renders static glow, matte surface, tapered top-left neon rim arc, and power glyph into
 * a cached offscreen Bitmap (1 drawBitmap/frame instead of 140+ Skia line draw calls).
 */
@Composable
fun DesktopPowerButton(
    state: VpnConnectionState,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    size: Dp = 128.dp,
) {
    val c = LocalQzyriumColors.current
    var focused by remember { mutableStateOf(false) }
    val switching = state == VpnConnectionState.CONNECTING
    val isError = state == VpnConnectionState.ERROR

    val accent = if (isError) c.destructive else c.primary
    val baseFace = if (isError) {
        mixColor(accent, 0.06f, mixColor(c.muted, 0.35f, c.card))
    } else {
        mixColor(c.muted, if (c.isDark) 0.42f else 0.32f, c.card)
    }

    val faceBg = if (focused && !switching) {
        mixColor(accent, if (c.isDark) 0.09f else 0.07f, baseFace)
    } else {
        baseFace
    }
    val rimBorder = if (focused && !switching) {
        mixColor(accent, 0.25f, c.border)
    } else {
        c.border.copy(alpha = if (c.isDark) 0.70f else 0.85f)
    }

    val spinAngleState = if (switching) {
        val spinTransition = rememberInfiniteTransition(label = "powerSpin")
        spinTransition.animateFloat(
            initialValue = 0f,
            targetValue = 360f,
            animationSpec = infiniteRepeatable(
                animation = tween(950, easing = LinearEasing),
                repeatMode = RepeatMode.Restart,
            ),
            label = "spinAngle",
        )
    } else {
        null
    }

    val outerGlowAlpha = when (state) {
        VpnConnectionState.CONNECTED -> if (focused) 0.34f else 0.24f
        VpnConnectionState.ERROR -> if (focused) 0.32f else 0.22f
        VpnConnectionState.CONNECTING -> 0.18f
        VpnConnectionState.DISCONNECTED -> if (focused) (if (c.isDark) 0.22f else 0.16f) else 0f
    }
    val toggleDesc = tr("Переключить VPN", "Toggle VPN")
    val buttonSize = size
    val bitmapCache = remember { CachedPowerButtonBitmap() }
    DisposableEffect(Unit) {
        onDispose { bitmapCache.recycle() }
    }

    Box(
        modifier = modifier
            .size(buttonSize + 20.dp)
            .graphicsLayer {}
            .drawWithCache {
                val cached = bitmapCache.getOrRender(
                    w = this.size.width.toInt(),
                    h = this.size.height.toInt(),
                    btnDiameterPx = buttonSize.toPx(),
                    density = this.density,
                    state = state,
                    focused = focused,
                    isDark = c.isDark,
                    accent = accent,
                    faceBg = faceBg,
                    rimBorder = rimBorder,
                    foreground = c.foreground,
                    mutedForeground = c.mutedForeground,
                    outerGlowAlpha = outerGlowAlpha,
                )
                val d = buttonSize.toPx()
                val cx = this.size.width * 0.5f
                val cy = this.size.height * 0.5f
                val iconR = d * 0.21f
                val iconSw = (d * 0.056f).coerceAtLeast(2.4f)
                val spinTopLeft = Offset(cx - iconR, cy - iconR)
                val spinSize = Size(iconR * 2f, iconR * 2f)
                val outerStroke = Stroke(width = iconSw * 1.8f, cap = StrokeCap.Round)
                val innerStroke = Stroke(width = iconSw, cap = StrokeCap.Round)

                onDrawBehind {
                    if (cached != null && !cached.isRecycled) {
                        drawIntoCanvas { canvas ->
                            canvas.nativeCanvas.drawBitmap(cached, 0f, 0f, null)
                        }
                    }
                    if (spinAngleState != null) {
                        val angle = spinAngleState.value
                        drawArc(
                            color = accent.copy(alpha = 0.22f),
                            startAngle = angle,
                            sweepAngle = 265f,
                            useCenter = false,
                            topLeft = spinTopLeft,
                            size = spinSize,
                            style = outerStroke,
                        )
                        drawArc(
                            color = accent,
                            startAngle = angle,
                            sweepAngle = 265f,
                            useCenter = false,
                            topLeft = spinTopLeft,
                            size = spinSize,
                            style = innerStroke,
                        )
                    }
                }
            },
        contentAlignment = Alignment.Center,
    ) {
        Box(
            modifier = Modifier
                .size(buttonSize + 10.dp)
                .clip(CircleShape)
                .semantics {
                    contentDescription = toggleDesc
                    role = Role.Button
                }
                .dpadClickable(
                    // Stay enabled during CONNECTING so tapping cancels a stalled connection and TV focus never ejects.
                    enabled = true,
                    onFocusChange = { focused = it },
                    onClick = onClick,
                ),
        )
    }
}

/**
 * Exact Desktop Sidebar VPN ripple dot rendered in draw phase (zero layout/recomposition per frame).
 */
@Composable
fun VpnStatusDot(
    state: VpnConnectionState,
    modifier: Modifier = Modifier,
) {
    val c = LocalQzyriumColors.current
    val dotColor = when (state) {
        VpnConnectionState.CONNECTED -> c.success
        VpnConnectionState.CONNECTING -> c.warning
        VpnConnectionState.ERROR -> c.destructive
        VpnConnectionState.DISCONNECTED -> c.mutedForeground
    }
    // Animate ripple only during transient CONNECTING state; keep CONNECTED static (0 FPS idle
    // so mobile LTPO displays & GPU drop to idle power state instead of spinning 60-120fps forever).
    val hasRipple = state == VpnConnectionState.CONNECTING

    val progressState = if (hasRipple) {
        val rippleAnim = rememberInfiniteTransition(label = "vpnRipple")
        rippleAnim.animateFloat(
            initialValue = 0f,
            targetValue = 1f,
            animationSpec = infiniteRepeatable(
                animation = tween(1250),
                repeatMode = RepeatMode.Restart,
            ),
            label = "rippleProgress",
        )
    } else {
        null
    }

    Canvas(modifier = modifier.size(18.dp)) {
        val center = Offset(size.width * 0.5f, size.height * 0.5f)
        if (progressState != null) {
            val p = progressState.value
            val ringRadius = (4.5f + 4.0f * p).dp.toPx()
            drawCircle(
                color = dotColor.copy(alpha = 0.6f * (1f - p)),
                radius = ringRadius,
                center = center,
                style = Stroke(width = 1.dp.toPx()),
            )
        } else if (state == VpnConnectionState.CONNECTED) {
            drawCircle(
                color = dotColor.copy(alpha = 0.22f),
                radius = 7.dp.toPx(),
                center = center,
            )
        }
        drawCircle(
            color = dotColor,
            radius = 4.dp.toPx(),
            center = center,
        )
    }
}

/**
 * Borderless recessed Rule / Global compact icon toggle (`sidebar.rs`).
 */
@Composable
fun DesktopRoutingToggle(
    selected: RoutingMode,
    onSelect: (RoutingMode) -> Unit,
    modifier: Modifier = Modifier,
) {
    val c = LocalQzyriumColors.current
    Row(
        modifier = modifier
            .clip(RoundedCornerShape(9.dp))
            .background(c.muted.copy(alpha = 0.72f))
            .padding(3.dp),
        horizontalArrangement = Arrangement.spacedBy(2.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        RoutingToggleIconButton(
            iconRes = R.drawable.ic_tabler_route,
            contentDescription = tr("Правила", "Rule"),
            active = selected == RoutingMode.RULE,
            onClick = { onSelect(RoutingMode.RULE) },
        )
        RoutingToggleIconButton(
            iconRes = R.drawable.ic_tabler_world,
            contentDescription = tr("Глобальный", "Global"),
            active = selected == RoutingMode.GLOBAL,
            onClick = { onSelect(RoutingMode.GLOBAL) },
        )
    }
}

@Composable
private fun RoutingToggleIconButton(
    iconRes: Int,
    contentDescription: String,
    active: Boolean,
    onClick: () -> Unit,
) {
    val c = LocalQzyriumColors.current
    var focused by remember { mutableStateOf(false) }
    Box(
        modifier = Modifier
            .size(width = 32.dp, height = 28.dp)
            .clip(RoundedCornerShape(7.dp))
            .background(if (active) c.card else Color.Transparent)
            .then(
                if (focused) {
                    Modifier.border(1.5.dp, c.primary, RoundedCornerShape(7.dp))
                } else {
                    Modifier
                },
            )
            .dpadClickable(onFocusChange = { focused = it }, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            painter = painterResource(id = iconRes),
            contentDescription = contentDescription,
            tint = if (active) c.primary else c.mutedForeground,
            modifier = Modifier.size(16.dp),
        )
    }
}

@Composable
fun DesktopSwitch(
    checked: Boolean,
    onCheckedChange: ((Boolean) -> Unit)?,
    modifier: Modifier = Modifier,
    focusable: Boolean = onCheckedChange != null,
) {
    val c = LocalQzyriumColors.current
    var focused by remember { mutableStateOf(false) }
    Switch(
        checked = checked,
        onCheckedChange = if (focusable) onCheckedChange else null,
        modifier = modifier
            .then(
                if (!focusable) {
                    Modifier.focusProperties { canFocus = false }
                } else {
                    Modifier
                        .onFocusChanged { focused = it.isFocused || it.hasFocus }
                        .then(
                            if (focused) {
                                Modifier.border(2.dp, c.primary, RoundedCornerShape(99.dp))
                            } else {
                                Modifier
                            },
                        )
                },
            ),
        colors = SwitchDefaults.colors(
            checkedThumbColor = c.primaryForeground,
            checkedTrackColor = c.primary,
            checkedBorderColor = Color.Transparent,
            uncheckedThumbColor = c.mutedForeground,
            uncheckedTrackColor = c.muted,
            uncheckedBorderColor = Color.Transparent,
        ),
    )
}

@Composable
fun DesktopTextField(
    value: String,
    onValueChange: (String) -> Unit,
    modifier: Modifier = Modifier,
    placeholder: String? = null,
    label: String? = null,
    singleLine: Boolean = true,
    minLines: Int = 1,
    maxLines: Int = if (singleLine) 1 else Int.MAX_VALUE,
    monospace: Boolean = false,
    keyboardOptions: KeyboardOptions = KeyboardOptions.Default,
) {
    val c = LocalQzyriumColors.current
    OutlinedTextField(
        value = value,
        onValueChange = onValueChange,
        singleLine = singleLine,
        minLines = minLines,
        maxLines = maxLines,
        keyboardOptions = keyboardOptions,
        textStyle = TextStyle(
            color = c.foreground,
            fontSize = 15.sp,
            fontFamily = if (monospace) FontFamily.Monospace else FontFamily.SansSerif,
        ),
        placeholder = placeholder?.let {
            { Text(it, color = c.mutedForeground, fontSize = 15.sp, maxLines = 1, overflow = TextOverflow.Ellipsis) }
        },
        label = label?.let {
            { Text(it, color = c.mutedForeground, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis) }
        },
        shape = RoundedCornerShape(10.dp),
        colors = OutlinedTextFieldDefaults.colors(
            focusedBorderColor = c.primary,
            unfocusedBorderColor = c.border.copy(alpha = 0.45f),
            focusedContainerColor = c.background,
            unfocusedContainerColor = c.background,
            cursorColor = c.primary,
            focusedTextColor = c.foreground,
            unfocusedTextColor = c.foreground,
        ),
        modifier = modifier,
    )
}

@Composable
fun SubscriptionUsageBar(
    usage: SubscriptionUsage,
    modifier: Modifier = Modifier,
) {
    val c = LocalQzyriumColors.current
    val ratio = usage.ratio
    val barColor = when {
        ratio >= 0.9f -> c.destructive
        ratio >= 0.75f -> c.warning
        else -> c.primary
    }
    Column(modifier = modifier.fillMaxWidth()) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = tr("Использовано трафика", "Traffic used"),
                fontSize = 13.sp,
                color = c.mutedForeground,
                maxLines = 1,
            )
            Text(
                text = if (usage.total > 0) {
                    "${formatBytes(usage.used)} / ${formatBytes(usage.total)}"
                } else {
                    tr("Безлимит", "Unlimited")
                },
                fontSize = 13.sp,
                fontFamily = FontFamily.Monospace,
                color = if (usage.total > 0) c.mutedForeground else barColor,
                maxLines = 1,
            )
        }
        if (usage.total > 0) {
            Spacer(Modifier.height(6.dp))
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(4.dp)
                    .clip(RoundedCornerShape(99.dp))
                    .background(c.muted),
            ) {
                Box(
                    modifier = Modifier
                        .fillMaxWidth(ratio.coerceIn(0.02f, 1f))
                        .height(4.dp)
                        .clip(RoundedCornerShape(99.dp))
                        .background(barColor),
                )
            }
        }
    }
}

@Composable
fun QrCodeCanvas(
    content: String,
    size: Dp = 180.dp,
    modifier: Modifier = Modifier,
) {
    val matrix = remember(content) { SimpleQrEncoder.encode(content) }
    if (matrix == null || matrix.isEmpty()) {
        Box(
            modifier = modifier
                .size(size)
                .clip(RoundedCornerShape(12.dp))
                .background(Color.White),
            contentAlignment = Alignment.Center,
        ) {
            Text(content, color = Color.Black, fontSize = 14.sp, modifier = Modifier.padding(12.dp))
        }
        return
    }
    Box(
        modifier = modifier
            .size(size)
            .clip(RoundedCornerShape(12.dp))
            .background(Color.White)
            .padding(10.dp),
    ) {
        Canvas(modifier = Modifier.size(size - 20.dp)) {
            val n = matrix.size
            val cell = this.size.width / n.toFloat()
            for (r in 0 until n) {
                for (col in 0 until n) {
                    if (matrix[r][col]) {
                        drawRect(
                            color = Color.Black,
                            topLeft = Offset(col * cell, r * cell),
                            size = Size(cell + 0.5f, cell + 0.5f),
                        )
                    }
                }
            }
        }
    }
}

@Composable
fun DelayBadge(delayMs: Int?) {
    val c = LocalQzyriumColors.current
    val (text, color) = when {
        delayMs == null -> "—" to c.mutedForeground.copy(alpha = 0.65f)
        delayMs <= 0 -> tr("Таймаут", "Timeout") to c.destructive
        delayMs < 180 -> "${delayMs} ms" to c.primary
        delayMs < 450 -> "${delayMs} ms" to c.warning
        else -> "${delayMs} ms" to c.destructive
    }
    Text(
        text = text,
        fontSize = 13.sp,
        fontFamily = FontFamily.Monospace,
        fontWeight = FontWeight.Medium,
        color = color,
        maxLines = 1,
        softWrap = false,
    )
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
 * Subscription/Profile icon rendering the provider logo from `profile-logo` / `x-profile-logo`
 * HTTP headers when available (cached via `ProfileLogoCache`), falling back seamlessly to the
 * remote/local vector icon.
 */
@Composable
fun ProfileAvatar(
    logo: String?,
    isRemote: Boolean,
    size: Dp,
    modifier: Modifier = Modifier,
    showBadgeBackground: Boolean = false,
) {
    val c = LocalQzyriumColors.current
    val context = LocalContext.current
    var bitmap by remember(logo) { mutableStateOf(ProfileLogoCache.peek(logo)) }

    LaunchedEffect(logo) {
        if (!logo.isNullOrBlank() && bitmap == null) {
            bitmap = ProfileLogoCache.loadOrFetch(context, logo)
        }
    }

    val loaded = bitmap
    if (loaded != null) {
        Image(
            bitmap = loaded,
            contentDescription = null,
            contentScale = ContentScale.Crop,
            modifier = modifier
                .size(size)
                .clip(RoundedCornerShape(if (size >= 30.dp) 10.dp else 6.dp)),
        )
    } else if (showBadgeBackground) {
        Box(
            modifier = modifier
                .size(size)
                .clip(CircleShape)
                .background((if (isRemote) c.primary else c.warning).copy(alpha = 0.14f)),
            contentAlignment = Alignment.Center,
        ) {
            if (isRemote) {
                Icon(
                    painter = painterResource(id = R.drawable.ic_tabler_world),
                    contentDescription = null,
                    tint = c.primary,
                    modifier = Modifier.size(size * 0.56f),
                )
            } else {
                Icon(
                    imageVector = Icons.Rounded.Code,
                    contentDescription = null,
                    tint = c.warning,
                    modifier = Modifier.size(size * 0.56f),
                )
            }
        }
    } else if (isRemote) {
        Icon(
            painter = painterResource(id = R.drawable.ic_tabler_world),
            contentDescription = null,
            tint = c.primary,
            modifier = modifier.size(size),
        )
    } else {
        Icon(
            imageVector = Icons.Rounded.Code,
            contentDescription = null,
            tint = c.warning,
            modifier = modifier.size(size),
        )
    }
}

/**
 * Cached remote icon for Clash proxy groups and nested-group proxy tiles
 * (matches Desktop `crates/qzyrium-gpui/src/pages/proxies.rs` group & node icons).
 */
@Composable
fun ProxyIconImage(
    iconUrl: String?,
    size: Dp,
    modifier: Modifier = Modifier,
    cornerRadius: Dp = 6.dp,
    proxyPort: Int? = null,
    showFallbackPlaceholder: Boolean = false,
) {
    val c = LocalQzyriumColors.current
    val context = LocalContext.current
    var bitmap by remember(iconUrl) { mutableStateOf(ProfileLogoCache.peek(iconUrl)) }

    LaunchedEffect(iconUrl, proxyPort) {
        if (!iconUrl.isNullOrBlank() && bitmap == null) {
            bitmap = ProfileLogoCache.loadOrFetch(
                context = context,
                logoSource = iconUrl,
                proxyPort = proxyPort,
            )
        }
    }

    val loaded = bitmap
    if (loaded != null) {
        Image(
            bitmap = loaded,
            contentDescription = null,
            contentScale = ContentScale.Fit,
            modifier = modifier
                .size(size)
                .clip(RoundedCornerShape(cornerRadius)),
        )
    } else if (showFallbackPlaceholder) {
        Box(
            modifier = modifier
                .size(size)
                .clip(RoundedCornerShape(cornerRadius))
                .background(c.muted.copy(alpha = 0.65f)),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                painter = painterResource(id = R.drawable.ic_tabler_world),
                contentDescription = null,
                tint = c.mutedForeground,
                modifier = Modifier.size(size * 0.54f),
            )
        }
    }
}
