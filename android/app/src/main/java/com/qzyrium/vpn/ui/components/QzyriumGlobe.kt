package com.qzyrium.vpn.ui.components

import android.content.Context
import android.graphics.BitmapFactory
import android.graphics.Paint
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.layout.Spacer
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.asin
import kotlin.math.cos
import kotlin.math.exp
import kotlin.math.floor
import kotlin.math.min
import kotlin.math.sin
import kotlin.math.sqrt

private object GlobeLandCache {
    @Volatile
    private var cached: FloatArray? = null

    fun peek(): FloatArray? = cached

    /**
     * Fibonacci sphere land sampling ported from Desktop `crates/qzyrium-gpui/src/components/globe.rs`
     * using the bundled `assets/globe-land.png`.
     * Returns packed [x0, y0, z0, x1, y1, z1, ...].
     */
    fun loadPoints(context: Context): FloatArray {
        cached?.let { return it }
        synchronized(this) {
            cached?.let { return it }
            val result = runCatching {
                context.assets.open("globe-land.png").use { stream ->
                    val bmp = BitmapFactory.decodeStream(stream) ?: return@runCatching null
                    try {
                        val w = bmp.width
                        val h = bmp.height
                        if (w <= 0 || h <= 0) return@runCatching null
                        val pixels = IntArray(w * h)
                        bmp.getPixels(pixels, 0, w, 0, 0, w, h)

                        val count = 4800
                        val goldenAngle = PI.toFloat() * (3f - sqrt(5f))
                        val out = ArrayList<Float>(5400)
                        for (i in 0 until count) {
                            val y = 1f - 2f * (i + 0.5f) / count.toFloat()
                            val latitude = asin(y.toDouble()).toFloat()
                            val longitude = (i * goldenAngle) % (2f * PI.toFloat())
                            val u = floor((longitude / (2f * PI.toFloat())) * w).toInt().coerceIn(0, w - 1)
                            val v = floor((0.5f - latitude / PI.toFloat()) * h).toInt().coerceIn(0, h - 1)
                            val red = (pixels[v * w + u] shr 16) and 0xFF
                            if (red < 128) continue
                            val ring = sqrt((1f - y * y).coerceAtLeast(0f))
                            out.add(-cos(longitude) * ring)
                            out.add(y)
                            out.add(sin(longitude) * ring)
                        }
                        FloatArray(out.size) { out[it] }
                    } finally {
                        bmp.recycle()
                    }
                }
            }.getOrNull()
            if (result != null && result.isNotEmpty()) {
                cached = result
                return result
            }
            return FloatArray(0)
        }
    }
}

private const val ALPHA_LUT_SIZE = 16
private const val INERTIA_FRICTION = 3.2f
private const val CAMERA_LERP_SPEED = 22.0f
private const val MAX_THETA = 1.45f

private class GlobePhysicsState {
    var targetPhi: Float = -1.95f
    var targetTheta: Float = 0.55f
    var velPhi: Float = 0f
    var velTheta: Float = 0f
    var dragging: Boolean = false
    var lastDragNanos: Long = 0L
    var animating by mutableStateOf(false)
}

/**
 * High-performance interactive 3D dotted Globe ported 1-to-1 from Desktop `globe.rs`:
 * - Zero auto-spin: 0% CPU and 0% GPU at rest.
 * - Authentic desktop drag inertia (`friction = 3.2`) + exponential LERP (`22.0`) on touch/drag.
 * - Zero per-frame heap allocations via preallocated primitive `FloatArray` buckets +
 *   native Skia `nativeCanvas.drawPoints()` (16 batched GPU calls/frame).
 */
@Composable
fun QzyriumGlobe(
    connected: Boolean,
    modifier: Modifier = Modifier,
    interactive: Boolean = true,
) {
    val c = LocalQzyriumColors.current
    val context = LocalContext.current
    val density = LocalDensity.current.density
    val lifecycleOwner = LocalLifecycleOwner.current

    var points by remember { mutableStateOf(GlobeLandCache.peek() ?: FloatArray(0)) }
    LaunchedEffect(context) {
        if (points.isEmpty()) {
            val loaded = withContext(Dispatchers.Default) {
                GlobeLandCache.loadPoints(context.applicationContext)
            }
            if (loaded.isNotEmpty()) {
                points = loaded
            }
        }
    }

    val physics = remember { GlobePhysicsState() }
    val renderedPhiState = remember { mutableFloatStateOf(-1.95f) }
    val renderedThetaState = remember { mutableFloatStateOf(0.55f) }

    val dotColor = if (connected) c.primary else c.mutedForeground
    val maxAlpha = if (connected) 0.92f else 0.65f
    val dotArgbLut = remember(dotColor, maxAlpha) {
        IntArray(ALPHA_LUT_SIZE) { bucket ->
            val z = bucket / (ALPHA_LUT_SIZE - 1f)
            val alpha = (0.28f + 0.62f * z).coerceIn(0.18f, maxAlpha)
            dotColor.copy(alpha = alpha).toArgb()
        }
    }
    val rimColor = remember(connected, c.primary, c.border) {
        if (connected) c.primary.copy(alpha = 0.22f) else c.border
    }
    val glowInner = remember(connected, c.primary, c.mutedForeground) {
        val base = if (connected) c.primary else c.mutedForeground
        base.copy(alpha = if (connected) 0.15f else 0.05f)
    }
    val glowMid = remember(connected, c.primary, c.mutedForeground) {
        val base = if (connected) c.primary else c.mutedForeground
        base.copy(alpha = if (connected) 0.08f else 0.025f)
    }
    val rimStroke = remember { Stroke(width = 1.2f) }

    // Preallocated primitive coordinate buffers + native Paints -> 0 allocations per frame!
    val bucketCoords = remember { Array(ALPHA_LUT_SIZE) { FloatArray(512) } }
    val bucketCounts = remember { IntArray(ALPHA_LUT_SIZE) }
    val bucketPaints = remember {
        Array(ALPHA_LUT_SIZE) {
            Paint(Paint.ANTI_ALIAS_FLAG).apply {
                style = Paint.Style.STROKE
                strokeCap = Paint.Cap.ROUND
            }
        }
    }

    // Run VSync loop ONLY while user is dragging or globe is coasting with inertia (0% idle cost).
    LaunchedEffect(interactive, physics.animating, lifecycleOwner) {
        if (!interactive || !physics.animating) return@LaunchedEffect
        lifecycleOwner.repeatOnLifecycle(Lifecycle.State.RESUMED) {
            var lastNanos = 0L
            while (physics.animating) {
                withFrameNanos { frameNanos ->
                    val dt = if (lastNanos == 0L) {
                        0.016f
                    } else {
                        ((frameNanos - lastNanos) / 1_000_000_000f).coerceIn(0.001f, 0.05f)
                    }
                    lastNanos = frameNanos

                    var keepAnimating = physics.dragging

                    // 1. Inertia coasting after release (matches Desktop `friction = 3.2`)
                    if (!physics.dragging && (abs(physics.velPhi) > 0.002f || abs(physics.velTheta) > 0.002f)) {
                        physics.targetPhi += physics.velPhi * dt
                        physics.targetTheta = (physics.targetTheta + physics.velTheta * dt)
                            .coerceIn(-MAX_THETA, MAX_THETA)
                        val decay = exp(-dt * INERTIA_FRICTION)
                        physics.velPhi *= decay
                        physics.velTheta *= decay
                        if (physics.targetTheta <= -MAX_THETA || physics.targetTheta >= MAX_THETA) {
                            physics.velTheta = 0f
                        }
                        if (abs(physics.velPhi) <= 0.002f) physics.velPhi = 0f
                        if (abs(physics.velTheta) <= 0.002f) physics.velTheta = 0f
                        keepAnimating = true
                    }

                    // 2. Smooth exponential LERP towards target camera (`22.0`)
                    val dPhi = physics.targetPhi - renderedPhiState.floatValue
                    val dTheta = physics.targetTheta - renderedThetaState.floatValue
                    if (abs(dPhi) > 0.0003f || abs(dTheta) > 0.0003f) {
                        val blend = 1f - exp(-dt * CAMERA_LERP_SPEED)
                        renderedPhiState.floatValue += dPhi * blend
                        renderedThetaState.floatValue += dTheta * blend
                        keepAnimating = true
                    } else {
                        renderedPhiState.floatValue = physics.targetPhi
                        renderedThetaState.floatValue = physics.targetTheta
                    }

                    if (!keepAnimating) {
                        physics.animating = false
                    }
                }
            }
        }
    }

    val dragMod = if (interactive) {
        Modifier.pointerInput(density) {
            detectDragGestures(
                onDragStart = {
                    physics.dragging = true
                    physics.velPhi = 0f
                    physics.velTheta = 0f
                    physics.lastDragNanos = System.nanoTime()
                    physics.animating = true
                },
                onDragEnd = {
                    physics.dragging = false
                    if (System.nanoTime() - physics.lastDragNanos > 85_000_000L) {
                        physics.velPhi = 0f
                        physics.velTheta = 0f
                    }
                    if (abs(physics.velPhi) > 0.05f || abs(physics.velTheta) > 0.05f) {
                        physics.animating = true
                    }
                },
                onDragCancel = {
                    physics.dragging = false
                    physics.velPhi = 0f
                    physics.velTheta = 0f
                },
            ) { change, dragAmount ->
                change.consume()
                val now = System.nanoTime()
                val dt = ((now - physics.lastDragNanos) / 1_000_000_000f).coerceAtLeast(0.004f)
                val dPhi = -(dragAmount.x / density) * 0.0065f
                val dTheta = (dragAmount.y / density) * 0.0065f
                physics.targetPhi += dPhi
                physics.targetTheta = (physics.targetTheta + dTheta).coerceIn(-MAX_THETA, MAX_THETA)

                val instVp = (dPhi / dt).coerceIn(-8.0f, 8.0f)
                val instVt = (dTheta / dt).coerceIn(-8.0f, 8.0f)
                physics.velPhi = physics.velPhi * 0.55f + instVp * 0.45f
                physics.velTheta = physics.velTheta * 0.55f + instVt * 0.45f
                physics.lastDragNanos = now
                physics.animating = true
            }
        }
    } else {
        Modifier
    }

    Spacer(
        modifier = modifier
            .then(dragMod)
            .drawWithCache {
                val w = size.width
                val h = size.height
                val radius = min(w, h) * 0.44f
                val cx = w * 0.5f
                val cy = h * 0.5f
                val center = Offset(cx, cy)
                val glowRadius = (radius * 1.48f).coerceAtLeast(1f)
                val glowBrush = Brush.radialGradient(
                    colorStops = arrayOf(
                        0.0f to glowInner,
                        0.55f to glowMid,
                        1.0f to Color.Transparent,
                    ),
                    center = center,
                    radius = glowRadius,
                )
                val baseDotDiameter = (radius * 0.023f).coerceIn(1.5f * this.density, 3.2f * this.density)
                val maxLutIdx = ALPHA_LUT_SIZE - 1
                for (b in 0 until ALPHA_LUT_SIZE) {
                    val depthFactor = 0.78f + 0.28f * (b.toFloat() / maxLutIdx)
                    bucketPaints[b].color = dotArgbLut[b]
                    bucketPaints[b].strokeWidth = baseDotDiameter * depthFactor
                }

                onDrawBehind {
                    if (w <= 4f || h <= 4f) return@onDrawBehind

                    drawCircle(brush = glowBrush, radius = glowRadius, center = center)
                    drawCircle(color = c.globeSurface, radius = radius, center = center)
                    drawCircle(color = rimColor, radius = radius, center = center, style = rimStroke)

                    val pts = points
                    if (pts.isEmpty()) return@onDrawBehind

                    bucketCounts.fill(0)

                    val phi = renderedPhiState.floatValue
                    val theta = renderedThetaState.floatValue
                    val cosPhi = cos(phi)
                    val sinPhi = sin(phi)
                    val cosTheta = cos(theta)
                    val sinTheta = sin(theta)

                    var idx = 0
                    val total = pts.size
                    while (idx + 2 < total) {
                        val px = pts[idx]
                        val py = pts[idx + 1]
                        val pz = pts[idx + 2]
                        idx += 3

                        val x1 = px * cosPhi - pz * sinPhi
                        val z1 = px * sinPhi + pz * cosPhi
                        val y2 = py * cosTheta - z1 * sinTheta
                        val z2 = py * sinTheta + z1 * cosTheta

                        if (z2 > 0.02f) {
                            val bucket = (z2 * maxLutIdx).toInt().coerceIn(0, maxLutIdx)
                            val pos = bucketCounts[bucket]
                            var arr = bucketCoords[bucket]
                            if (pos + 2 > arr.size) {
                                arr = arr.copyOf(arr.size * 2)
                                bucketCoords[bucket] = arr
                            }
                            arr[pos] = cx + x1 * radius
                            arr[pos + 1] = cy - y2 * radius
                            bucketCounts[bucket] = pos + 2
                        }
                    }

                    drawIntoCanvas { canvas ->
                        val nc = canvas.nativeCanvas
                        for (b in 0 until ALPHA_LUT_SIZE) {
                            val count = bucketCounts[b]
                            if (count > 0) {
                                nc.drawPoints(bucketCoords[b], 0, count, bucketPaints[b])
                            }
                        }
                    }
                }
            },
    )
}
