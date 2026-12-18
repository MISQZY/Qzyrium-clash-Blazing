package com.qzyrium.vpn.ui.components

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas as AndroidCanvas
import android.graphics.Paint
import android.graphics.RadialGradient
import android.graphics.Shader
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.layout.Spacer
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import com.qzyrium.vpn.data.GlobeLocations
import com.qzyrium.vpn.data.GlobePoint
import com.qzyrium.vpn.ui.theme.LocalIsRussian
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.mixColor
import com.qzyrium.vpn.ui.theme.oklchColor
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import java.util.Locale
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.asin
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.exp
import kotlin.math.floor
import kotlin.math.max
import kotlin.math.min
import kotlin.math.sin
import kotlin.math.sqrt

private object GlobeLandCache {
    @Volatile
    private var cached: FloatArray? = null

    fun peek(): FloatArray? = cached

    /**
     * Fibonacci sphere land sampling matching Desktop `crates/qzyrium-gpui/src/components/globe.rs`
     * tuned for smooth mobile/TV/emulator rendering (~1,150 land dots, ~575 visible per frame).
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

                        val count = 3600
                        val goldenAngle = PI.toFloat() * (3f - sqrt(5f))
                        val out = ArrayList<Float>(4096)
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

private const val DEFAULT_PHI = -1.95f
private const val DEFAULT_THETA = 0.55f
private const val INERTIA_FRICTION = 3.2f
private const val CAMERA_LERP_SPEED = 22.0f
private const val MAX_THETA = 1.45f
private const val AUTO_ROTATE_SPEED = 0.11f // ~57s per full revolution on Android TV
private const val REVEAL_SECONDS = 2.2f
private const val ARC_SEGS = 24

private val GLOBE_ROUTE_HUES = floatArrayOf(
    149f, 210f, 38f, 285f, 345f, 180f, 82f, 250f, 15f, 315f, 120f, 200f,
)

private fun globeRouteColor(index: Int, isDark: Boolean): Color {
    val hue = GLOBE_ROUTE_HUES[Math.floorMod(index, GLOBE_ROUTE_HUES.size)]
    return oklchColor(if (isDark) 0.76f else 0.56f, 0.17f, hue, 1f)
}

private fun lonLatToVec(lon: Float, lat: Float): FloatArray {
    val rad = (PI / 180.0).toFloat()
    val lonR = lon * rad
    val latR = lat * rad
    val cl = cos(latR)
    return floatArrayOf(cl * cos(lonR), sin(latR), -cl * sin(lonR))
}

private fun validLonLat(lon: Float, lat: Float): Boolean = lon.isFinite() && lat.isFinite()

private fun easeOutCubic(t: Float): Float {
    val x = t.coerceIn(0f, 1f)
    val inv = 1f - x
    return 1f - inv * inv * inv
}

private fun resolveCountryLabel(point: GlobePoint, isRu: Boolean): String {
    val code = point.countryCode?.trim()?.uppercase(Locale.US)?.takeIf { it.length == 2 }
    if (code != null) {
        val displayLocale = if (isRu) Locale("ru") else Locale.ENGLISH
        val localized = Locale("", code).getDisplayCountry(displayLocale)
        if (localized.isNotBlank() && !localized.equals(code, ignoreCase = true)) {
            return localized
        }
    }
    val tail = point.label.substringAfterLast(", ").trim()
    return tail.ifEmpty { code ?: point.label.trim() }
}

private class CachedRouteGeom(
    val colorIndex: Int,
    // Each segment is packed [x0, y0, z0, x1, y1, z1, ...]
    val arcSegments: List<FloatArray>,
    val hopVecs: List<FloatArray>,
    val destVec: FloatArray,
    val destinationLabel: String,
)

private class CachedGlobeGeometry(
    val originVec: FloatArray?,
    val routes: List<CachedRouteGeom>,
)

private fun buildGlobeGeometry(loc: GlobeLocations, isRu: Boolean): CachedGlobeGeometry {
    val originVec = loc.origin
        ?.takeIf { validLonLat(it.lon, it.lat) }
        ?.let { lonLatToVec(it.lon, it.lat) }

    val routes = ArrayList<CachedRouteGeom>(loc.routes.size)
    for (route in loc.routes) {
        if (!validLonLat(route.from.lon, route.from.lat) || !validLonLat(route.to.lon, route.to.lat)) {
            continue
        }
        val waypoints = ArrayList<FloatArray>(2 + route.hops.size)
        waypoints.add(lonLatToVec(route.from.lon, route.from.lat))
        val hopVecs = ArrayList<FloatArray>(route.hops.size)
        for (hop in route.hops) {
            if (!validLonLat(hop.lon, hop.lat)) continue
            val hv = lonLatToVec(hop.lon, hop.lat)
            hopVecs.add(hv)
            waypoints.add(hv)
        }
        val destVec = lonLatToVec(route.to.lon, route.to.lat)
        waypoints.add(destVec)

        val segments = ArrayList<FloatArray>((waypoints.size - 1).coerceAtLeast(0))
        for (s in 0 until waypoints.size - 1) {
            val a = waypoints[s]
            val b = waypoints[s + 1]
            val sx = a[0] + b[0]
            val sy = a[1] + b[1]
            val sz = a[2] + b[2]
            val len = sqrt(sx * sx + sy * sy + sz * sz)
            val mx: Float
            val my: Float
            val mz: Float
            if (len.isFinite() && len > 0.001f) {
                val rMid = max(2.0725f - 0.5f * len, 1.03f)
                val m = rMid / len
                mx = sx * m
                my = sy * m
                mz = sz * m
            } else {
                mx = 0f
                my = 0.825f
                mz = 0f
            }

            val pts = FloatArray((ARC_SEGS + 1) * 3)
            var outIdx = 0
            for (i in 0..ARC_SEGS) {
                val t = i.toFloat() / ARC_SEGS.toFloat()
                val u = 1f - t
                val uu = u * u
                val ut2 = 2f * u * t
                val tt = t * t
                pts[outIdx++] = uu * a[0] + ut2 * mx + tt * b[0]
                pts[outIdx++] = uu * a[1] + ut2 * my + tt * b[1]
                pts[outIdx++] = uu * a[2] + ut2 * mz + tt * b[2]
            }
            segments.add(pts)
        }

        val label = resolveCountryLabel(route.to, isRu).ifEmpty { route.name }
        routes.add(
            CachedRouteGeom(
                colorIndex = route.colorIndex,
                arcSegments = segments,
                hopVecs = hopVecs,
                destVec = destVec,
                destinationLabel = label,
            ),
        )
    }

    return CachedGlobeGeometry(originVec = originVec, routes = routes)
}

private class GlobePhysicsState {
    var targetPhi: Float = DEFAULT_PHI
    var targetTheta: Float = DEFAULT_THETA
    var velPhi: Float = 0f
    var velTheta: Float = 0f
    var dragging: Boolean = false
    var userTouched: Boolean = false
    var lastDragNanos: Long = 0L
}

private class CachedBgBitmapHolder {
    var bitmap: Bitmap? = null
    var width: Int = 0
    var height: Int = 0
    var drawLeft: Float = 0f
    var drawTop: Float = 0f
    var key: Int = 0

    fun getOrRender(
        w: Int,
        h: Int,
        radius: Float,
        cx: Float,
        cy: Float,
        surfaceArgb: Int,
        rimArgb: Int,
        glowInnerArgb: Int,
        glowMidArgb: Int,
        showGlow: Boolean,
        rimStrokePx: Float,
    ): Bitmap? {
        if (w <= 4 || h <= 4 || radius <= 2f) return null
        // Tight-crop bitmap to the globe+glow bounding box instead of full-viewport ARGB_8888 (saves ~60% RAM & fill-rate)
        val extent = if (showGlow) (radius * 1.48f) else (radius + rimStrokePx * 2f + 4f)
        val bw = (kotlin.math.ceil(extent * 2f).toInt()).coerceIn(8, w)
        val bh = (kotlin.math.ceil(extent * 2f).toInt()).coerceIn(8, h)
        val left = (cx - bw * 0.5f).coerceIn(0f, (w - bw).coerceAtLeast(0).toFloat())
        val top = (cy - bh * 0.5f).coerceIn(0f, (h - bh).coerceAtLeast(0).toFloat())
        val localCx = cx - left
        val localCy = cy - top

        var hash = bw * 31 + bh
        hash = hash * 31 + surfaceArgb
        hash = hash * 31 + rimArgb
        hash = hash * 31 + glowInnerArgb
        hash = hash * 31 + glowMidArgb
        hash = hash * 31 + if (showGlow) 1 else 0
        hash = hash * 31 + (radius * 10f).toInt()
        val existing = bitmap
        if (existing != null && !existing.isRecycled && width == bw && height == bh && key == hash) {
            drawLeft = left
            drawTop = top
            return existing
        }
        val target = if (existing != null && !existing.isRecycled && width == bw && height == bh) {
            existing.eraseColor(android.graphics.Color.TRANSPARENT)
            existing
        } else {
            existing?.recycle()
            runCatching { Bitmap.createBitmap(bw, bh, Bitmap.Config.ARGB_8888) }.getOrNull() ?: return null
        }

        val canvas = AndroidCanvas(target)
        val paint = Paint(Paint.ANTI_ALIAS_FLAG)

        if (showGlow) {
            val glowRadius = (radius * 1.46f).coerceAtLeast(1f)
            paint.style = Paint.Style.FILL
            paint.shader = RadialGradient(
                localCx,
                localCy,
                glowRadius,
                intArrayOf(glowInnerArgb, glowMidArgb, android.graphics.Color.TRANSPARENT),
                floatArrayOf(0f, 0.56f, 1f),
                Shader.TileMode.CLAMP,
            )
            canvas.drawCircle(localCx, localCy, glowRadius, paint)
            paint.shader = null
        }

        paint.style = Paint.Style.FILL
        paint.color = surfaceArgb
        canvas.drawCircle(localCx, localCy, radius, paint)

        paint.style = Paint.Style.STROKE
        paint.strokeWidth = rimStrokePx
        paint.color = rimArgb
        canvas.drawCircle(localCx, localCy, radius, paint)

        bitmap = target
        width = bw
        height = bh
        drawLeft = left
        drawTop = top
        key = hash
        return target
    }

    fun recycle() {
        bitmap?.recycle()
        bitmap = null
        width = 0
        height = 0
        drawLeft = 0f
        drawTop = 0f
        key = 0
    }
}

private class ProjectedEndpoint(
    var x: Float,
    var y: Float,
    var depth: Float,
    var colorArgb: Int,
    var label: String,
    var count: Int,
)

private class PlacedLabelBox(
    val x: Float,
    val y: Float,
    val w: Float,
)

/**
 * High-performance 3D dotted Globe with Desktop-accurate tunnel arcs, hop nodes & country labels:
 * - Pre-renders static sphere + outer radial glow into a cached offscreen Bitmap (0 radialGradient cost/frame).
 * - Draws all visible front-hemisphere land dots in ONE single batched `nativeCanvas.drawPoints` call
 *   (16x fewer GPU/SwiftShader batches than multi-bucket alpha rendering — silky smooth even on Android emulators).
 * - Exact Desktop `globe.rs` 3D rotation matrix & quadratic Bezier route arcs.
 * - Supports slow continuous auto-rotation on Android TV (`autoRotate = true`, where drag isn't available)
 *   and zero-idle-cost touch drag + inertia on Phone/Tablet.
 */
@Composable
fun QzyriumGlobe(
    connected: Boolean,
    modifier: Modifier = Modifier,
    globeLocations: GlobeLocations = GlobeLocations(),
    interactive: Boolean = true,
    autoRotate: Boolean = false,
) {
    val c = LocalQzyriumColors.current
    val isRu = LocalIsRussian.current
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

    val geom = remember(globeLocations, isRu) {
        buildGlobeGeometry(globeLocations, isRu)
    }

    // Keep the last non-empty geometry during disconnect reverse-reveal animation
    val displayedGeomHolder = remember { arrayOf(CachedGlobeGeometry(null, emptyList())) }
    if (connected && (geom.originVec != null || geom.routes.isNotEmpty())) {
        displayedGeomHolder[0] = geom
    }

    val physics = remember { GlobePhysicsState() }
    val wakeChannel = remember { Channel<Unit>(Channel.CONFLATED) }

    val renderedPhiState = remember { mutableFloatStateOf(DEFAULT_PHI) }
    val renderedThetaState = remember { mutableFloatStateOf(DEFAULT_THETA) }
    val revealAgeState = remember { mutableFloatStateOf(if (connected) REVEAL_SECONDS else 0f) }
    val routeRevealState = remember { mutableFloatStateOf(if (connected && geom.routes.isNotEmpty()) REVEAL_SECONDS else 0f) }
    val dashPhaseState = remember { mutableFloatStateOf(0f) }

    val connectedRef = remember { booleanArrayOf(connected) }
    val hasRoutesRef = remember { booleanArrayOf(geom.routes.isNotEmpty()) }
    val autoRotateRef = remember { booleanArrayOf(autoRotate) }
    val prevRouteIdsHolder = remember { arrayOf<List<String>>(emptyList()) }
    connectedRef[0] = connected
    hasRoutesRef[0] = geom.routes.isNotEmpty()
    autoRotateRef[0] = autoRotate

    // Replay smooth tunnel reveal when routes arrive/change, and gently frame the first active tunnel
    // if the user hasn't manually spun the globe yet.
    LaunchedEffect(connected, globeLocations.routes) {
        val nextIds = globeLocations.routes.map { it.id }
        if (connected && nextIds.isNotEmpty() && prevRouteIdsHolder[0] != nextIds) {
            routeRevealState.floatValue = 0f
            prevRouteIdsHolder[0] = nextIds
        } else if (!connected) {
            prevRouteIdsHolder[0] = emptyList()
        }
        wakeChannel.trySend(Unit)
        if (connected && geom.routes.isNotEmpty() && !physics.userTouched && !autoRotate) {
            val firstRoute = geom.routes.first()
            val mid = firstRoute.arcSegments.firstOrNull()?.let { seg ->
                val midIdx = (ARC_SEGS / 2) * 3
                if (midIdx + 2 < seg.size) floatArrayOf(seg[midIdx], seg[midIdx + 1], seg[midIdx + 2]) else null
            } ?: firstRoute.destVec
            val len = sqrt(mid[0] * mid[0] + mid[1] * mid[1] + mid[2] * mid[2]).coerceAtLeast(0.001f)
            val nx = mid[0] / len
            val ny = mid[1] / len
            val nz = mid[2] / len
            // Current depth of tunnel midpoint
            val sp = sin(renderedPhiState.floatValue)
            val cp = cos(renderedPhiState.floatValue)
            val st = sin(renderedThetaState.floatValue)
            val ct = cos(renderedThetaState.floatValue)
            val currentDepth = -sp * ct * nx + st * ny + cp * ct * nz
            if (currentDepth < 0.35f) {
                val desiredPhi = atan2(-nx, nz)
                val desiredTheta = asin(ny.coerceIn(-0.92f, 0.92f)).coerceIn(-0.95f, 0.95f)
                // Shortest angular delta for phi
                var diff = desiredPhi - renderedPhiState.floatValue
                while (diff > PI.toFloat()) diff -= (2.0 * PI).toFloat()
                while (diff < -PI.toFloat()) diff += (2.0 * PI).toFloat()
                physics.targetPhi = renderedPhiState.floatValue + diff
                physics.targetTheta = desiredTheta
                wakeChannel.trySend(Unit)
            }
        }
    }

    // Wake animation loop whenever autoRotate or route state changes
    LaunchedEffect(autoRotate, connected, geom.routes.size) {
        wakeChannel.trySend(Unit)
    }

    // Preallocated draw-phase scratch buffers -> 0 allocations per frame!
    val bgHolder = remember { CachedBgBitmapHolder() }
    DisposableEffect(Unit) {
        onDispose { bgHolder.recycle() }
    }
    val dotCoordsHolder = remember { arrayOf(FloatArray(3072)) }
    val dotPaint = remember {
        Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE
            strokeCap = Paint.Cap.ROUND
        }
    }
    val arcPaint = remember {
        Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE
            strokeCap = Paint.Cap.ROUND
            strokeJoin = Paint.Join.ROUND
        }
    }
    val dashPaint = remember {
        Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE
            strokeCap = Paint.Cap.ROUND
            strokeJoin = Paint.Join.ROUND
        }
    }
    val markerPaint = remember {
        Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.FILL
        }
    }
    val leaderPaint = remember {
        Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE
        }
    }
    val labelPaint = remember {
        Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.FILL
            isFakeBoldText = true
        }
    }
    val arcLinesBuf = remember { FloatArray((ARC_SEGS + 2) * 4) }
    val dashLinesBuf = remember { FloatArray((ARC_SEGS + 2) * 4) }
    val endpointsBuf = remember { ArrayList<ProjectedEndpoint>(12) }
    val placedLabelsBuf = remember { ArrayList<PlacedLabelBox>(12) }
    val dyOffsetsBuf = remember { FloatArray(5) }
    val candidatesXBuf = remember { FloatArray(2) }

    // Unified draw-phase VSync loop:
    // - Runs at full VSync while user is dragging, coasting, or tunnels are revealing.
    // - On Android TV (`autoRotate = true`), rotates smoothly at ~30 FPS (minimal emulator/TV overhead).
    // - On Phone/Tablet at rest (after reveal completes), suspends completely (0% CPU/GPU).
    LaunchedEffect(lifecycleOwner) {
        lifecycleOwner.repeatOnLifecycle(Lifecycle.State.RESUMED) {
            var lastNanos = 0L
            while (true) {
                val isConn = connectedRef[0]
                val hasRoutes = hasRoutesRef[0]
                val isAuto = autoRotateRef[0]
                val targetReveal = if (isConn) REVEAL_SECONDS else 0f
                val targetRouteReveal = if (isConn && hasRoutes) REVEAL_SECONDS else 0f
                val revealing = abs(revealAgeState.floatValue - targetReveal) > 0.005f ||
                    abs(routeRevealState.floatValue - targetRouteReveal) > 0.005f
                val cameraMoving = physics.dragging ||
                    abs(physics.velPhi) > 0.002f ||
                    abs(physics.velTheta) > 0.002f ||
                    abs(physics.targetPhi - renderedPhiState.floatValue) > 0.0005f ||
                    abs(physics.targetTheta - renderedThetaState.floatValue) > 0.0005f

                val activePulse = isConn && hasRoutes && isAuto
                val needsFrame = isAuto || cameraMoving || revealing || activePulse
                if (!needsFrame) {
                    lastNanos = 0L
                    wakeChannel.receive()
                    continue
                }

                // When only slowly auto-rotating on TV (no drag/reveal), pace at ~30 FPS to stay ultra-light
                if (isAuto && !cameraMoving && !revealing) {
                    delay(32L)
                }

                withFrameNanos { frameNanos ->
                    val dt = if (lastNanos == 0L) {
                        0.016f
                    } else {
                        ((frameNanos - lastNanos) / 1_000_000_000f).coerceIn(0.001f, 0.06f)
                    }
                    lastNanos = frameNanos

                    // 1. Slow auto-rotation for Android TV
                    if (autoRotateRef[0] && !physics.dragging) {
                        physics.targetPhi += AUTO_ROTATE_SPEED * dt
                        renderedPhiState.floatValue = physics.targetPhi
                        renderedThetaState.floatValue = physics.targetTheta
                    } else {
                        // 2. Inertia coasting after drag release (matches Desktop friction = 3.2)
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
                        }

                        // 3. Smooth exponential LERP towards target camera
                        val dPhi = physics.targetPhi - renderedPhiState.floatValue
                        val dTheta = physics.targetTheta - renderedThetaState.floatValue
                        if (abs(dPhi) > 0.0004f || abs(dTheta) > 0.0004f) {
                            val blend = 1f - exp(-dt * CAMERA_LERP_SPEED)
                            renderedPhiState.floatValue += dPhi * blend
                            renderedThetaState.floatValue += dTheta * blend
                        } else {
                            renderedPhiState.floatValue = physics.targetPhi
                            renderedThetaState.floatValue = physics.targetTheta
                        }
                    }

                    // 4. Reveal timelines (forward on connect/new routes, reverse on disconnect)
                    val curReveal = revealAgeState.floatValue
                    val nextReveal = if (connectedRef[0]) {
                        (curReveal + dt).coerceAtMost(REVEAL_SECONDS)
                    } else {
                        (curReveal - dt * 1.4f).coerceAtLeast(0f)
                    }
                    revealAgeState.floatValue = nextReveal

                    val curRouteReveal = routeRevealState.floatValue
                    val nextRouteReveal = if (connectedRef[0] && hasRoutesRef[0]) {
                        (curRouteReveal + dt).coerceAtMost(REVEAL_SECONDS)
                    } else {
                        (curRouteReveal - dt * 1.4f).coerceAtLeast(0f)
                    }
                    routeRevealState.floatValue = nextRouteReveal

                    if (!connectedRef[0] && nextReveal <= 0.001f && nextRouteReveal <= 0.001f) {
                        displayedGeomHolder[0] = CachedGlobeGeometry(null, emptyList())
                    }

                    // 5. Gentle dash motion along active tunnels while animating
                    if (connectedRef[0] && hasRoutesRef[0]) {
                        dashPhaseState.floatValue = (dashPhaseState.floatValue + dt * 16f) % 20f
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
                    physics.userTouched = true
                    physics.velPhi = 0f
                    physics.velTheta = 0f
                    physics.targetPhi = renderedPhiState.floatValue
                    physics.targetTheta = renderedThetaState.floatValue
                    physics.lastDragNanos = System.nanoTime()
                    wakeChannel.trySend(Unit)
                },
                onDragEnd = {
                    physics.dragging = false
                    if (System.nanoTime() - physics.lastDragNanos > 85_000_000L) {
                        physics.velPhi = 0f
                        physics.velTheta = 0f
                    }
                    wakeChannel.trySend(Unit)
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
                // Positive dx rotates globe right matching Desktop `globe.rs` projection
                val dPhi = (dragAmount.x / density) * 0.0058f
                val dTheta = (dragAmount.y / density) * 0.0058f
                physics.targetPhi += dPhi
                physics.targetTheta = (physics.targetTheta + dTheta).coerceIn(-MAX_THETA, MAX_THETA)

                val instVp = (dPhi / dt).coerceIn(-8.0f, 8.0f)
                val instVt = (dTheta / dt).coerceIn(-8.0f, 8.0f)
                physics.velPhi = physics.velPhi * 0.55f + instVp * 0.45f
                physics.velTheta = physics.velTheta * 0.55f + instVt * 0.45f
                physics.lastDragNanos = now
                wakeChannel.trySend(Unit)
            }
        }
    } else {
        Modifier
    }

    val surfaceColor = remember(c.globeSurface, c.isDark) {
        if (c.isDark) mixColor(c.globeSurface, 0.92f, Color.Black) else c.globeSurface
    }
    val rimColor = remember(connected, c.primary, c.foreground, c.border) {
        if (connected) c.primary.copy(alpha = 0.24f) else c.foreground.copy(alpha = 0.16f)
    }
    val glowInner = remember(connected, c.primary, c.mutedForeground) {
        c.primary.copy(alpha = if (connected) 0.14f else 0.0f)
    }
    val glowMid = remember(connected, c.primary, c.mutedForeground) {
        c.primary.copy(alpha = if (connected) 0.06f else 0.0f)
    }
    val activeDotColor = remember(c.primary, c.isDark) {
        c.primary.copy(alpha = if (c.isDark) 0.84f else 0.72f)
    }
    val inactiveDotColor = remember(c.mutedForeground) {
        c.mutedForeground.copy(alpha = 0.56f)
    }
    val routeColorsArgb = remember(c.isDark) {
        IntArray(GLOBE_ROUTE_HUES.size) { idx -> globeRouteColor(idx, c.isDark).toArgb() }
    }

    Spacer(
        modifier = modifier
            .then(dragMod)
            .drawWithCache {
                val w = size.width
                val h = size.height
                val wInt = w.toInt()
                val hInt = h.toInt()
                val radius = min(w, h) * 0.43f
                val cx = w * 0.5f
                val cy = h * 0.5f
                val dotDiameter = (radius * 0.023f).coerceIn(1.5f * this.density, 3.0f * this.density)
                dotPaint.strokeWidth = dotDiameter
                arcPaint.strokeWidth = 1.9f * this.density
                dashPaint.strokeWidth = 2.4f * this.density
                leaderPaint.strokeWidth = 1.0f * this.density
                labelPaint.textSize = (if (autoRotate) 12.5f else 11.5f) * this.density

                val cachedBg = bgHolder.getOrRender(
                    w = wInt,
                    h = hInt,
                    radius = radius,
                    cx = cx,
                    cy = cy,
                    surfaceArgb = surfaceColor.toArgb(),
                    rimArgb = rimColor.toArgb(),
                    glowInnerArgb = glowInner.toArgb(),
                    glowMidArgb = glowMid.toArgb(),
                    showGlow = connected,
                    rimStrokePx = 1.1f * this.density,
                )

                val originBaseColor = c.mutedForeground
                val labelTextColor = c.foreground

                onDrawBehind {
                    if (w <= 4f || h <= 4f) return@onDrawBehind

                    val phi = renderedPhiState.floatValue
                    val theta = renderedThetaState.floatValue
                    val age = revealAgeState.floatValue
                    val routeAge = routeRevealState.floatValue
                    val dashPhase = dashPhaseState.floatValue

                    val power = (age / REVEAL_SECONDS).coerceIn(0f, 1f)
                    val intensity = easeOutCubic(power)
                    val markersAlpha = easeOutCubic(routeAge / 0.35f)

                    // Precompute rotation matrix elements once per frame (matches Desktop `globe.rs`)
                    val sp = sin(phi)
                    val cp = cos(phi)
                    val st = sin(theta)
                    val ct = cos(theta)
                    val spst = sp * st
                    val cpst = cp * st
                    val spct = sp * ct
                    val cpct = cp * ct

                    drawIntoCanvas { canvas ->
                        val nc = canvas.nativeCanvas

                        // 0 & 1. Blit pre-rendered sphere + radial glow in a single tight-cropped GPU texture copy
                        if (cachedBg != null && !cachedBg.isRecycled) {
                            nc.drawBitmap(cachedBg, bgHolder.drawLeft, bgHolder.drawTop, null)
                        }

                        // 2. Single batched drawPoints call for all front-hemisphere land dots
                        val pts = points
                        if (pts.isNotEmpty()) {
                            var coords = dotCoordsHolder[0]
                            var outPos = 0
                            var idx = 0
                            val total = pts.size
                            while (idx + 2 < total) {
                                val x = pts[idx]
                                val y = pts[idx + 1]
                                val z = pts[idx + 2]
                                idx += 3

                                val depth = -spct * x + st * y + cpct * z
                                if (depth >= 0.0f) {
                                    if (outPos + 2 > coords.size) {
                                        coords = coords.copyOf(coords.size * 2)
                                        dotCoordsHolder[0] = coords
                                    }
                                    coords[outPos] = cx + (cp * x + sp * z) * radius
                                    coords[outPos + 1] = cy - (spst * x + ct * y - cpst * z) * radius
                                    outPos += 2
                                }
                            }
                            if (outPos > 0) {
                                dotPaint.color = mixColor(activeDotColor, intensity, inactiveDotColor).toArgb()
                                nc.drawPoints(coords, 0, outPos, dotPaint)
                            }
                        }

                        // 3. Origin marker (also visible while disconnected / DIRECT mode), plus 3D tunnel arcs & country labels
                        val activeGeom = if (connected) geom else displayedGeomHolder[0]
                        val originVec = activeGeom.originVec ?: geom.originVec
                        if (originVec != null) {
                            val originAlpha = if (connected && routeAge > 0.01f) markersAlpha else 0.78f
                            val ox = originVec[0]
                            val oy = originVec[1]
                            val oz = originVec[2]
                            val depth = -spct * ox + st * oy + cpct * oz
                            if (depth >= 0.0f) {
                                val sx = cx + (cp * ox + sp * oz) * radius
                                val sy = cy - (spst * ox + ct * oy - cpst * oz) * radius
                                markerPaint.color = originBaseColor.copy(alpha = 0.25f * originAlpha).toArgb()
                                nc.drawCircle(sx, sy, 5.2f * this.density, markerPaint)
                                markerPaint.color = originBaseColor.copy(alpha = 0.78f * originAlpha).toArgb()
                                nc.drawCircle(sx, sy, 2.7f * this.density, markerPaint)
                            }
                        }

                        if (routeAge > 0.01f && activeGeom.routes.isNotEmpty()) {

                            val tDraw = ((routeAge - 0.30f) / 1.45f).coerceIn(0f, 1f)
                            val drawProgress = easeOutCubic(tDraw)
                            val baseArcAlpha = if (tDraw < 0.2f) {
                                0.80f * easeOutCubic(tDraw / 0.2f)
                            } else {
                                0.80f - 0.36f * easeOutCubic((tDraw - 0.2f) / 0.8f)
                            }
                            val dashFade = easeOutCubic((routeAge - 1.35f) / 0.75f)
                            val dashShift = (dashPhase * 0.25f)

                            endpointsBuf.clear()

                            for (route in activeGeom.routes) {
                                val routeArgb = routeColorsArgb[Math.floorMod(route.colorIndex, routeColorsArgb.size)]
                                val rgb = routeArgb and 0x00FFFFFF

                                // Tunnel arcs drawn via flat batched drawLines (zero Skia Path/DashPathEffect GPU mask stalls!)
                                val arcAlphaByte = (baseArcAlpha * markersAlpha * 255f).toInt().coerceIn(0, 255)
                                arcPaint.color = (arcAlphaByte shl 24) or rgb
                                val dashAlphaByte = (dashFade * markersAlpha * 245f).toInt().coerceIn(0, 255)
                                dashPaint.color = (dashAlphaByte shl 24) or rgb
                                val drawDashes = dashFade > 0.02f && dashAlphaByte > 4

                                for (seg in route.arcSegments) {
                                    val segVertCount = seg.size / 3
                                    if (segVertCount < 2) continue
                                    val limit = drawProgress * (segVertCount - 1)
                                    var arcOut = 0
                                    var dashOut = 0
                                    var hasPrev = false
                                    var prevX = 0f
                                    var prevY = 0f

                                    for (i in 0 until segVertCount) {
                                        if (i.toFloat() > limit + 0.999f) break
                                        val bIdx = i * 3
                                        val x = seg[bIdx]
                                        val y = seg[bIdx + 1]
                                        val z = seg[bIdx + 2]
                                        val rx = cp * x + sp * z
                                        val ry = spst * x + ct * y - cpst * z
                                        val depth = -spct * x + st * y + cpct * z
                                        // Hide portion occluded behind the sphere, keep elevated arc passing over horizon
                                        if (depth < 0f && rx * rx + ry * ry < 1f) {
                                            hasPrev = false
                                            continue
                                        }
                                        val px = cx + rx * radius
                                        val py = cy - ry * radius
                                        if (hasPrev) {
                                            val frac = (limit + 1f - i.toFloat()).coerceIn(0f, 1f)
                                            val endX = prevX + (px - prevX) * frac
                                            val endY = prevY + (py - prevY) * frac
                                            if (arcOut + 4 <= arcLinesBuf.size) {
                                                arcLinesBuf[arcOut++] = prevX
                                                arcLinesBuf[arcOut++] = prevY
                                                arcLinesBuf[arcOut++] = endX
                                                arcLinesBuf[arcOut++] = endY
                                            }
                                            if (drawDashes) {
                                                // Smooth flowing dashed highlight along segment index without DashPathEffect
                                                val cycle = ((i.toFloat() - dashShift) % 4f + 4f) % 4f
                                                if (cycle < 1.85f && dashOut + 4 <= dashLinesBuf.size) {
                                                    dashLinesBuf[dashOut++] = prevX
                                                    dashLinesBuf[dashOut++] = prevY
                                                    dashLinesBuf[dashOut++] = endX
                                                    dashLinesBuf[dashOut++] = endY
                                                }
                                            }
                                        }
                                        prevX = px
                                        prevY = py
                                        hasPrev = true
                                    }

                                    if (arcOut >= 4) {
                                        nc.drawLines(arcLinesBuf, 0, arcOut, arcPaint)
                                    }
                                    if (dashOut >= 4) {
                                        nc.drawLines(dashLinesBuf, 0, dashOut, dashPaint)
                                    }
                                }

                                // Intermediate hops
                                val hopAlphaByte = (0.88f * markersAlpha * 255f).toInt().coerceIn(0, 255)
                                markerPaint.color = (hopAlphaByte shl 24) or rgb
                                for (hv in route.hopVecs) {
                                    val hx = hv[0]
                                    val hy = hv[1]
                                    val hz = hv[2]
                                    val depth = -spct * hx + st * hy + cpct * hz
                                    if (depth >= 0.0f) {
                                        val sx = cx + (cp * hx + sp * hz) * radius
                                        val sy = cy - (spst * hx + ct * hy - cpst * hz) * radius
                                        nc.drawCircle(sx, sy, 2.8f * this.density, markerPaint)
                                    }
                                }

                                // Destination endpoint marker (halo + core)
                                val dv = route.destVec
                                val dx = dv[0]
                                val dy = dv[1]
                                val dz = dv[2]
                                val depth = -spct * dx + st * dy + cpct * dz
                                if (depth >= 0.0f) {
                                    val ex = cx + (cp * dx + sp * dz) * radius
                                    val ey = cy - (spst * dx + ct * dy - cpst * dz) * radius
                                    val coreR = 3.8f * this.density
                                    val haloAlpha = (0.26f * markersAlpha * 255f).toInt().coerceIn(0, 255)
                                    markerPaint.color = (haloAlpha shl 24) or rgb
                                    nc.drawCircle(ex, ey, coreR + 4.2f * this.density, markerPaint)

                                    val coreAlpha = (markersAlpha * 255f).toInt().coerceIn(0, 255)
                                    markerPaint.color = (coreAlpha shl 24) or rgb
                                    nc.drawCircle(ex, ey, coreR, markerPaint)

                                    // Group endpoints sharing the same coordinates
                                    var merged = false
                                    for (ep in endpointsBuf) {
                                        if (abs(ep.x - ex) < 2f && abs(ep.y - ey) < 2f) {
                                            ep.count++
                                            merged = true
                                            break
                                        }
                                    }
                                    if (!merged) {
                                        endpointsBuf.add(
                                            ProjectedEndpoint(
                                                x = ex,
                                                y = ey,
                                                depth = depth,
                                                colorArgb = routeArgb,
                                                label = route.destinationLabel,
                                                count = 1,
                                            ),
                                        )
                                    }
                                }
                            }

                            // Country destination labels with leader lines & overlap avoidance (matches `globe.rs`)
                            if (endpointsBuf.isNotEmpty() && markersAlpha > 0.15f) {
                                endpointsBuf.sortByDescending { it.depth }
                                placedLabelsBuf.clear()
                                val textAlpha = (markersAlpha * 255f).toInt().coerceIn(0, 255)
                                labelPaint.color = (textAlpha shl 24) or (labelTextColor.toArgb() and 0x00FFFFFF)
                                val padX = 8f * this.density
                                val padY = 10f * this.density
                                val textOffsetX = 9f * this.density
                                val rowH = 18f * this.density
                                dyOffsetsBuf[0] = 0f
                                dyOffsetsBuf[1] = -rowH
                                dyOffsetsBuf[2] = rowH
                                dyOffsetsBuf[3] = -rowH * 2f
                                dyOffsetsBuf[4] = rowH * 2f

                                for (ep in endpointsBuf) {
                                    if (ep.label.isBlank()) continue
                                    val text = if (ep.count > 1) "${ep.label} · ${ep.count}" else ep.label
                                    val textW = labelPaint.measureText(text) + 4f * this.density

                                    var placed = false
                                    for (dyIdx in 0 until 5) {
                                        if (placed) break
                                        val ly = ep.y + dyOffsetsBuf[dyIdx]
                                        if (ly - padY < padY || ly + padY > h - padY) continue
                                        candidatesXBuf[0] = ep.x + textOffsetX
                                        candidatesXBuf[1] = ep.x - textW - textOffsetX
                                        for (lxIdx in 0 until 2) {
                                            val lx = candidatesXBuf[lxIdx]
                                            if (lx < padX || lx + textW > w - padX) continue
                                            var overlaps = false
                                            for (box in placedLabelsBuf) {
                                                if (abs(ly - box.y) < rowH && lx < box.x + box.w + 4f * this.density && lx + textW + 4f * this.density > box.x) {
                                                    overlaps = true
                                                    break
                                                }
                                            }
                                            if (overlaps) continue

                                            placedLabelsBuf.add(PlacedLabelBox(lx, ly, textW))
                                            val leaderAlpha = (0.72f * markersAlpha * 255f).toInt().coerceIn(0, 255)
                                            leaderPaint.color = (leaderAlpha shl 24) or (ep.colorArgb and 0x00FFFFFF)
                                            val anchorX = if (lx < ep.x) lx + textW else lx - 2f * this.density
                                            nc.drawLine(ep.x, ep.y, anchorX, ly, leaderPaint)
                                            nc.drawText(text, lx + 2f * this.density, ly + 4f * this.density, labelPaint)
                                            placed = true
                                            break
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            },
    )
}
