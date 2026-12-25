package com.qzyrium.vpn.ui.components

import android.animation.ValueAnimator
import android.content.Context
import android.graphics.BitmapShader
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.Shader
import android.os.Build
import android.os.PowerManager
import android.os.SystemClock
import android.provider.Settings
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.input.pointer.PointerEventType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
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
import kotlinx.coroutines.withTimeoutOrNull
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.exp
import kotlin.math.hypot
import kotlin.math.sin

/**
 * High-performance 3D dotted Globe with Desktop-accurate tunnel arcs, hop nodes & country labels:
 * - Full-bleed layout with deep pinch-to-zoom (`[0.65, 3.2]`), quick double-tap zoom toggle, and
 *   soft viewport-edge fade matching Desktop `7a19ab6`.
 * - Reusable fixed-size 256x256 normalized glow Bitmap + direct sphere/rim `drawCircle`
 *   (0 Bitmap allocations during zoom or resize).
 * - Batched `nativeCanvas.drawPoints` for static land, soft-faded edge dots, and up to 4 intensity-
 *   bucketed living-city twinkle calls.
 * - Interactive route highlight with frozen disconnect highlight age matching Desktop `a5d74b7`
 *   and subtle power-button hover/focus preview intensity matching Desktop `3cac574`.
 * - Suspends completely (0 FPS, 0% CPU/GPU) at rest when twinkle/autoRotate are idle or inactive.
 */
internal fun areSystemAnimatorsEnabled(context: Context): Boolean =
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

@Composable
fun QzyriumGlobe(
    connected: Boolean,
    modifier: Modifier = Modifier,
    globeLocations: GlobeLocations = GlobeLocations(),
    interactive: Boolean = true,
    autoRotate: Boolean = false,
    twinkleEnabled: Boolean = true,
    highlightedRouteId: String? = null,
    powerPreviewActive: Boolean = false,
    reservedEndDp: Dp = 0.dp,
    reservedTopDp: Dp = 0.dp,
    reservedBottomDp: Dp = 0.dp,
) {
    val c = LocalQzyriumColors.current
    val isRu = LocalIsRussian.current
    val context = LocalContext.current
    val density = LocalDensity.current.density
    val lifecycleOwner = LocalLifecycleOwner.current
    val windowFocused = LocalWindowInfo.current.isWindowFocused

    var points by remember { mutableStateOf(GlobeLandCache.peek() ?: FloatArray(0)) }
    val dotLayersState = remember { mutableStateOf<GlobeDotLayers?>(null) }
    LaunchedEffect(points) {
        dotLayersState.value = if (points.isNotEmpty()) {
            withContext(Dispatchers.Default) {
                GlobeLandCache.getOrBuildDotLayers(points)
            }
        } else {
            null
        }
    }
    val dotLayers = dotLayersState.value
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
    SideEffect {
        if (connected && (geom.originVec != null || geom.routes.isNotEmpty())) {
            displayedGeomHolder[0] = geom
        }
    }

    val physics = remember { GlobePhysicsState() }
    val wakeChannel = remember { Channel<Unit>(Channel.CONFLATED) }

    val renderedPhiState = remember { mutableFloatStateOf(DEFAULT_PHI) }
    val renderedThetaState = remember { mutableFloatStateOf(DEFAULT_THETA) }
    val renderedScaleState = remember { mutableFloatStateOf(DEFAULT_GLOBE_SCALE) }
    val previewProgressState = remember { mutableFloatStateOf(0f) }
    val revealAgeState = remember { mutableFloatStateOf(if (connected) REVEAL_SECONDS else 0f) }
    val routeRevealState = remember { mutableFloatStateOf(if (connected && geom.routes.isNotEmpty()) REVEAL_SECONDS else 0f) }
    val dashPhaseState = remember { mutableFloatStateOf(0f) }
    val highlightTickState = remember { mutableFloatStateOf(0f) }
    val twinkleTimeState = remember { mutableFloatStateOf(0f) }
    val endpointPulseProgressState = remember { mutableFloatStateOf(-1f) }

    val connectedRef = remember { booleanArrayOf(connected) }
    val wasConnectedRef = remember { booleanArrayOf(connected) }
    val retractStartAgeRef = remember { floatArrayOf(REVEAL_SECONDS) }
    val hasRoutesRef = remember { booleanArrayOf(geom.routes.isNotEmpty()) }
    val autoRotateRef = remember { booleanArrayOf(autoRotate) }
    val twinkleEnabledRef = remember { booleanArrayOf(twinkleEnabled) }
    val powerPreviewRef = remember { booleanArrayOf(powerPreviewActive) }
    val windowFocusedRef = remember { booleanArrayOf(windowFocused) }
    val animatorsEnabledRef = remember { booleanArrayOf(areSystemAnimatorsEnabled(context.applicationContext)) }
    val powerManager = remember(context) {
        context.applicationContext.getSystemService(Context.POWER_SERVICE) as? PowerManager
    }
    val powerSaveCache = remember { longArrayOf(0L, 0L) } // [lastCheckMs, isPowerSave(0/1)]
    val prevRouteIdsHolder = remember { arrayOf<List<String>>(emptyList()) }
    val highlightedRouteIdRef = remember { arrayOf(highlightedRouteId) }
    val displayedHighlightIdRef = remember { arrayOf(highlightedRouteId) }
    val highlightSinceNanosRef = remember { longArrayOf(System.nanoTime()) }
    val disconnectActiveAgeRef = remember { floatArrayOf(HIGHLIGHT_DASH_DURATION_SECS) }

    SideEffect {
        if (wasConnectedRef[0] && !connected) {
            retractStartAgeRef[0] = routeRevealState.floatValue.coerceAtLeast(0.01f)
            // Freeze highlight age at disconnect start (Desktop `a5d74b7`)
            disconnectActiveAgeRef[0] = ((System.nanoTime() - highlightSinceNanosRef[0]) / 1_000_000_000f)
                .coerceIn(0f, HIGHLIGHT_DASH_DURATION_SECS)
        } else if (!wasConnectedRef[0] && connected) {
            disconnectActiveAgeRef[0] = HIGHLIGHT_DASH_DURATION_SECS
            displayedHighlightIdRef[0] = highlightedRouteId
        }
        if (connected) {
            displayedHighlightIdRef[0] = highlightedRouteId
        }
        wasConnectedRef[0] = connected
        connectedRef[0] = connected
        hasRoutesRef[0] = geom.routes.isNotEmpty()
        autoRotateRef[0] = autoRotate
        twinkleEnabledRef[0] = twinkleEnabled
        powerPreviewRef[0] = powerPreviewActive
        highlightedRouteIdRef[0] = highlightedRouteId
        windowFocusedRef[0] = windowFocused
    }
    DisposableEffect(lifecycleOwner, context) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_RESUME) {
                animatorsEnabledRef[0] = areSystemAnimatorsEnabled(context.applicationContext)
                wakeChannel.trySend(Unit)
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose { lifecycleOwner.lifecycle.removeObserver(observer) }
    }

    // Replay smooth tunnel reveal when routes arrive/change, and gently frame the first active tunnel
    // if the user hasn't manually spun the globe yet.
    LaunchedEffect(connected, geom) {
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

    // Smoothly frame & animate dashes when the user pins/highlights a route pill.
    LaunchedEffect(connected, highlightedRouteId) {
        if (connected && highlightedRouteId != null) {
            highlightSinceNanosRef[0] = System.nanoTime()
            highlightTickState.floatValue = 0f
            val targetRoute = geom.routes.firstOrNull { it.id == highlightedRouteId }
            if (targetRoute != null && !autoRotate) {
                frameRouteOnFrontHemisphere(
                    firstRoute = targetRoute,
                    currentPhi = renderedPhiState.floatValue,
                    currentTheta = renderedThetaState.floatValue,
                    physics = physics,
                )
            }
            wakeChannel.trySend(Unit)
        } else {
            wakeChannel.trySend(Unit)
        }
    }

    // Wake animation loop whenever autoRotate, twinkle, preview, window focus, or route state changes
    LaunchedEffect(autoRotate, connected, geom.routes.size, twinkleEnabled, powerPreviewActive, windowFocused) {
        wakeChannel.trySend(Unit)
    }

    // Isolated low-FPS tunnel endpoint pulse loop with 0-FPS rest pauses.
    // Drives only the lightweight top RenderNode layer (never redraws land dots, arcs, or labels).
    LaunchedEffect(lifecycleOwner, connected, geom.routes.isNotEmpty(), windowFocused) {
        if (!connected || geom.routes.isEmpty() || !windowFocused) {
            endpointPulseProgressState.floatValue = -1f
            return@LaunchedEffect
        }
        lifecycleOwner.repeatOnLifecycle(Lifecycle.State.RESUMED) {
            animatorsEnabledRef[0] = areSystemAnimatorsEnabled(context.applicationContext)
            try {
                while (true) {
                    if (!shouldRunAndroidEndpointPulseLoop(
                            connected = connectedRef[0],
                            hasRoutes = hasRoutesRef[0],
                            animatorsEnabled = animatorsEnabledRef[0],
                            windowFocused = windowFocusedRef[0],
                        )
                    ) {
                        endpointPulseProgressState.floatValue = -1f
                        return@repeatOnLifecycle
                    }
                    val nowMs = SystemClock.elapsedRealtime()
                    if (nowMs - powerSaveCache[0] >= 10_000L || powerSaveCache[0] == 0L) {
                        powerSaveCache[0] = nowMs
                        powerSaveCache[1] = if (powerManager?.isPowerSaveMode == true) 1L else 0L
                    }
                    val timings = androidEndpointPulseTimings(powerSaveCache[1] != 0L)
                    val startedMs = SystemClock.elapsedRealtime()
                    while (true) {
                        val elapsed = SystemClock.elapsedRealtime() - startedMs
                        if (elapsed >= timings.activeMs) break
                        endpointPulseProgressState.floatValue =
                            easeOutCubic(elapsed.toFloat() / timings.activeMs.toFloat())
                        delay(timings.frameMs)
                    }
                    endpointPulseProgressState.floatValue = -1f
                    delay(timings.pauseMs)
                }
            } finally {
                endpointPulseProgressState.floatValue = -1f
            }
        }
    }

    // Preallocated draw-phase scratch buffers -> 0 allocations per frame!
    val glowHolder = remember { CachedGlowBitmapHolder() }
    DisposableEffect(Unit) {
        onDispose { glowHolder.clear() }
    }
    val glowRect = remember { RectF() }
    val dotsCache = remember { ProjectedAndroidDotsCache() }
    val dotMesh = remember { BatchedDotQuadMesh() }
    val dotVerticesPaint = remember {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            GlobeDotSpriteCache.get()?.let { sprite ->
                Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG).apply {
                    color = android.graphics.Color.WHITE
                    shader = BitmapShader(sprite, Shader.TileMode.CLAMP, Shader.TileMode.CLAMP)
                }
            }
        } else {
            null
        }
    }
    val bucket0CoordsHolder = remember { arrayOf(FloatArray(512)) }
    val bucket1CoordsHolder = remember { arrayOf(FloatArray(512)) }
    val bucket2CoordsHolder = remember { arrayOf(FloatArray(512)) }
    val bucket3CoordsHolder = remember { arrayOf(FloatArray(256)) }
    val glowPaint = remember {
        Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
    }
    val sphereFillPaint = remember {
        Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.FILL
        }
    }
    val sphereRimPaint = remember {
        Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE
        }
    }
    val dotPaint = remember {
        Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE
            strokeCap = Paint.Cap.ROUND
        }
    }
    val edgeDotPaint = remember {
        Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE
            strokeCap = Paint.Cap.ROUND
        }
    }
    val haloPaint = remember {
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
    val endpointPulsePool = remember { ProjectedEndpointPulsePool(12) }
    val endpointPulsePaint = remember {
        Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE
        }
    }
    val placedLabelsPool = remember { ArrayList<PlacedLabelBox>(12) }
    val dyOffsetsBuf = remember { FloatArray(5) }
    val candidatesXBuf = remember { FloatArray(2) }

    // Unified draw-phase VSync loop:
    // - Runs at full VSync while dragging, pinching, coasting, zooming, previewing, or revealing.
    // - On Android TV (`autoRotate = true`), rotates smoothly at ~30 FPS.
    // - At rest (after reveal/highlight settle), paces twinkle or suspends completely (0 FPS).
    LaunchedEffect(lifecycleOwner) {
        lifecycleOwner.repeatOnLifecycle(Lifecycle.State.RESUMED) {
            var lastNanos = 0L
            while (true) {
                val isConn = connectedRef[0]
                val hasRoutes = hasRoutesRef[0]
                val isAuto = autoRotateRef[0]
                val animAllowed = animatorsEnabledRef[0]
                val targetReveal = if (isConn) REVEAL_SECONDS else 0f
                val targetRouteReveal = if (isConn && hasRoutes) REVEAL_SECONDS else 0f
                val revealing = abs(revealAgeState.floatValue - targetReveal) > 0.005f ||
                    abs(routeRevealState.floatValue - targetRouteReveal) > 0.005f
                val targetPreview = if (powerPreviewRef[0] && windowFocusedRef[0]) 1f else 0f
                val previewAnimating = abs(previewProgressState.floatValue - targetPreview) > 0.003f
                val cameraMoving = (!physics.dragging && !physics.pinching &&
                    (abs(physics.velPhi) > 0.002f || abs(physics.velTheta) > 0.002f)) ||
                    abs(physics.targetPhi - renderedPhiState.floatValue) > 0.0005f ||
                    abs(physics.targetTheta - renderedThetaState.floatValue) > 0.0005f ||
                    abs(physics.targetScale - renderedScaleState.floatValue) > 0.0005f

                val highlightAge = if (isConn && highlightedRouteIdRef[0] != null) {
                    ((System.nanoTime() - highlightSinceNanosRef[0]) / 1_000_000_000f).coerceAtLeast(0f)
                } else {
                    HIGHLIGHT_DASH_DURATION_SECS
                }
                val highlightAnimating = animAllowed &&
                    isConn &&
                    hasRoutes &&
                    highlightedRouteIdRef[0] != null &&
                    highlightAge < HIGHLIGHT_DASH_DURATION_SECS

                val activePulse = isConn && hasRoutes && isAuto
                val twinkleLoopActive = shouldRunAndroidTwinkleLoop(
                    connected = isConn,
                    twinkleEnabled = twinkleEnabledRef[0],
                    animatorsEnabled = animAllowed,
                    windowFocused = windowFocusedRef[0],
                )
                val needsFrame = isAuto ||
                    cameraMoving ||
                    revealing ||
                    previewAnimating ||
                    highlightAnimating ||
                    activePulse ||
                    twinkleLoopActive
                if (!needsFrame) {
                    lastNanos = 0L
                    wakeChannel.receive()
                    continue
                }

                // Pace idle twinkle (120ms normal / 240ms Battery Saver) and TV auto-rotation
                // using a wakeable wait so touch/zoom events respond immediately with zero delay stall.
                if (!cameraMoving && !revealing && !previewAnimating && !highlightAnimating) {
                    val sleepMs = if (isAuto) {
                        32L
                    } else if (twinkleLoopActive) {
                        val nowMs = SystemClock.elapsedRealtime()
                        if (nowMs - powerSaveCache[0] >= 10_000L || powerSaveCache[0] == 0L) {
                            powerSaveCache[0] = nowMs
                            powerSaveCache[1] = if (powerManager?.isPowerSaveMode == true) 1L else 0L
                        }
                        androidTwinkleDelayMs(powerSaveCache[1] != 0L)
                    } else {
                        0L
                    }
                    if (sleepMs > 0L) {
                        while (wakeChannel.tryReceive().isSuccess) {
                            // Drain stale wake tokens before sleeping
                        }
                        withTimeoutOrNull(sleepMs) { wakeChannel.receive() }
                    }
                }

                withFrameNanos { frameNanos ->
                    val dt = if (lastNanos == 0L) {
                        0.016f
                    } else {
                        ((frameNanos - lastNanos) / 1_000_000_000f).coerceIn(0.001f, 0.06f)
                    }
                    lastNanos = frameNanos

                    // 1. Slow auto-rotation for Android TV
                    if (autoRotateRef[0] && !physics.dragging && !physics.pinching) {
                        physics.targetPhi += AUTO_ROTATE_SPEED * dt
                        renderedPhiState.floatValue = physics.targetPhi
                        renderedThetaState.floatValue = physics.targetTheta
                    } else {
                        // 2. Inertia coasting after drag release (matches Desktop friction = 3.2)
                        if (!physics.dragging && !physics.pinching && (abs(physics.velPhi) > 0.002f || abs(physics.velTheta) > 0.002f)) {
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
                        if (!animatorsEnabledRef[0]) {
                            renderedPhiState.floatValue = physics.targetPhi
                            renderedThetaState.floatValue = physics.targetTheta
                        } else if (abs(dPhi) > 0.0004f || abs(dTheta) > 0.0004f) {
                            val blend = 1f - exp(-dt * CAMERA_LERP_SPEED)
                            renderedPhiState.floatValue += dPhi * blend
                            renderedThetaState.floatValue += dTheta * blend
                        } else {
                            renderedPhiState.floatValue = physics.targetPhi
                            renderedThetaState.floatValue = physics.targetTheta
                        }
                    }

                    // 3b. Smooth exponential LERP towards target zoom scale
                    val dScale = physics.targetScale - renderedScaleState.floatValue
                    if (!animatorsEnabledRef[0] || abs(dScale) <= 0.0005f) {
                        renderedScaleState.floatValue = physics.targetScale
                    } else {
                        val blend = 1f - exp(-dt * SCALE_LERP_SPEED)
                        renderedScaleState.floatValue += dScale * blend
                    }

                    // 3c. Smooth power-button preview intensity (Desktop `3cac574`)
                    val pTarget = if (powerPreviewRef[0] && windowFocusedRef[0]) 1f else 0f
                    val dPrev = pTarget - previewProgressState.floatValue
                    if (!animatorsEnabledRef[0] || abs(dPrev) <= 0.003f) {
                        previewProgressState.floatValue = pTarget
                    } else {
                        val rate = if (pTarget > previewProgressState.floatValue) 9.0f else 6.5f
                        previewProgressState.floatValue += dPrev * (1f - exp(-dt * rate))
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
                        displayedHighlightIdRef[0] = null
                    }

                    // 5. Gentle dash motion along active tunnels while animating or highlighting
                    if (connectedRef[0] && hasRoutesRef[0] && (cameraMoving || revealing || activePulse || highlightAnimating)) {
                        dashPhaseState.floatValue = (dashPhaseState.floatValue + dt * 16f) % 20f
                        if (highlightedRouteIdRef[0] != null) {
                            highlightTickState.floatValue = ((System.nanoTime() - highlightSinceNanosRef[0]) / 1_000_000_000f)
                                .coerceIn(0f, HIGHLIGHT_DASH_DURATION_SECS)
                        }
                    }

                    // 6. Slow living-city twinkle clock (elapsed seconds)
                    if (shouldRunAndroidTwinkleLoop(
                            connected = connectedRef[0],
                            twinkleEnabled = twinkleEnabledRef[0],
                            animatorsEnabled = animatorsEnabledRef[0],
                            windowFocused = windowFocusedRef[0],
                        )
                    ) {
                        twinkleTimeState.floatValue += dt
                    }
                }
            }
        }
    }

    val gestureMod = if (interactive) {
        val lastTapNanosRef = remember { longArrayOf(0L) }
        val lastTapXRef = remember { floatArrayOf(0f) }
        val lastTapYRef = remember { floatArrayOf(0f) }
        Modifier.pointerInput(density) {
            val tapSlop = viewConfiguration.touchSlop
            val doubleTapTimeoutNanos = 300_000_000L
            awaitEachGesture {
                val down = awaitFirstDown(requireUnconsumed = false)
                val downPos = down.position
                val downTimeNanos = System.nanoTime()
                var totalMoved = 0f
                var sawMultiTouch = false
                var startedDrag = false
                physics.velPhi = 0f
                physics.velTheta = 0f
                physics.targetPhi = renderedPhiState.floatValue
                physics.targetTheta = renderedThetaState.floatValue
                physics.lastDragNanos = downTimeNanos

                while (true) {
                    val event = awaitPointerEvent()
                    val pressedCount = event.changes.count { it.pressed }
                    if (pressedCount == 0) {
                        break
                    }
                    if (pressedCount >= 2) {
                        sawMultiTouch = true
                        physics.pinching = true
                        physics.dragging = false
                        physics.userTouched = true
                        physics.velPhi = 0f
                        physics.velTheta = 0f
                        var changed = false
                        val zoom = event.calculateZoom()
                        if (zoom.isFinite() && abs(zoom - 1f) > 1e-4f) {
                            val nextScale = applyPinchZoomScale(physics.targetScale, zoom)
                            physics.targetScale = nextScale
                            renderedScaleState.floatValue = nextScale
                            changed = true
                        }
                        val pan = event.calculatePan()
                        if (pan.x.isFinite() && pan.y.isFinite() && hypot(pan.x, pan.y) > 0.1f) {
                            val zoomFactor = renderedScaleState.floatValue.coerceAtLeast(MIN_GLOBE_SCALE)
                            val sens = 0.0064f / zoomFactor
                            val nextPhi = physics.targetPhi + (pan.x / density) * sens
                            val nextTheta = (physics.targetTheta + (pan.y / density) * sens)
                                .coerceIn(-MAX_THETA, MAX_THETA)
                            physics.targetPhi = nextPhi
                            physics.targetTheta = nextTheta
                            renderedPhiState.floatValue = nextPhi
                            renderedThetaState.floatValue = nextTheta
                            changed = true
                        }
                        if (changed) {
                            wakeChannel.trySend(Unit)
                        }
                        event.changes.forEach { it.consume() }
                    } else if (!sawMultiTouch) {
                        val pan = event.calculatePan()
                        val stepDist = hypot(pan.x, pan.y)
                        totalMoved += stepDist
                        if (!startedDrag && totalMoved > tapSlop) {
                            startedDrag = true
                            physics.dragging = true
                            physics.userTouched = true
                            physics.lastDragNanos = System.nanoTime()
                            wakeChannel.trySend(Unit)
                        }
                        if (startedDrag && stepDist > 0.1f) {
                            val now = System.nanoTime()
                            val dt = ((now - physics.lastDragNanos) / 1_000_000_000f).coerceIn(0.008f, 0.05f)
                            val zoomFactor = renderedScaleState.floatValue.coerceAtLeast(MIN_GLOBE_SCALE)
                            val sens = 0.0064f / zoomFactor
                            val maxVel = 8.0f / zoomFactor
                            val dPhi = (pan.x / density) * sens
                            val dTheta = (pan.y / density) * sens
                            val nextPhi = physics.targetPhi + dPhi
                            val nextTheta = (physics.targetTheta + dTheta).coerceIn(-MAX_THETA, MAX_THETA)
                            physics.targetPhi = nextPhi
                            physics.targetTheta = nextTheta
                            renderedPhiState.floatValue = nextPhi
                            renderedThetaState.floatValue = nextTheta

                            val instVp = (dPhi / dt).coerceIn(-maxVel, maxVel)
                            val instVt = (dTheta / dt).coerceIn(-maxVel, maxVel)
                            physics.velPhi = physics.velPhi * 0.55f + instVp * 0.45f
                            physics.velTheta = physics.velTheta * 0.55f + instVt * 0.45f
                            physics.lastDragNanos = now
                            wakeChannel.trySend(Unit)
                            event.changes.forEach { it.consume() }
                        }
                    } else {
                        // One finger remaining after pinch: absorb cleanly with no sudden fling jump
                        physics.pinching = false
                        physics.velPhi = 0f
                        physics.velTheta = 0f
                    }
                }

                physics.dragging = false
                physics.pinching = false
                if (sawMultiTouch) {
                    physics.velPhi = 0f
                    physics.velTheta = 0f
                } else if (startedDrag) {
                    if (System.nanoTime() - physics.lastDragNanos > 85_000_000L) {
                        physics.velPhi = 0f
                        physics.velTheta = 0f
                    }
                    wakeChannel.trySend(Unit)
                } else if (totalMoved <= tapSlop) {
                    val now = System.nanoTime()
                    val dtTap = now - lastTapNanosRef[0]
                    val distPrev = hypot(downPos.x - lastTapXRef[0], downPos.y - lastTapYRef[0])
                    if (dtTap in 1L..doubleTapTimeoutNanos && distPrev < 48f * density) {
                        // Double-tap cycles smoothly through zoom stops up to MAX_GLOBE_SCALE
                        physics.targetScale = nextDoubleTapZoomScale(physics.targetScale)
                        lastTapNanosRef[0] = 0L
                        wakeChannel.trySend(Unit)
                    } else {
                        lastTapNanosRef[0] = now
                        lastTapXRef[0] = downPos.x
                        lastTapYRef[0] = downPos.y
                    }
                }
            }
        }.pointerInput("globeScroll") {
            awaitPointerEventScope {
                while (true) {
                    val event = awaitPointerEvent()
                    if (event.type == PointerEventType.Scroll) {
                        var deltaY = 0f
                        for (change in event.changes) {
                            deltaY += change.scrollDelta.y
                        }
                        if (deltaY.isFinite() && abs(deltaY) >= 1e-4f) {
                            physics.velPhi = 0f
                            physics.velTheta = 0f
                            physics.userTouched = true
                            physics.targetScale = computeScrollZoomScale(physics.targetScale, deltaY)
                            wakeChannel.trySend(Unit)
                            event.changes.forEach { it.consume() }
                        }
                    }
                }
            }
        }
    } else {
        Modifier
    }

    val surfaceColor = remember(c.globeSurface, c.isDark) {
        if (c.isDark) mixColor(c.globeSurface, 0.92f, Color.Black) else c.globeSurface
    }
    val rimColor = remember(connected, c.primary, c.foreground) {
        if (connected) c.primary.copy(alpha = 0.24f) else c.foreground.copy(alpha = 0.16f)
    }
    val glowInner = remember(c.primary) {
        c.primary.copy(alpha = 0.16f)
    }
    val glowMid = remember(c.primary) {
        c.primary.copy(alpha = 0.07f)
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

    Box(
        modifier = modifier
            .clipToBounds()
            .then(gestureMod),
    ) {
        // Static sphere backdrop isolated in its own RenderNode: never re-recorded while rotating or twinkling.
        Spacer(
            modifier = Modifier
                .fillMaxSize()
                .graphicsLayer {}
                .drawWithCache {
                    val w = size.width
                    val h = size.height
                    val reservedEndPx = reservedEndDp.toPx()
                    val reservedTopPx = reservedTopDp.toPx()
                    val reservedBottomPx = reservedBottomDp.toPx()
                    val rimStrokePx = 1.1f * this.density
                    sphereFillPaint.color = surfaceColor.toArgb()
                    sphereRimPaint.strokeWidth = rimStrokePx

                    val glowBitmap = glowHolder.getOrRender(
                        glowInnerArgb = glowInner.toArgb(),
                        glowMidArgb = glowMid.toArgb(),
                    )
                    val rimActiveArgb = rimColor.toArgb()
                    val rimInactiveArgb = c.foreground.copy(alpha = 0.16f).toArgb()

                    onDrawBehind {
                        if (w <= 4f || h <= 4f) return@onDrawBehind

                        val scale = renderedScaleState.floatValue
                        val preview = previewProgressState.floatValue
                        val age = revealAgeState.floatValue
                        val layout = computeGlobeLayout(
                            w = w,
                            h = h,
                            density = this.density,
                            reservedEndPx = reservedEndPx,
                            reservedTopPx = reservedTopPx,
                            reservedBottomPx = reservedBottomPx,
                            scale = scale,
                        )
                        val radius = layout.radius
                        val cx = layout.cx
                        val cy = layout.cy
                        val power = (age / REVEAL_SECONDS).coerceIn(0f, 1f)
                        val intensity = easeOutCubic(power)
                        val isConnectedNow = connectedRef[0]
                        val (_, glowIntensity) = effectiveGlobeIntensity(intensity, preview, isConnectedNow)

                        drawIntoCanvas { canvas ->
                            val nc = canvas.nativeCanvas

                            // 0. Normalized radial glow Bitmap scaled dynamically with zero allocations
                            if (glowBitmap != null && !glowBitmap.isRecycled && glowIntensity > 0.005f) {
                                val margin = minOf(
                                    (cx - radius).coerceAtLeast(0f),
                                    (cy - radius).coerceAtLeast(0f),
                                    (w - (cx + radius)).coerceAtLeast(0f),
                                    (h - (cy + radius)).coerceAtLeast(0f),
                                )
                                val glowScale = (margin / (154f * this.density)).coerceIn(0f, 1f)
                                if (glowScale > 0.01f) {
                                    val glowRadius = radius + (radius * 0.46f) * glowScale
                                    glowRect.set(cx - glowRadius, cy - glowRadius, cx + glowRadius, cy + glowRadius)
                                    glowPaint.alpha = (glowIntensity * 255f).toInt().coerceIn(0, 255)
                                    nc.drawBitmap(glowBitmap, null, glowRect, glowPaint)
                                }
                            }

                            // 1. Direct crisp vector sphere + rim (razor sharp at 4.5x zoom, 0 Bitmap churn).
                            //    When all 4 viewport corners lie inside the sphere, fill via fast rect and skip off-screen rim.
                            val farX = maxOf(cx, w - cx)
                            val farY = maxOf(cy, h - cy)
                            val innerR = radius - 2f
                            if (innerR > 0f && farX * farX + farY * farY < innerR * innerR) {
                                nc.drawRect(0f, 0f, w, h, sphereFillPaint)
                            } else {
                                nc.drawCircle(cx, cy, radius, sphereFillPaint)
                                sphereRimPaint.color = if (isConnectedNow || preview > 0.15f) rimActiveArgb else rimInactiveArgb
                                nc.drawCircle(cx, cy, radius, sphereRimPaint)
                            }
                        }
                    }
                },
        )

        // Rotating foreground layer isolated in its own RenderNode.
        Spacer(
            modifier = Modifier
                .fillMaxSize()
                .graphicsLayer {}
                .drawWithCache {
                    val w = size.width
                    val h = size.height
                    val reservedEndPx = reservedEndDp.toPx()
                    val reservedTopPx = reservedTopDp.toPx()
                    val reservedBottomPx = reservedBottomDp.toPx()
                    val baseArcStrokePx = 1.9f * this.density
                    val activeArcStrokePx = 2.8f * this.density
                    val baseDashStrokePx = 2.4f * this.density
                    val activeDashStrokePx = 3.2f * this.density
                    leaderPaint.strokeWidth = 1.0f * this.density
                    labelPaint.textSize = (if (!interactive) 12.5f else 11.5f) * this.density

                    val originBaseColor = c.mutedForeground
                    val labelTextColor = c.foreground

                    onDrawBehind {
                        if (w <= 4f || h <= 4f) return@onDrawBehind

                        val phi = renderedPhiState.floatValue
                        val theta = renderedThetaState.floatValue
                        val scale = renderedScaleState.floatValue
                        val preview = previewProgressState.floatValue
                        val age = revealAgeState.floatValue
                        val routeAge = routeRevealState.floatValue
                        val dashPhase = dashPhaseState.floatValue
                        val _highlightTick = highlightTickState.floatValue

                        val layout = computeGlobeLayout(
                            w = w,
                            h = h,
                            density = this.density,
                            reservedEndPx = reservedEndPx,
                            reservedTopPx = reservedTopPx,
                            reservedBottomPx = reservedBottomPx,
                            scale = scale,
                        )
                        val radius = layout.radius
                        val cx = layout.cx
                        val cy = layout.cy
                        val dotDiameter = (radius * 0.023f).coerceIn(1.5f * this.density, 6.0f * this.density)

                        val power = (age / REVEAL_SECONDS).coerceIn(0f, 1f)
                        val intensity = easeOutCubic(power)
                        val isConnectedNow = connectedRef[0]
                        val (dotIntensity, _) = effectiveGlobeIntensity(intensity, preview, isConnectedNow)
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

                            // 2. Cached 2D projection + single batched drawVertices quad mesh on API 28+
                            //    (with drawPoints fallback on API 24-27).
                            val pts = points
                            if (pts.isNotEmpty()) {
                                val twinkleAllowed = twinkleEnabledRef[0] && animatorsEnabledRef[0] && dotLayers != null
                                val twinkleStrength = if (twinkleAllowed) dotIntensity else 0f
                                val useTwinkle = twinkleStrength > 0.001f
                                dotsCache.updateIfNeeded(
                                    phi = phi,
                                    theta = theta,
                                    radius = radius,
                                    cx = cx,
                                    cy = cy,
                                    sp = sp,
                                    cp = cp,
                                    st = st,
                                    ct = ct,
                                    spst = spst,
                                    cpst = cpst,
                                    spct = spct,
                                    cpct = cpct,
                                    points = pts,
                                    layers = dotLayers,
                                    useTwinkle = useTwinkle,
                                    w = w,
                                    h = h,
                                    density = this.density,
                                )

                                val blendedDotArgb = mixColor(activeDotColor, dotIntensity, inactiveDotColor).toArgb()
                                val meshPaint = dotVerticesPaint
                                if (meshPaint != null) {
                                    val dotHalf = dotDiameter * DOT_QUAD_HALF_RATIO
                                    dotMesh.reset()
                                    if (!useTwinkle) {
                                        if (dotsCache.staticCount > 0) {
                                            dotMesh.addDotsFromPairs(dotsCache.staticCoords, dotsCache.staticCount, dotHalf, blendedDotArgb)
                                        }
                                        if (dotsCache.staticEdgeCount > 0) {
                                            val baseA = (blendedDotArgb ushr 24) and 0xFF
                                            val edgeA = (baseA * 0.45f).toInt().coerceIn(8, 255)
                                            val edgeArgb = (edgeA shl 24) or (blendedDotArgb and 0x00FFFFFF)
                                            dotMesh.addDotsFromPairs(dotsCache.staticEdgeCoords, dotsCache.staticEdgeCount, dotHalf, edgeArgb)
                                        }
                                    } else {
                                        val baseArgb = quietBaseDotArgb(blendedDotArgb, c.isDark, twinkleStrength)
                                        if (dotsCache.staticCount > 0) {
                                            dotMesh.addDotsFromPairs(dotsCache.staticCoords, dotsCache.staticCount, dotHalf, baseArgb)
                                        }
                                        if (dotsCache.staticEdgeCount > 0) {
                                            val baseA = (baseArgb ushr 24) and 0xFF
                                            val edgeA = (baseA * 0.45f).toInt().coerceIn(8, 255)
                                            val edgeArgb = (edgeA shl 24) or (baseArgb and 0x00FFFFFF)
                                            dotMesh.addDotsFromPairs(dotsCache.staticEdgeCoords, dotsCache.staticEdgeCount, dotHalf, edgeArgb)
                                        }

                                        val tCount = dotsCache.twinkleCount
                                        if (tCount > 0) {
                                            val tNow = twinkleTimeState.floatValue
                                            val tX = dotsCache.twinkleX
                                            val tY = dotsCache.twinkleY
                                            val tPhase = dotsCache.twinklePhase
                                            val tSpeed = dotsCache.twinkleSpeed
                                            val tSpark = dotsCache.twinkleSpark
                                            val c1 = twinkleBucketArgb(blendedDotArgb, c.isDark, twinkleStrength, 1)
                                            val c2 = twinkleBucketArgb(blendedDotArgb, c.isDark, twinkleStrength, 2)
                                            val c3 = twinkleBucketArgb(blendedDotArgb, c.isDark, twinkleStrength, 3)
                                            val haloArgb = twinkleHaloArgb(blendedDotArgb, c.isDark, twinkleStrength)
                                            val h2 = dotHalf * 1.12f
                                            val h3 = dotHalf * 1.22f
                                            val haloHalf = dotDiameter * 1.95f * DOT_QUAD_HALF_RATIO

                                            for (i in 0 until tCount) {
                                                val wave = 0.5f + 0.5f * sin(tNow * tSpeed[i] + tPhase[i])
                                                val tx = tX[i]
                                                val ty = tY[i]
                                                when (twinkleBucketIndex(wave, tSpark[i], twinkleStrength)) {
                                                    0 -> dotMesh.addDot(tx, ty, dotHalf, baseArgb)
                                                    1 -> dotMesh.addDot(tx, ty, dotHalf, c1)
                                                    2 -> dotMesh.addDot(tx, ty, h2, c2)
                                                    else -> {
                                                        dotMesh.addDot(tx, ty, haloHalf, haloArgb)
                                                        dotMesh.addDot(tx, ty, h3, c3)
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    dotMesh.draw(nc, meshPaint)
                                } else if (!useTwinkle) {
                                    if (dotsCache.staticCount > 0) {
                                        dotPaint.strokeWidth = dotDiameter
                                        dotPaint.color = blendedDotArgb
                                        nc.drawPoints(dotsCache.staticCoords, 0, dotsCache.staticCount, dotPaint)
                                    }
                                    if (dotsCache.staticEdgeCount > 0) {
                                        edgeDotPaint.strokeWidth = dotDiameter
                                        val baseA = (blendedDotArgb ushr 24) and 0xFF
                                        val edgeA = (baseA * 0.45f).toInt().coerceIn(8, 255)
                                        edgeDotPaint.color = (edgeA shl 24) or (blendedDotArgb and 0x00FFFFFF)
                                        nc.drawPoints(dotsCache.staticEdgeCoords, 0, dotsCache.staticEdgeCount, edgeDotPaint)
                                    }
                                } else {
                                    val baseArgb = quietBaseDotArgb(blendedDotArgb, c.isDark, twinkleStrength)
                                    dotPaint.strokeWidth = dotDiameter
                                    dotPaint.color = baseArgb
                                    if (dotsCache.staticCount > 0) {
                                        nc.drawPoints(dotsCache.staticCoords, 0, dotsCache.staticCount, dotPaint)
                                    }
                                    if (dotsCache.staticEdgeCount > 0) {
                                        edgeDotPaint.strokeWidth = dotDiameter
                                        val baseA = (baseArgb ushr 24) and 0xFF
                                        val edgeA = (baseA * 0.45f).toInt().coerceIn(8, 255)
                                        edgeDotPaint.color = (edgeA shl 24) or (baseArgb and 0x00FFFFFF)
                                        nc.drawPoints(dotsCache.staticEdgeCoords, 0, dotsCache.staticEdgeCount, edgeDotPaint)
                                    }

                                    val tCount = dotsCache.twinkleCount
                                    if (tCount > 0) {
                                        val tNow = twinkleTimeState.floatValue
                                        val tX = dotsCache.twinkleX
                                        val tY = dotsCache.twinkleY
                                        val tPhase = dotsCache.twinklePhase
                                        val tSpeed = dotsCache.twinkleSpeed
                                        val tSpark = dotsCache.twinkleSpark

                                        var b0 = bucket0CoordsHolder[0]
                                        var b1 = bucket1CoordsHolder[0]
                                        var b2 = bucket2CoordsHolder[0]
                                        var b3 = bucket3CoordsHolder[0]
                                        var n0 = 0
                                        var n1 = 0
                                        var n2 = 0
                                        var n3 = 0

                                        for (i in 0 until tCount) {
                                            val wave = 0.5f + 0.5f * sin(tNow * tSpeed[i] + tPhase[i])
                                            when (twinkleBucketIndex(wave, tSpark[i], twinkleStrength)) {
                                                0 -> {
                                                    if (n0 + 2 > b0.size) {
                                                        b0 = b0.copyOf(b0.size * 2)
                                                        bucket0CoordsHolder[0] = b0
                                                    }
                                                    b0[n0++] = tX[i]
                                                    b0[n0++] = tY[i]
                                                }
                                                1 -> {
                                                    if (n1 + 2 > b1.size) {
                                                        b1 = b1.copyOf(b1.size * 2)
                                                        bucket1CoordsHolder[0] = b1
                                                    }
                                                    b1[n1++] = tX[i]
                                                    b1[n1++] = tY[i]
                                                }
                                                2 -> {
                                                    if (n2 + 2 > b2.size) {
                                                        b2 = b2.copyOf(b2.size * 2)
                                                        bucket2CoordsHolder[0] = b2
                                                    }
                                                    b2[n2++] = tX[i]
                                                    b2[n2++] = tY[i]
                                                }
                                                else -> {
                                                    if (n3 + 2 > b3.size) {
                                                        b3 = b3.copyOf(b3.size * 2)
                                                        bucket3CoordsHolder[0] = b3
                                                    }
                                                    b3[n3++] = tX[i]
                                                    b3[n3++] = tY[i]
                                                }
                                            }
                                        }

                                        if (n0 > 0) {
                                            nc.drawPoints(b0, 0, n0, dotPaint)
                                        }
                                        if (n1 > 0) {
                                            dotPaint.color = twinkleBucketArgb(blendedDotArgb, c.isDark, twinkleStrength, 1)
                                            nc.drawPoints(b1, 0, n1, dotPaint)
                                        }
                                        if (n2 > 0) {
                                            dotPaint.strokeWidth = dotDiameter * 1.12f
                                            dotPaint.color = twinkleBucketArgb(blendedDotArgb, c.isDark, twinkleStrength, 2)
                                            nc.drawPoints(b2, 0, n2, dotPaint)
                                        }
                                        if (n3 > 0) {
                                            haloPaint.strokeWidth = dotDiameter * 1.95f
                                            haloPaint.color = twinkleHaloArgb(blendedDotArgb, c.isDark, twinkleStrength)
                                            nc.drawPoints(b3, 0, n3, haloPaint)

                                            dotPaint.strokeWidth = dotDiameter * 1.22f
                                            dotPaint.color = twinkleBucketArgb(blendedDotArgb, c.isDark, twinkleStrength, 3)
                                            nc.drawPoints(b3, 0, n3, dotPaint)
                                        }
                                        dotPaint.strokeWidth = dotDiameter
                                    }
                                }
                            }

                        // 3. Origin marker (also visible while disconnected / DIRECT mode), plus 3D tunnel arcs & country labels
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

                        endpointPulsePool.clear()
                        if (routeAge > 0.01f && activeGeom.routes.isNotEmpty()) {
                            val activeHighlightId = displayedHighlightIdRef[0]
                            val hasHighlight = activeHighlightId != null &&
                                activeGeom.routes.any { it.id == activeHighlightId }
                            val activeAge = if (!animatorsEnabledRef[0]) {
                                HIGHLIGHT_DASH_DURATION_SECS
                            } else if (isConnectedNow) {
                                ((System.nanoTime() - highlightSinceNanosRef[0]) / 1_000_000_000f)
                                    .coerceIn(0f, HIGHLIGHT_DASH_DURATION_SECS)
                            } else {
                                disconnectActiveAgeRef[0]
                            }
                            val retracting = !isConnectedNow
                            var endpointCount = 0
                            val labelDestAlpha = if (isConnectedNow) {
                                markersAlpha
                            } else {
                                val startAge = retractStartAgeRef[0].coerceAtLeast(0.01f)
                                val startMarkers = easeOutCubic((startAge / 0.35f).coerceIn(0f, 1f))
                                val retract = (1f - (routeAge / startAge).coerceIn(0f, 1f)).coerceIn(0f, 1f)
                                startMarkers * (1f - easeOutCubic((retract / 0.30f).coerceIn(0f, 1f)))
                            }

                            for (route in activeGeom.routes) {
                                val isHighlighted = hasHighlight && route.id == activeHighlightId
                                val dimMultiplier = if (hasHighlight && !isHighlighted) 0.35f else 1.0f

                                val drawProgress: Float
                                val baseArcAlpha: Float
                                val dashFade: Float
                                val destAlpha: Float
                                val hopBase: Float

                                if (isConnectedNow) {
                                    val tDraw = ((routeAge - 0.30f) / 1.45f).coerceIn(0f, 1f)
                                    drawProgress = if (isHighlighted) {
                                        easeOutCubic(minOf(activeAge, tDraw))
                                    } else {
                                        easeOutCubic(tDraw)
                                    }
                                    baseArcAlpha = if (isHighlighted) {
                                        0.20f + 0.75f * drawProgress
                                    } else if (tDraw < 0.2f) {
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
                                    val startDraw = if (isHighlighted) {
                                        easeOutCubic(minOf(activeAge, startT))
                                    } else {
                                        easeOutCubic(startT)
                                    }
                                    val startAlpha = if (isHighlighted) {
                                        0.20f + 0.75f * startDraw
                                    } else if (startT < 0.2f) {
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

                                val dashShift = if (isHighlighted) {
                                    ((activeAge / 1.6f) % 1f) * 4f
                                } else {
                                    dashPhase * 0.25f
                                }

                                val routeArgb = routeColorsArgb[Math.floorMod(route.colorIndex, routeColorsArgb.size)]
                                val rgb = routeArgb and 0x00FFFFFF

                                arcPaint.strokeWidth = if (isHighlighted) activeArcStrokePx else baseArcStrokePx
                                dashPaint.strokeWidth = if (isHighlighted) activeDashStrokePx else baseDashStrokePx
                                val arcAlphaByte = (baseArcAlpha * hopBase * dimMultiplier * 255f).toInt().coerceIn(0, 255)
                                arcPaint.color = (arcAlphaByte shl 24) or rgb
                                val dashAlphaByte = (dashFade * hopBase * dimMultiplier * 245f).toInt().coerceIn(0, 255)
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
                                                val cycle = ((i.toFloat() - dashShift) % 4f + 4f) % 4f
                                                val threshold = if (isHighlighted) 2.2f else 1.85f
                                                if (cycle < threshold && dashOut + 4 <= dashLinesBuf.size) {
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
                                    val hopAlphaByte = (0.88f * hopAlpha * dimMultiplier * 255f).toInt().coerceIn(0, 255)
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
                                        val coreR = (if (isHighlighted) 5.0f else 3.8f) * this.density
                                        val haloAlpha = (0.26f * destAlpha * dimMultiplier * 255f).toInt().coerceIn(0, 255)
                                        markerPaint.color = (haloAlpha shl 24) or rgb
                                        nc.drawCircle(ex, ey, coreR + 4.2f * this.density, markerPaint)

                                        val coreAlpha = (destAlpha * dimMultiplier * 255f).toInt().coerceIn(0, 255)
                                        markerPaint.color = (coreAlpha shl 24) or rgb
                                        nc.drawCircle(ex, ey, coreR, markerPaint)

                                        if (isConnectedNow && destAlpha > 0.35f) {
                                            endpointPulsePool.addOrMerge(
                                                x = ex,
                                                y = ey,
                                                coreR = coreR,
                                                rgb = rgb,
                                                alphaMul = destAlpha * dimMultiplier,
                                                active = isHighlighted,
                                            )
                                        }

                                        // Group endpoints sharing the same coordinates
                                        var merged = false
                                        for (epIdx in 0 until endpointCount) {
                                            val ep = endpointsPool[epIdx]
                                            if (abs(ep.x - ex) < 2f && abs(ep.y - ey) < 2f) {
                                                ep.count++
                                                if (isHighlighted) ep.colorArgb = routeArgb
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

                            // Country destination labels clipped to unobstructed globe area
                            if (endpointCount > 0 && labelDestAlpha > 0.15f) {
                                drawDestinationLabels(
                                    nc = nc,
                                    w = w,
                                    h = h,
                                    density = this.density,
                                    markersAlpha = labelDestAlpha,
                                    labelTextArgb = labelTextColor.toArgb(),
                                    endpointCount = endpointCount,
                                    endpointsPool = endpointsPool,
                                    placedLabelsPool = placedLabelsPool,
                                    dyOffsetsBuf = dyOffsetsBuf,
                                    candidatesXBuf = candidatesXBuf,
                                    leaderPaint = leaderPaint,
                                    labelPaint = labelPaint,
                                    clipMinX = 0f,
                                    clipMinY = reservedTopPx,
                                    clipMaxX = layout.availableW,
                                    clipMaxY = (h - reservedBottomPx).coerceAtLeast(reservedTopPx + 48f * this.density),
                                )
                            }
                        }
                    }
                }
            },
        )

        // Isolated tunnel endpoint pulse RenderNode: redraws only expanding rings during wave phases
        // without invalidating the static sphere or the 1,200-dot/arc/label foreground layer.
        Spacer(
            modifier = Modifier
                .fillMaxSize()
                .graphicsLayer {}
                .drawWithCache {
                    val baseStrokePx = 1.2f * this.density
                    val activeStrokePx = 1.5f * this.density
                    val baseExpandPx = 8.5f * this.density
                    val activeExpandPx = 11.5f * this.density
                    val ringPadPx = 0.5f * this.density
                    onDrawBehind {
                        // Read camera/route motion states (never `twinkleTimeState`) so rings
                        // reposition in lockstep with rotation/zoom without mutating state in draw.
                        @Suppress("UNUSED_VARIABLE")
                        val _sync = renderedPhiState.floatValue +
                            renderedThetaState.floatValue +
                            renderedScaleState.floatValue +
                            routeRevealState.floatValue +
                            highlightTickState.floatValue
                        val k = endpointPulseProgressState.floatValue
                        val count = endpointPulsePool.count
                        if (k < 0f || count == 0) return@onDrawBehind
                        drawIntoCanvas { canvas ->
                            val nc = canvas.nativeCanvas
                            for (i in 0 until count) {
                                val ep = endpointPulsePool.get(i)
                                val baseAlpha = if (ep.active) 0.85f else 0.62f
                                val alpha = (baseAlpha * (1f - k) * ep.alphaMul).coerceIn(0f, 1f)
                                if (alpha <= 0.01f) continue
                                val alphaByte = (alpha * 255f).toInt().coerceIn(0, 255)
                                endpointPulsePaint.color = (alphaByte shl 24) or ep.rgb
                                endpointPulsePaint.strokeWidth = if (ep.active) activeStrokePx else baseStrokePx
                                val expand = if (ep.active) activeExpandPx else baseExpandPx
                                val ringR = ep.coreR + ringPadPx + expand * k
                                nc.drawCircle(ep.x, ep.y, ringR, endpointPulsePaint)
                            }
                        }
                    }
                },
        )
    }
}
