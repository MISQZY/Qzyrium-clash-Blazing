package com.qzyrium.vpn.ui.components

import android.animation.ValueAnimator
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas as AndroidCanvas
import android.graphics.Paint
import android.graphics.Path as AndroidPath
import android.graphics.RadialGradient
import android.graphics.RectF
import android.graphics.Shader
import android.os.Build
import android.os.SystemClock
import android.provider.Settings
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.PointerEventType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import com.qzyrium.vpn.data.VpnConnectionState
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.cardBorderColor
import com.qzyrium.vpn.ui.theme.mixColor
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.exp
import kotlin.math.min
import kotlin.math.pow
import kotlin.math.sin
import com.qzyrium.vpn.R
import com.qzyrium.vpn.ui.theme.resStr

internal const val POWER_REST_ARC_ANGLE: Float = (230.0 * PI / 180.0).toFloat()
private const val TWO_PI: Float = (2.0 * PI).toFloat()
private const val ORBIT_DOT_COUNT: Int = 36

private val ORBIT_UNIT_ANGLES = FloatArray(ORBIT_DOT_COUNT) { i -> (i.toFloat() / ORBIT_DOT_COUNT) * TWO_PI }
private val ORBIT_UNIT_COS = FloatArray(ORBIT_DOT_COUNT) { i -> cos(ORBIT_UNIT_ANGLES[i]) }
private val ORBIT_UNIT_SIN = FloatArray(ORBIT_DOT_COUNT) { i -> sin(ORBIT_UNIT_ANGLES[i]) }

internal fun wrapAngleDiff(diff: Float): Float {
    var d = ((diff + PI.toFloat()) % TWO_PI + TWO_PI) % TWO_PI - PI.toFloat()
    if (d <= -PI.toFloat()) {
        d += TWO_PI
    }
    return d
}

internal data class PowerButtonMotionState(
    var active: Boolean = false,
    var pressed: Boolean = false,
    var hoverT: Float = 0f,
    var pressT: Float = 0f,
    var rimAngle: Float = POWER_REST_ARC_ANGLE,
    var targetAngle: Float = POWER_REST_ARC_ANGLE,
)

/**
 * Exact spring/exponential physics ported from Desktop `power_button.rs::step_motion`.
 * Returns `true` while motion is still converging and needs another VSync frame.
 */
internal fun stepPowerButtonMotion(
    motion: PowerButtonMotionState,
    dt: Float,
    animate: Boolean,
): Boolean {
    val hoverTarget = if (motion.active) 1f else 0f
    val pressTarget = if (motion.pressed) 1f else 0f

    if (!animate) {
        motion.hoverT = hoverTarget
        motion.pressT = pressTarget
        motion.rimAngle = motion.targetAngle
        return false
    }

    val safeDt = dt.coerceIn(0.001f, 0.05f)
    var animating = false

    val dh = hoverTarget - motion.hoverT
    if (abs(dh) > 0.003f) {
        val rate = if (hoverTarget > motion.hoverT) 16.0f else 10.5f
        motion.hoverT += dh * (1f - exp(-safeDt * rate))
        animating = true
    } else {
        motion.hoverT = hoverTarget
    }

    val dp = pressTarget - motion.pressT
    if (abs(dp) > 0.003f) {
        val rate = if (pressTarget > motion.pressT) 28.0f else 18.0f
        motion.pressT += dp * (1f - exp(-safeDt * rate))
        animating = true
    } else {
        motion.pressT = pressTarget
    }

    val da = wrapAngleDiff(motion.targetAngle - motion.rimAngle)
    if (abs(da) > 0.004f) {
        val rate = if (motion.active) 13.0f else 8.5f
        motion.rimAngle += da * (1f - exp(-safeDt * rate))
        animating = true
    } else {
        motion.rimAngle = motion.targetAngle
    }

    return animating
}

private fun lerp(a: Float, b: Float, t: Float): Float = a + (b - a) * t

private fun powerAnimatorsEnabled(context: Context): Boolean =
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
        ValueAnimator.areAnimatorsEnabled()
    } else {
        runCatching {
            Settings.Global.getFloat(
                context.contentResolver,
                Settings.Global.ANIMATOR_DURATION_SCALE,
                1f,
            ) > 0f
        }.getOrDefault(true)
    }

/**
 * Flat-integrated glowing 4-state Power Button ported 1-to-1 from Desktop
 * `crates/qzyrium-gpui/src/components/power_button.rs`:
 * matte surface matching `c.card`, quiet `cardBorderColor(c)`, magnetic tapered neon rim arc,
 * 36-dot orbital ring on large buttons during hover/focus/press, smooth tactile press physics,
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
        isDark: Boolean,
        accent: Color,
        faceBg: Color,
        rimBorder: Color,
        foreground: Color,
        mutedForeground: Color,
        outerGlowAlpha: Float,
    ): Bitmap? {
        if (w <= 4 || h <= 4 || btnDiameterPx <= 4f) return null
        val switching = state == VpnConnectionState.CONNECTING
        var hash = w * 31 + h
        hash = hash * 31 + btnDiameterPx.toInt()
        hash = hash * 31 + state.ordinal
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
        val target = runCatching { Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888) }.getOrNull() ?: return null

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
        val clipPath = AndroidPath().apply {
            addCircle(cx, cy, btnRadius, AndroidPath.Direction.CW)
        }
        canvas.clipPath(clipPath)

        val arcColor: Color
        val coreAlpha: Float
        val bloomAlpha: Float
        when (state) {
            VpnConnectionState.CONNECTED -> {
                arcColor = accent
                coreAlpha = 1.0f
                bloomAlpha = 0.92f
            }
            VpnConnectionState.ERROR -> {
                arcColor = accent
                coreAlpha = 0.95f
                bloomAlpha = 0.85f
            }
            VpnConnectionState.CONNECTING -> {
                arcColor = accent
                coreAlpha = 0.78f
                bloomAlpha = 0.70f
            }
            VpnConnectionState.DISCONNECTED -> {
                arcColor = foreground
                coreAlpha = if (isDark) 0.14f else 0.12f
                bloomAlpha = 0.0f
            }
        }

        paint.style = Paint.Style.STROKE
        val arcRadius = (btnRadius - (d * 0.014f).coerceAtLeast(1.0f)).coerceAtLeast(2.0f)
        val bloomR = (arcRadius - (d * 0.015f).coerceAtLeast(0.8f)).coerceAtLeast(1.0f)
        val coreArcBounds = RectF(cx - arcRadius, cy - arcRadius, cx + arcRadius, cy + arcRadius)
        val bloomArcBounds = RectF(cx - bloomR, cy - bloomR, cx + bloomR, cy + bloomR)
        val startDeg = 148f
        val endDeg = 312f
        val steps = if (d >= 120f) 44 else 28
        val stepDeg = (endDeg - startDeg) / steps.toFloat()

        for (i in 0 until steps) {
            val t = (i + 0.5f) / steps.toFloat()
            val bell = sin(PI * t).toFloat().coerceAtLeast(0f).pow(1.65f)
            if (bell < 0.02f) continue

            val segStartDeg = startDeg + i * stepDeg
            val isEndpoint = i == 0 || i == steps - 1
            val segSweepDeg = if (isEndpoint) stepDeg else stepDeg * 1.12f
            paint.strokeCap = if (isEndpoint) Paint.Cap.ROUND else Paint.Cap.BUTT

            if (bloomAlpha > 0.01f) {
                paint.color = arcColor.copy(alpha = bell * bloomAlpha * 0.18f).toArgb()
                paint.strokeWidth = (d * 0.072f).coerceAtLeast(3.2f)
                canvas.drawArc(bloomArcBounds, segStartDeg, segSweepDeg, false, paint)
                paint.color = arcColor.copy(alpha = bell * bloomAlpha * 0.48f).toArgb()
                paint.strokeWidth = (d * 0.036f).coerceAtLeast(2.0f)
                canvas.drawArc(coreArcBounds, segStartDeg, segSweepDeg, false, paint)
            }

            val coreW = (d * 0.021f).coerceAtLeast(1.3f) * (0.45f + 0.55f * bell)
            val coreCol = if (bloomAlpha > 0.01f) {
                mixColor(Color.White, (if (isDark) 0.52f else 0.30f) * bell, arcColor)
            } else {
                arcColor
            }
            paint.color = coreCol.copy(alpha = bell * coreAlpha).toArgb()
            paint.strokeWidth = coreW
            canvas.drawArc(coreArcBounds, segStartDeg, segSweepDeg, false, paint)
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
                    iconColor = accent
                    iconGlow = 0.18f
                }
                VpnConnectionState.ERROR -> {
                    iconColor = accent
                    iconGlow = 0.16f
                }
                else -> {
                    iconColor = mixColor(foreground, 0.30f, mutedForeground)
                    iconGlow = 0.0f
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

    fun clear() {
        bitmap = null
        width = 0
        height = 0
        key = 0
    }
}

/**
 * Flat-integrated Qzyrium Power Button matching Desktop
 * `crates/qzyrium-gpui/src/components/power_button.rs`:
 * - Uses `CachedPowerButtonBitmap` fast-path (1 `drawBitmap`) at rest with 0 FPS idle suspension.
 * - Transitions seamlessly to dynamic magnetic rim arc, 36-dot orbital ring (large buttons),
 *   directional dual-layer glow, and tactile press scaling during hover, focus, or press.
 */
@Composable
fun DesktopPowerButton(
    state: VpnConnectionState,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    size: Dp = 128.dp,
    focusRequester: FocusRequester? = null,
    onInteractionPreviewChanged: ((Boolean) -> Unit)? = null,
) {
    val c = LocalQzyriumColors.current
    val context = LocalContext.current
    val lifecycleOwner = LocalLifecycleOwner.current
    val focusedState = remember { mutableStateOf(false) }
    val pointerHoveredState = remember { mutableStateOf(false) }
    val pointerPressedState = remember { mutableStateOf(false) }
    val keyPressedState = remember { mutableStateOf(false) }
    val interactionSource = remember { MutableInteractionSource() }

    val running = state == VpnConnectionState.CONNECTED
    val switching = state == VpnConnectionState.CONNECTING
    val isError = state == VpnConnectionState.ERROR

    val accent = if (isError) c.destructive else c.primary
    val baseFaceBg = if (isError) {
        mixColor(accent, 0.06f, mixColor(c.muted, 0.35f, c.card))
    } else {
        mixColor(c.muted, if (c.isDark) 0.42f else 0.32f, c.card)
    }
    val hoverFaceBg = mixColor(accent, if (c.isDark) 0.12f else 0.09f, baseFaceBg)
    val pressTint = mixColor(accent, 0.18f, if (c.isDark) Color.Black else c.foreground)
    val rimBorder = cardBorderColor(c)
    val hoverBorder = accent.copy(alpha = 0.55f)

    val motion = remember { PowerButtonMotionState() }
    val switchingRef = remember { BooleanArray(1) }
    val animatorsEnabledState = remember {
        mutableStateOf(powerAnimatorsEnabled(context.applicationContext))
    }
    val tvOrbitActiveUntilMs = remember { mutableLongStateOf(0L) }
    val wakeChannel = remember { Channel<Unit>(Channel.CONFLATED) }
    val hoverTState = remember { mutableFloatStateOf(0f) }
    val pressTState = remember { mutableFloatStateOf(0f) }
    val rimAngleState = remember { mutableFloatStateOf(POWER_REST_ARC_ANGLE) }

    val interactionActive = !switching && (focusedState.value || pointerHoveredState.value || pointerPressedState.value || keyPressedState.value)
    SideEffect {
        switchingRef[0] = switching
        motion.active = interactionActive
        motion.pressed = !switching && (pointerPressedState.value || keyPressedState.value)
        if (!interactionActive) {
            motion.targetAngle = POWER_REST_ARC_ANGLE
        }
        if (switching) {
            tvOrbitActiveUntilMs.longValue = 0L
        }
    }

    DisposableEffect(lifecycleOwner, context) {
        val appCtx = context.applicationContext
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_RESUME) {
                animatorsEnabledState.value = powerAnimatorsEnabled(appCtx)
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose { lifecycleOwner.lifecycle.removeObserver(observer) }
    }

    LaunchedEffect(interactionActive, onInteractionPreviewChanged) {
        onInteractionPreviewChanged?.invoke(interactionActive)
    }
    DisposableEffect(onInteractionPreviewChanged) {
        onDispose { onInteractionPreviewChanged?.invoke(false) }
    }

    LaunchedEffect(interactionActive, motion.pressed, switching) {
        wakeChannel.trySend(Unit)
    }

    LaunchedEffect(lifecycleOwner) {
        lifecycleOwner.repeatOnLifecycle(Lifecycle.State.RESUMED) {
            var lastNanos = 0L
            var wasTvOrbiting = false
            while (true) {
                val animAllowed = animatorsEnabledState.value
                val isSwitching = switchingRef[0]
                val nowUptime = SystemClock.uptimeMillis()
                val tvFocusOrbiting = animAllowed &&
                    !isSwitching &&
                    focusedState.value &&
                    !pointerHoveredState.value &&
                    !pointerPressedState.value &&
                    nowUptime < tvOrbitActiveUntilMs.longValue
                if (wasTvOrbiting && !tvFocusOrbiting && !pointerHoveredState.value && !pointerPressedState.value) {
                    motion.targetAngle = POWER_REST_ARC_ANGLE
                }
                wasTvOrbiting = tvFocusOrbiting
                val hoverOrPressSettling =
                    abs((if (motion.active) 1f else 0f) - motion.hoverT) > 0.003f ||
                    abs((if (motion.pressed) 1f else 0f) - motion.pressT) > 0.003f
                val needsFrame = tvFocusOrbiting ||
                    hoverOrPressSettling ||
                    abs(wrapAngleDiff(motion.targetAngle - motion.rimAngle)) > 0.004f
                if (!needsFrame) {
                    lastNanos = 0L
                    wakeChannel.receive()
                    continue
                }
                withFrameNanos { frameNanos ->
                    val dt = if (lastNanos == 0L) 0.016f else ((frameNanos - lastNanos) / 1_000_000_000f)
                    lastNanos = frameNanos
                    if (tvFocusOrbiting) {
                        motion.targetAngle = wrapAngleDiff(motion.targetAngle + dt.coerceIn(0.001f, 0.05f) * 0.65f)
                    }
                    stepPowerButtonMotion(motion, dt, animAllowed)
                    hoverTState.floatValue = motion.hoverT
                    pressTState.floatValue = motion.pressT
                    rimAngleState.floatValue = motion.rimAngle
                }
                if (tvFocusOrbiting && !hoverOrPressSettling) {
                    delay(33L)
                }
            }
        }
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
        VpnConnectionState.CONNECTED -> 0.24f
        VpnConnectionState.ERROR -> 0.22f
        VpnConnectionState.CONNECTING -> 0.18f
        VpnConnectionState.DISCONNECTED -> 0f
    }
    val toggleDesc = resStr(R.string.adaptive_power_button_toggle_vpn)
    val buttonSize = size
    val isLargeButton = buttonSize >= 96.dp
    val bitmapCache = remember { CachedPowerButtonBitmap() }
    DisposableEffect(Unit) {
        onDispose { bitmapCache.clear() }
    }

    // Preallocated scratch objects for dynamic magnetic rim / orbital dot ring drawing
    val dynPaint = remember { Paint(Paint.ANTI_ALIAS_FLAG) }
    val dynClipPath = remember { AndroidPath() }
    val dynArcRect = remember { RectF() }
    val dynBloomArcRect = remember { RectF() }
    val glowHolder = remember { CachedGlowBitmapHolder() }
    DisposableEffect(Unit) {
        onDispose { glowHolder.clear() }
    }
    val glowRect = remember { RectF() }

    Box(
        modifier = modifier
            .size(buttonSize + if (isLargeButton) 24.dp else 16.dp)
            .graphicsLayer { clip = false }
            .drawWithCache {
                val cached = bitmapCache.getOrRender(
                    w = this.size.width.toInt(),
                    h = this.size.height.toInt(),
                    btnDiameterPx = buttonSize.toPx(),
                    density = this.density,
                    state = state,
                    isDark = c.isDark,
                    accent = accent,
                    faceBg = baseFaceBg,
                    rimBorder = rimBorder,
                    foreground = c.foreground,
                    mutedForeground = c.mutedForeground,
                    outerGlowAlpha = outerGlowAlpha,
                )
                val glowBitmap = glowHolder.getOrRender(
                    glowInnerArgb = accent.copy(alpha = 0.55f).toArgb(),
                    glowMidArgb = accent.copy(alpha = 0.20f).toArgb(),
                )
                val d = buttonSize.toPx()
                val btnRadius = d * 0.5f
                val cx = this.size.width * 0.5f
                val cy = this.size.height * 0.5f
                val center = Offset(cx, cy)
                val scale = (buttonSize.value / 136f).coerceIn(0.24f, 1.2f)
                val iconRBase = d * 0.21f
                val iconSwBase = (d * 0.056f).coerceAtLeast(2.4f)
                val spinTopLeft = Offset(cx - iconRBase, cy - iconRBase)
                val spinSize = Size(iconRBase * 2f, iconRBase * 2f)
                val outerStroke = Stroke(width = iconSwBase * 1.8f, cap = StrokeCap.Round)
                val innerStroke = Stroke(width = iconSwBase, cap = StrokeCap.Round)
                val focusRingStroke = Stroke(width = 1.5.dp.toPx())
                val focusRingRadius = btnRadius + 2.dp.toPx()
                val focusRingColor = if (running) c.foreground.copy(alpha = 0.85f) else accent.copy(alpha = 0.90f)

                onDrawBehind {
                    val ht = hoverTState.floatValue
                    val pt = pressTState.floatValue
                    val rimAngle = rimAngleState.floatValue
                    val isDynamic = ht > 0.003f ||
                        pt > 0.003f ||
                        abs(wrapAngleDiff(rimAngle - POWER_REST_ARC_ANGLE)) > 0.004f

                    if (!isDynamic && cached != null && !cached.isRecycled) {
                        drawIntoCanvas { canvas ->
                            canvas.nativeCanvas.drawBitmap(cached, 0f, 0f, null)
                        }
                    } else {
                        drawIntoCanvas { canvas ->
                            val nc = canvas.nativeCanvas

                            // 1. Two-layer directional atmospheric glow shifted along rimAngle
                            val (innerAlpha, outerAlpha) = when (state) {
                                VpnConnectionState.CONNECTED -> (0.24f + 0.14f * ht + 0.04f * pt) to
                                    (if (c.isDark) 0.06f + 0.11f * ht else 0.04f + 0.08f * ht)
                                VpnConnectionState.ERROR -> (0.22f + 0.14f * ht + 0.04f * pt) to
                                    (if (c.isDark) 0.05f + 0.10f * ht else 0.04f + 0.07f * ht)
                                VpnConnectionState.CONNECTING -> 0.18f to 0.04f
                                VpnConnectionState.DISCONNECTED ->
                                    ((if (c.isDark) 0.28f else 0.20f) * ht) to
                                        ((if (c.isDark) 0.11f else 0.07f) * ht)
                            }
                            if (glowBitmap != null && !glowBitmap.isRecycled) {
                                if (outerAlpha > 0.005f) {
                                    val gr = btnRadius * (1.28f + 0.08f * ht - 0.06f * pt)
                                    glowRect.set(cx - gr, cy - gr, cx + gr, cy + gr)
                                    dynPaint.reset()
                                    dynPaint.isAntiAlias = true
                                    dynPaint.isFilterBitmap = true
                                    dynPaint.alpha = (outerAlpha * 255f).toInt().coerceIn(0, 255)
                                    nc.drawBitmap(glowBitmap, null, glowRect, dynPaint)
                                }
                                if (innerAlpha > 0.005f) {
                                    val offMag = (btnRadius * 0.14f) * (1f - 0.35f * pt)
                                    val gx = cx + cos(rimAngle) * offMag
                                    val gy = cy + sin(rimAngle) * offMag
                                    val gr = btnRadius * (1.16f + 0.06f * ht - 0.08f * pt)
                                    glowRect.set(gx - gr, gy - gr, gx + gr, gy + gr)
                                    dynPaint.alpha = (innerAlpha * 255f).toInt().coerceIn(0, 255)
                                    nc.drawBitmap(glowBitmap, null, glowRect, dynPaint)
                                }
                            }

                            // 2. 36-dot Orbital dot ring (large Dashboard button only)
                            if (isLargeButton && ht > 0.01f) {
                                val orbitOffset = (7f * scale * this.density).coerceIn(4f * this.density, 8.5f * this.density) *
                                    (0.55f + 0.45f * ht) - 1.5f * scale * pt * this.density
                                val orbitR = btnRadius + orbitOffset
                                val baseDotR = (1.35f * scale * this.density).coerceIn(0.95f * this.density, 1.55f * this.density)
                                dynPaint.reset()
                                dynPaint.isAntiAlias = true
                                dynPaint.style = Paint.Style.FILL
                                val accentRgb = accent.toArgb() and 0x00FFFFFF
                                for (i in 0 until ORBIT_DOT_COUNT) {
                                    val angDist = abs(wrapAngleDiff(ORBIT_UNIT_ANGLES[i] - rimAngle))
                                    val focus = (1f - angDist / (PI.toFloat() * 0.62f)).coerceIn(0f, 1f).pow(1.8f)
                                    val dotR = baseDotR * (0.78f + 0.48f * focus) * (1f - 0.10f * pt)
                                    val dotAlpha = if (c.isDark) {
                                        ht * (0.16f + 0.72f * focus)
                                    } else {
                                        ht * (0.18f + 0.66f * focus)
                                    }
                                    if (dotAlpha <= 0.01f) continue
                                    val dx = cx + orbitR * ORBIT_UNIT_COS[i]
                                    val dy = cy + orbitR * ORBIT_UNIT_SIN[i]
                                    if (focus > 0.45f) {
                                        val haloA = (focus * focus * ht * 0.22f * 255f).toInt().coerceIn(0, 255)
                                        dynPaint.color = (haloA shl 24) or accentRgb
                                        nc.drawCircle(dx, dy, dotR * 2.1f, dynPaint)
                                    }
                                    val dotA = (dotAlpha.coerceIn(0f, 1f) * 255f).toInt().coerceIn(0, 255)
                                    dynPaint.color = (dotA shl 24) or accentRgb
                                    nc.drawCircle(dx, dy, dotR, dynPaint)
                                }
                            }

                            // 3. Matte circular face & quiet border
                            val faceScale = 1f - 0.03f * pt
                            val drawRadius = btnRadius * faceScale
                            val hoveredFace = mixColor(hoverFaceBg, ht, baseFaceBg)
                            val activeFace = if (pt > 0.002f) mixColor(pressTint, pt * 0.55f, hoveredFace) else hoveredFace
                            dynPaint.reset()
                            dynPaint.isAntiAlias = true
                            dynPaint.style = Paint.Style.FILL
                            dynPaint.color = activeFace.toArgb()
                            nc.drawCircle(cx, cy, drawRadius, dynPaint)

                            dynPaint.style = Paint.Style.STROKE
                            dynPaint.strokeWidth = 1f * this.density
                            dynPaint.color = mixColor(hoverBorder, ht, rimBorder).toArgb()
                            nc.drawCircle(cx, cy, drawRadius - 0.5f * this.density, dynPaint)

                            // 4. Magnetic tapered neon rim arc (clipped inside circular face)
                            nc.save()
                            dynClipPath.rewind()
                            dynClipPath.addCircle(cx, cy, drawRadius, AndroidPath.Direction.CW)
                            nc.clipPath(dynClipPath)

                            val arcColor: Color
                            val coreAlpha: Float
                            val bloomAlpha: Float
                            val halfSpanDeg: Float
                            val whiteMixBoost: Float
                            when (state) {
                                VpnConnectionState.CONNECTED -> {
                                    arcColor = accent
                                    coreAlpha = 1.0f
                                    bloomAlpha = lerp(0.92f, 1.0f, ht) + 0.06f * pt
                                    halfSpanDeg = 82f + 63f * ht
                                    whiteMixBoost = lerp(0f, 0.22f, ht) + 0.08f * pt
                                }
                                VpnConnectionState.ERROR -> {
                                    arcColor = accent
                                    coreAlpha = lerp(0.95f, 1.0f, ht)
                                    bloomAlpha = lerp(0.85f, 1.0f, ht) + 0.05f * pt
                                    halfSpanDeg = 82f + 46f * ht
                                    whiteMixBoost = lerp(0f, 0.16f, ht)
                                }
                                VpnConnectionState.CONNECTING -> {
                                    arcColor = accent
                                    coreAlpha = 0.78f
                                    bloomAlpha = 0.70f
                                    halfSpanDeg = 82f
                                    whiteMixBoost = 0f
                                }
                                VpnConnectionState.DISCONNECTED -> {
                                    arcColor = mixColor(accent, ht, c.foreground.copy(alpha = if (c.isDark) 0.14f else 0.12f))
                                    coreAlpha = lerp(if (c.isDark) 0.14f else 0.12f, 0.90f, ht)
                                    bloomAlpha = lerp(0f, 0.78f, ht)
                                    halfSpanDeg = 82f + 34f * ht
                                    whiteMixBoost = lerp(0f, 0.12f, ht)
                                }
                            }

                            dynPaint.style = Paint.Style.STROKE
                            val arcRadius = (drawRadius - (d * 0.014f).coerceAtLeast(1.0f)).coerceAtLeast(2.0f)
                            val bloomR = (arcRadius - (d * 0.015f).coerceAtLeast(0.8f)).coerceAtLeast(1.0f)
                            dynArcRect.set(cx - arcRadius, cy - arcRadius, cx + arcRadius, cy + arcRadius)
                            dynBloomArcRect.set(cx - bloomR, cy - bloomR, cx + bloomR, cy + bloomR)
                            val rimAngleDeg = (rimAngle * 180.0 / PI).toFloat()
                            val startDeg = rimAngleDeg - halfSpanDeg
                            val steps = if (d >= 120f) 40 else 26
                            val stepDeg = (halfSpanDeg * 2f) / steps.toFloat()
                            val whiteMix = ((if (c.isDark) 0.52f else 0.30f) + whiteMixBoost).coerceAtMost(0.82f)

                            for (i in 0 until steps) {
                                val t = (i + 0.5f) / steps.toFloat()
                                val bell = sin(PI * t).toFloat().coerceAtLeast(0f).pow(1.65f)
                                if (bell < 0.02f) continue

                                val segStartDeg = startDeg + i * stepDeg
                                val isEndpoint = i == 0 || i == steps - 1
                                val segSweepDeg = if (isEndpoint) stepDeg else stepDeg * 1.12f
                                dynPaint.strokeCap = if (isEndpoint) Paint.Cap.ROUND else Paint.Cap.BUTT

                                if (bloomAlpha > 0.02f && bell * bloomAlpha >= 0.04f) {
                                    dynPaint.color = arcColor.copy(alpha = (bell * bloomAlpha * 0.18f).coerceAtMost(1f)).toArgb()
                                    dynPaint.strokeWidth = (d * 0.072f).coerceAtLeast(3.2f)
                                    nc.drawArc(dynBloomArcRect, segStartDeg, segSweepDeg, false, dynPaint)
                                    dynPaint.color = arcColor.copy(alpha = (bell * bloomAlpha * 0.48f).coerceAtMost(1f)).toArgb()
                                    dynPaint.strokeWidth = (d * 0.036f).coerceAtLeast(2.0f)
                                    nc.drawArc(dynArcRect, segStartDeg, segSweepDeg, false, dynPaint)
                                }

                                val coreW = (d * 0.021f).coerceAtLeast(1.3f) * (0.45f + 0.55f * bell)
                                val coreCol = if (bloomAlpha > 0.02f) {
                                    mixColor(Color.White, whiteMix * bell, arcColor)
                                } else {
                                    arcColor
                                }
                                dynPaint.color = coreCol.copy(alpha = (bell * coreAlpha).coerceAtMost(1f)).toArgb()
                                dynPaint.strokeWidth = coreW
                                nc.drawArc(dynArcRect, segStartDeg, segSweepDeg, false, dynPaint)
                            }
                            nc.restore()

                            // 5. Tactilely scaled center power glyph
                            if (!switching) {
                                val iconR = iconRBase * (1f + 0.045f * ht - 0.065f * pt)
                                val iconSw = iconSwBase * (1f - 0.03f * pt)
                                val iconColor = when (state) {
                                    VpnConnectionState.CONNECTED, VpnConnectionState.ERROR -> accent
                                    else -> mixColor(accent, ht * 0.72f, mixColor(c.foreground, 0.30f, c.mutedForeground))
                                }
                                val iconGlow = when (state) {
                                    VpnConnectionState.CONNECTED -> 0.18f + 0.14f * ht
                                    VpnConnectionState.ERROR -> 0.16f + 0.12f * ht
                                    else -> 0.14f * ht
                                }
                                dynArcRect.set(cx - iconR, cy - iconR, cx + iconR, cy + iconR)
                                dynPaint.style = Paint.Style.STROKE
                                dynPaint.strokeCap = Paint.Cap.ROUND
                                if (iconGlow > 0.01f) {
                                    dynPaint.strokeWidth = iconSw * 2.0f
                                    dynPaint.color = accent.copy(alpha = iconGlow * 0.42f).toArgb()
                                    nc.drawArc(dynArcRect, -50f, 280f, false, dynPaint)
                                    nc.drawLine(cx, cy - iconR * 1.14f, cx, cy - iconR * 0.08f, dynPaint)

                                    dynPaint.strokeWidth = iconSw * 1.4f
                                    dynPaint.color = accent.copy(alpha = iconGlow * 0.60f).toArgb()
                                    nc.drawArc(dynArcRect, -50f, 280f, false, dynPaint)
                                    nc.drawLine(cx, cy - iconR * 1.14f, cx, cy - iconR * 0.08f, dynPaint)
                                }
                                dynPaint.strokeWidth = iconSw
                                dynPaint.color = iconColor.toArgb()
                                nc.drawArc(dynArcRect, -50f, 280f, false, dynPaint)
                                nc.drawLine(cx, cy - iconR * 1.14f, cx, cy - iconR * 0.08f, dynPaint)
                            }
                        }
                    }

                    if (focusedState.value && !isLargeButton) {
                        drawCircle(
                            color = focusRingColor,
                            radius = focusRingRadius,
                            center = center,
                            style = focusRingStroke,
                        )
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
                .pointerInput(Unit) {
                    // Observe hover/press/angle without consuming events so dpadClickable stays 100% intact.
                    awaitPointerEventScope {
                        while (true) {
                            val event = awaitPointerEvent(PointerEventPass.Initial)
                            val cxLocal = this.size.width * 0.5f
                            val cyLocal = this.size.height * 0.5f
                            val radiusLocal = min(cxLocal, cyLocal)
                            val minDeadzone = radiusLocal * 0.14f
                            val firstChange = event.changes.firstOrNull()
                            when (event.type) {
                                PointerEventType.Enter -> {
                                    pointerHoveredState.value = true
                                    firstChange?.position?.let { pos ->
                                        val dx = pos.x - cxLocal
                                        val dy = pos.y - cyLocal
                                        if (dx * dx + dy * dy >= minDeadzone * minDeadzone) {
                                            motion.targetAngle = atan2(dy, dx)
                                        }
                                    }
                                    wakeChannel.trySend(Unit)
                                }
                                PointerEventType.Exit -> {
                                    pointerHoveredState.value = false
                                    pointerPressedState.value = false
                                    motion.targetAngle = POWER_REST_ARC_ANGLE
                                    wakeChannel.trySend(Unit)
                                }
                                PointerEventType.Press -> {
                                    pointerPressedState.value = true
                                    firstChange?.position?.let { pos ->
                                        val dx = pos.x - cxLocal
                                        val dy = pos.y - cyLocal
                                        if (dx * dx + dy * dy >= minDeadzone * minDeadzone) {
                                            motion.targetAngle = atan2(dy, dx)
                                        }
                                    }
                                    wakeChannel.trySend(Unit)
                                }
                                PointerEventType.Move -> {
                                    if (pointerHoveredState.value || pointerPressedState.value) {
                                        firstChange?.position?.let { pos ->
                                            val dx = pos.x - cxLocal
                                            val dy = pos.y - cyLocal
                                            if (dx * dx + dy * dy >= minDeadzone * minDeadzone) {
                                                val nextAng = atan2(dy, dx)
                                                if (abs(wrapAngleDiff(nextAng - motion.targetAngle)) > 0.015f) {
                                                    motion.targetAngle = nextAng
                                                    wakeChannel.trySend(Unit)
                                                }
                                            }
                                        }
                                    }
                                }
                                PointerEventType.Release -> {
                                    pointerPressedState.value = false
                                    if (!pointerHoveredState.value) {
                                        motion.targetAngle = POWER_REST_ARC_ANGLE
                                    }
                                    wakeChannel.trySend(Unit)
                                }
                                else -> {}
                            }
                        }
                    }
                }
                .then(if (focusRequester != null) Modifier.focusRequester(focusRequester) else Modifier)
                .semantics {
                    contentDescription = toggleDesc
                    role = Role.Button
                }
                .onPreviewKeyEvent { event ->
                    val isConfirmKey = event.key == Key.DirectionCenter ||
                        event.key == Key.Enter ||
                        event.key == Key.NumPadEnter
                    if (isConfirmKey) {
                        when (event.type) {
                            KeyEventType.KeyDown -> {
                                if (!keyPressedState.value) {
                                    keyPressedState.value = true
                                    if (focusedState.value) {
                                        tvOrbitActiveUntilMs.longValue = SystemClock.uptimeMillis() + 12_000L
                                    }
                                    wakeChannel.trySend(Unit)
                                }
                            }
                            KeyEventType.KeyUp -> {
                                if (keyPressedState.value) {
                                    keyPressedState.value = false
                                    wakeChannel.trySend(Unit)
                                }
                            }
                        }
                    }
                    false
                }
                .onFocusChanged { focusState ->
                    val focused = focusState.isFocused || focusState.hasFocus
                    val gainedFocus = focused && !focusedState.value
                    focusedState.value = focused
                    if (gainedFocus) {
                        tvOrbitActiveUntilMs.longValue = SystemClock.uptimeMillis() + 12_000L
                    } else if (!focused) {
                        tvOrbitActiveUntilMs.longValue = 0L
                        keyPressedState.value = false
                    }
                    wakeChannel.trySend(Unit)
                }
                .clickable(
                    interactionSource = interactionSource,
                    indication = null,
                    // Stay enabled during CONNECTING so tapping cancels a stalled connection and TV focus never ejects.
                    enabled = true,
                    onClick = onClick,
                ),
        )
    }
}
