package com.qzyrium.vpn.ui.components

import android.graphics.Bitmap
import android.graphics.Canvas as AndroidCanvas
import android.graphics.Paint
import android.graphics.RadialGradient
import android.graphics.RectF
import android.graphics.Shader
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.qzyrium.vpn.data.VpnConnectionState
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.mixColor
import com.qzyrium.vpn.ui.theme.tr
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.min
import kotlin.math.pow
import kotlin.math.sin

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
