package com.qzyrium.vpn.ui.components

import android.graphics.Paint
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
import com.qzyrium.vpn.ui.theme.LocalIsRussian
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.baseGlobeRouteColors
import com.qzyrium.vpn.ui.theme.mixColor
import com.qzyrium.vpn.ui.theme.normalizeGlobeRouteColors
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.exp
import kotlin.math.min
import kotlin.math.sin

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

    val geom = remember(globeLocations, isRu, points) {
        buildGlobeGeometry(globeLocations, isRu, points)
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
    val wasConnectedRef = remember { booleanArrayOf(connected) }
    val retractStartAgeRef = remember { floatArrayOf(REVEAL_SECONDS) }
    val hasRoutesRef = remember { booleanArrayOf(geom.routes.isNotEmpty()) }
    val autoRotateRef = remember { booleanArrayOf(autoRotate) }
    val prevRouteIdsHolder = remember { arrayOf<List<String>>(emptyList()) }
    if (wasConnectedRef[0] && !connected) {
        retractStartAgeRef[0] = routeRevealState.floatValue.coerceAtLeast(0.01f)
    }
    wasConnectedRef[0] = connected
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
            val updated = frameRouteOnFrontHemisphere(
                firstRoute = geom.routes.first(),
                currentPhi = renderedPhiState.floatValue,
                currentTheta = renderedThetaState.floatValue,
                physics = physics,
            )
            if (updated) {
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
        onDispose { bgHolder.clear() }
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
    val endpointsPool = remember { ArrayList<ProjectedEndpoint>(12) }
    val placedLabelsPool = remember { ArrayList<PlacedLabelBox>(12) }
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
    val activeDotColor = remember(c.globeActive, c.isDark) {
        c.globeActive.copy(alpha = if (c.isDark) 0.84f else 0.72f)
    }
    val inactiveDotColor = remember(c.mutedForeground) {
        c.mutedForeground.copy(alpha = 0.56f)
    }
    val routeColorsArgb = remember(c.globeRoutes, c.globeActive, c.globeSurface, c.isDark) {
        val resolved = c.globeRoutes.ifEmpty {
            normalizeGlobeRouteColors(baseGlobeRouteColors(c.isDark), c.globeActive, c.globeSurface, c.isDark)
        }
        IntArray(resolved.size) { idx -> resolved[idx].toArgb() }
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
                labelPaint.textSize = (if (!interactive) 12.5f else 11.5f) * this.density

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
                        val isConnectedNow = connectedRef[0]
                        val activeGeom = if (isConnectedNow) geom else displayedGeomHolder[0]
                        val originVec = activeGeom.originVec ?: geom.originVec
                        if (originVec != null) {
                            val originAlpha = if (isConnectedNow && routeAge > 0.01f) markersAlpha else 0.78f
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
                            val drawProgress: Float
                            val baseArcAlpha: Float
                            val dashFade: Float
                            val destAlpha: Float
                            val hopBase: Float
                            val retracting = !isConnectedNow

                            if (isConnectedNow) {
                                val tDraw = ((routeAge - 0.30f) / 1.45f).coerceIn(0f, 1f)
                                drawProgress = easeOutCubic(tDraw)
                                baseArcAlpha = if (tDraw < 0.2f) {
                                    0.80f * easeOutCubic(tDraw / 0.2f)
                                } else {
                                    0.80f - 0.36f * easeOutCubic((tDraw - 0.2f) / 0.8f)
                                }
                                dashFade = easeOutCubic((routeAge - 1.35f) / 0.75f)
                                destAlpha = markersAlpha
                                hopBase = markersAlpha
                            } else {
                                val startAge = retractStartAgeRef[0].coerceAtLeast(0.01f)
                                val startMarkers = easeOutCubic((startAge / 0.35f).coerceIn(0f, 1f))
                                val startT = ((startAge - 0.30f) / 1.45f).coerceIn(0f, 1f)
                                val startDraw = easeOutCubic(startT)
                                val startAlpha = if (startT < 0.2f) {
                                    0.80f * easeOutCubic(startT / 0.2f)
                                } else {
                                    0.80f - 0.36f * easeOutCubic((startT - 0.2f) / 0.8f)
                                }
                                val startDashFade = easeOutCubic(((startAge - 1.35f) / 0.75f).coerceIn(0f, 1f))

                                val retract = (1f - (routeAge / startAge).coerceIn(0f, 1f)).coerceIn(0f, 1f)
                                dashFade = startDashFade * (1f - easeOutCubic((retract / 0.25f).coerceIn(0f, 1f)))
                                destAlpha = startMarkers * (1f - easeOutCubic((retract / 0.30f).coerceIn(0f, 1f)))
                                drawProgress = startDraw * (1f - easeOutCubic(((retract - 0.04f) / 0.82f).coerceIn(0f, 1f)))
                                val taperRef = startDraw.coerceIn(0.0001f, 0.20f)
                                baseArcAlpha = startAlpha * easeOutCubic((drawProgress / taperRef).coerceIn(0f, 1f))
                                hopBase = startMarkers
                            }
                            val dashShift = (dashPhase * 0.25f)

                            var endpointCount = 0

                            for (route in activeGeom.routes) {
                                val routeArgb = routeColorsArgb[Math.floorMod(route.colorIndex, routeColorsArgb.size)]
                                val rgb = routeArgb and 0x00FFFFFF

                                // Tunnel arcs drawn via flat batched drawLines (zero Skia Path/DashPathEffect GPU mask stalls!)
                                val arcAlphaByte = (baseArcAlpha * hopBase * 255f).toInt().coerceIn(0, 255)
                                arcPaint.color = (arcAlphaByte shl 24) or rgb
                                val dashAlphaByte = (dashFade * hopBase * 245f).toInt().coerceIn(0, 255)
                                dashPaint.color = (dashAlphaByte shl 24) or rgb
                                val drawDashes = dashFade > 0.02f && dashAlphaByte > 4

                                val segCount = route.arcSegments.size
                                for (segIdx in 0 until segCount) {
                                    val segDraw = (drawProgress * segCount - segIdx).coerceIn(0f, 1f)
                                    if (segDraw <= 0.001f) continue
                                    val seg = route.arcSegments[segIdx]
                                    val segVertCount = seg.size / 3
                                    if (segVertCount < 2) continue
                                    val limit = segDraw * (segVertCount - 1)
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
                                            if (arcAlphaByte > 0 && arcOut + 4 <= arcLinesBuf.size) {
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
                                val hopSegDenom = segCount.coerceAtLeast(1).toFloat()
                                for (hopIdx in route.hopVecs.indices) {
                                    val hopAlpha = if (retracting) {
                                        val u = (hopIdx + 1).toFloat() / hopSegDenom
                                        hopBase * ((drawProgress - (u - 0.08f)) / 0.14f).coerceIn(0f, 1f)
                                    } else {
                                        hopBase
                                    }
                                    if (hopAlpha <= 0.005f) continue
                                    val hopAlphaByte = (0.88f * hopAlpha * 255f).toInt().coerceIn(0, 255)
                                    markerPaint.color = (hopAlphaByte shl 24) or rgb
                                    val hv = route.hopVecs[hopIdx]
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
                                if (destAlpha > 0.01f) {
                                    val dv = route.destVec
                                    val dx = dv[0]
                                    val dy = dv[1]
                                    val dz = dv[2]
                                    val depth = -spct * dx + st * dy + cpct * dz
                                    if (depth >= 0.0f) {
                                        val ex = cx + (cp * dx + sp * dz) * radius
                                        val ey = cy - (spst * dx + ct * dy - cpst * dz) * radius
                                        val coreR = 3.8f * this.density
                                        val haloAlpha = (0.26f * destAlpha * 255f).toInt().coerceIn(0, 255)
                                        markerPaint.color = (haloAlpha shl 24) or rgb
                                        nc.drawCircle(ex, ey, coreR + 4.2f * this.density, markerPaint)

                                        val coreAlpha = (destAlpha * 255f).toInt().coerceIn(0, 255)
                                        markerPaint.color = (coreAlpha shl 24) or rgb
                                        nc.drawCircle(ex, ey, coreR, markerPaint)

                                        // Group endpoints sharing the same coordinates
                                        var merged = false
                                        for (epIdx in 0 until endpointCount) {
                                            val ep = endpointsPool[epIdx]
                                            if (abs(ep.x - ex) < 2f && abs(ep.y - ey) < 2f) {
                                                ep.count++
                                                merged = true
                                                break
                                            }
                                        }
                                        if (!merged) {
                                            val ep = if (endpointCount < endpointsPool.size) {
                                                endpointsPool[endpointCount]
                                            } else {
                                                ProjectedEndpoint().also { endpointsPool.add(it) }
                                            }
                                            ep.x = ex
                                            ep.y = ey
                                            ep.depth = depth
                                            ep.colorArgb = routeArgb
                                            ep.route = route
                                            ep.count = 1
                                            endpointCount++
                                        }
                                    }
                                }
                            }

                            // Country destination labels with leader lines & overlap avoidance (matches `globe.rs`)
                            if (endpointCount > 0 && destAlpha > 0.15f) {
                                drawDestinationLabels(
                                    nc = nc,
                                    w = w,
                                    h = h,
                                    density = this.density,
                                    markersAlpha = destAlpha,
                                    labelTextArgb = labelTextColor.toArgb(),
                                    endpointCount = endpointCount,
                                    endpointsPool = endpointsPool,
                                    placedLabelsPool = placedLabelsPool,
                                    dyOffsetsBuf = dyOffsetsBuf,
                                    candidatesXBuf = candidatesXBuf,
                                    leaderPaint = leaderPaint,
                                    labelPaint = labelPaint,
                                )
                            }
                        }
                    }
                }
            },
    )
}
