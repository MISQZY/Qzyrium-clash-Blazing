package com.qzyrium.vpn.ui.components

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas as AndroidCanvas
import android.graphics.Paint
import android.graphics.RadialGradient
import android.graphics.Shader
import androidx.compose.ui.graphics.Color
import com.qzyrium.vpn.data.GlobeLocations
import com.qzyrium.vpn.data.GlobePoint
import com.qzyrium.vpn.ui.theme.baseGlobeRouteColors
import java.util.Locale
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.asin
import kotlin.math.atan2
import kotlin.math.ceil
import kotlin.math.cos
import kotlin.math.floor
import kotlin.math.max
import kotlin.math.sin
import kotlin.math.sqrt

internal object GlobeLandCache {
    @Volatile
    private var cached: FloatArray? = null

    @Volatile
    private var cachedLayers: GlobeDotLayers? = null

    @Volatile
    private var cachedLayersSource: FloatArray? = null

    fun peek(): FloatArray? = cached

    fun peekDotLayers(): GlobeDotLayers? = cachedLayers

    fun getOrBuildDotLayers(points: FloatArray): GlobeDotLayers {
        val existing = cachedLayers
        if (existing != null && cachedLayersSource === points) {
            return existing
        }
        synchronized(this) {
            val recheck = cachedLayers
            if (recheck != null && cachedLayersSource === points) {
                return recheck
            }
            val built = buildGlobeDotLayers(points)
            cachedLayersSource = points
            cachedLayers = built
            return built
        }
    }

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

internal const val DEFAULT_PHI = -1.95f
internal const val DEFAULT_THETA = 0.55f
internal const val INERTIA_FRICTION = 3.2f
internal const val CAMERA_LERP_SPEED = 22.0f
internal const val MAX_THETA = 1.45f
internal const val AUTO_ROTATE_SPEED = 0.11f // ~57s per full revolution on Android TV
internal const val REVEAL_SECONDS = 2.2f
internal const val ARC_SEGS = 24
internal const val TWINKLE_IDLE_DELAY_MS = 120L
internal const val TWINKLE_POWER_SAVER_DELAY_MS = 240L

internal class GlobeDotLayers(
    val staticPos: FloatArray,
    val twinklePos: FloatArray,
    val twinklePhase: FloatArray,
    val twinkleSpeed: FloatArray,
    val twinkleIsSpark: BooleanArray,
)

private fun hashU32(seed: Int): Int {
    var x = seed
    x = (x xor 61) xor (x ushr 16)
    x += x shl 3
    x = x xor (x ushr 4)
    x *= 0x27d4eb2d
    return x xor (x ushr 15)
}

private fun hashUnit(seed: Int): Float =
    (hashU32(seed).toLong() and 0xFFFFFFFFL).toFloat() / 4294967295.0f

/**
 * Deterministically splits [points] into static continent dots and living-city twinkling dots
 * matching Desktop `crates/qzyrium-gpui/src/components/globe/geometry.rs`.
 */
internal fun buildGlobeDotLayers(points: FloatArray): GlobeDotLayers {
    val staticCap = (points.size * 4) / 5 + 3
    val staticTmp = FloatArray(staticCap)
    var staticLen = 0

    val totalDots = points.size / 3
    val twinklePosTmp = FloatArray(points.size)
    val phaseTmp = FloatArray(totalDots)
    val speedTmp = FloatArray(totalDots)
    val sparkTmp = BooleanArray(totalDots)
    var twinkleCount = 0

    val twoPi = (2.0 * PI).toFloat()
    var idx = 0
    var pointIdx = 0
    while (idx + 2 < points.size) {
        val x = points[idx]
        val y = points[idx + 1]
        val z = points[idx + 2]
        idx += 3

        val isPolar = y <= -0.78f || y >= 0.88f
        val seed = hashU32((pointIdx * 0x9e3779b9.toInt()) xor 0x517cc1b7)
        pointIdx++

        if (!isPolar) {
            val cluster = 0.5f + 0.5f * (
                sin(x * 5.3f + z * 3.7f) * cos(y * 6.1f - x * 2.9f) +
                    0.4f * sin(z * 9.7f - y * 4.3f)
                ).coerceIn(-1f, 1f)
            if (hashUnit(seed) < (0.12f + 0.16f * cluster)) {
                val isSpark = hashUnit(seed xor 0x27d4eb2d) < 0.18f
                val phase = hashUnit(seed xor 0x9e3779b9.toInt()) * twoPi
                val speed = if (isSpark) {
                    0.22f + hashUnit(seed xor 0xc2b2ae35.toInt()) * 0.28f
                } else {
                    0.18f + hashUnit(seed xor 0x85ebca6b.toInt()) * 0.24f
                }
                val basePos = twinkleCount * 3
                twinklePosTmp[basePos] = x
                twinklePosTmp[basePos + 1] = y
                twinklePosTmp[basePos + 2] = z
                phaseTmp[twinkleCount] = phase
                speedTmp[twinkleCount] = speed
                sparkTmp[twinkleCount] = isSpark
                twinkleCount++
                continue
            }
        }

        if (staticLen + 3 > staticTmp.size) {
            // Unlikely fallback if distribution deviates slightly.
            val expanded = staticPosAppend(staticTmp, staticLen, x, y, z)
            return buildGlobeDotLayersFallback(points)
        }
        staticTmp[staticLen++] = x
        staticTmp[staticLen++] = y
        staticTmp[staticLen++] = z
    }

    return GlobeDotLayers(
        staticPos = staticTmp.copyOf(staticLen),
        twinklePos = twinklePosTmp.copyOf(twinkleCount * 3),
        twinklePhase = phaseTmp.copyOf(twinkleCount),
        twinkleSpeed = speedTmp.copyOf(twinkleCount),
        twinkleIsSpark = sparkTmp.copyOf(twinkleCount),
    )
}

private fun staticPosAppend(arr: FloatArray, len: Int, x: Float, y: Float, z: Float): FloatArray =
    arr.copyOf(len + 3).also {
        it[len] = x
        it[len + 1] = y
        it[len + 2] = z
    }

private fun buildGlobeDotLayersFallback(points: FloatArray): GlobeDotLayers {
    val staticList = ArrayList<Float>(points.size)
    val twinkleList = ArrayList<Float>(points.size / 3)
    val phaseList = ArrayList<Float>(points.size / 9)
    val speedList = ArrayList<Float>(points.size / 9)
    val sparkList = ArrayList<Boolean>(points.size / 9)
    val twoPi = (2.0 * PI).toFloat()
    var idx = 0
    var pointIdx = 0
    while (idx + 2 < points.size) {
        val x = points[idx]
        val y = points[idx + 1]
        val z = points[idx + 2]
        idx += 3
        val isPolar = y <= -0.78f || y >= 0.88f
        val seed = hashU32((pointIdx * 0x9e3779b9.toInt()) xor 0x517cc1b7)
        pointIdx++
        if (!isPolar) {
            val cluster = 0.5f + 0.5f * (
                sin(x * 5.3f + z * 3.7f) * cos(y * 6.1f - x * 2.9f) +
                    0.4f * sin(z * 9.7f - y * 4.3f)
                ).coerceIn(-1f, 1f)
            if (hashUnit(seed) < (0.12f + 0.16f * cluster)) {
                val isSpark = hashUnit(seed xor 0x27d4eb2d) < 0.18f
                twinkleList.add(x)
                twinkleList.add(y)
                twinkleList.add(z)
                phaseList.add(hashUnit(seed xor 0x9e3779b9.toInt()) * twoPi)
                speedList.add(
                    if (isSpark) {
                        0.22f + hashUnit(seed xor 0xc2b2ae35.toInt()) * 0.28f
                    } else {
                        0.18f + hashUnit(seed xor 0x85ebca6b.toInt()) * 0.24f
                    },
                )
                sparkList.add(isSpark)
                continue
            }
        }
        staticList.add(x)
        staticList.add(y)
        staticList.add(z)
    }
    return GlobeDotLayers(
        staticPos = FloatArray(staticList.size) { staticList[it] },
        twinklePos = FloatArray(twinkleList.size) { twinkleList[it] },
        twinklePhase = FloatArray(phaseList.size) { phaseList[it] },
        twinkleSpeed = FloatArray(speedList.size) { speedList[it] },
        twinkleIsSpark = BooleanArray(sparkList.size) { sparkList[it] },
    )
}

internal fun androidTwinkleDelayMs(powerSaveMode: Boolean): Long =
    if (powerSaveMode) TWINKLE_POWER_SAVER_DELAY_MS else TWINKLE_IDLE_DELAY_MS

internal fun shouldRunAndroidTwinkleLoop(
    connected: Boolean,
    twinkleEnabled: Boolean,
    animatorsEnabled: Boolean,
    windowFocused: Boolean,
): Boolean = connected && twinkleEnabled && animatorsEnabled && windowFocused

private fun scaleChannel(ch: Int, target: Int, t: Float): Int =
    (ch + ((target - ch) * t)).toInt().coerceIn(0, 255)

private fun packArgb(a: Int, r: Int, g: Int, b: Int): Int =
    ((a.coerceIn(0, 255)) shl 24) or
        ((r.coerceIn(0, 255)) shl 16) or
        ((g.coerceIn(0, 255)) shl 8) or
        (b.coerceIn(0, 255))

/**
 * Pure ARGB dimming for base continent dots while twinkling is active (matches Desktop `quiet_base_dot_color`).
 * Returns exact [activeArgb] when [strength] <= 0.001f.
 */
internal fun quietBaseDotArgb(activeArgb: Int, isDark: Boolean, strength: Float): Int {
    if (strength <= 0.001f) return activeArgb
    val s = strength.coerceIn(0f, 1f)
    val a = (activeArgb ushr 24) and 0xFF
    val r = (activeArgb ushr 16) and 0xFF
    val g = (activeArgb ushr 8) and 0xFF
    val b = activeArgb and 0xFF
    return if (isDark) {
        val nextA = (a * (1f - 0.26f * s)).toInt().coerceIn(20, 255)
        packArgb(
            nextA,
            scaleChannel(r, 0, 0.14f * s),
            scaleChannel(g, 0, 0.14f * s),
            scaleChannel(b, 0, 0.14f * s),
        )
    } else {
        val nextA = (a * (1f - 0.22f * s)).toInt().coerceIn(26, 255)
        packArgb(
            nextA,
            scaleChannel(r, 255, 0.12f * s),
            scaleChannel(g, 255, 0.12f * s),
            scaleChannel(b, 255, 0.12f * s),
        )
    }
}

/**
 * Classifies a twinkling dot into 4 batched intensity buckets so Android draws all visible
 * twinkling dots in at most 4 tiny `drawPoints` calls with zero allocations.
 */
internal fun twinkleBucketIndex(wave: Float, isSpark: Boolean, strength: Float): Int {
    if (strength <= 0.001f) return 0
    val w = wave.coerceIn(0f, 1f)
    val smooth = w * w * (3f - 2f * w)
    return if (!isSpark) {
        val level = smooth * strength
        when {
            level < 0.34f -> 0
            level < 0.72f -> 1
            else -> 2
        }
    } else {
        val glint = smooth * smooth * strength
        when {
            glint < 0.20f -> 0
            glint < 0.45f -> 1
            glint < 0.72f -> 2
            else -> 3
        }
    }
}

internal fun twinkleBucketArgb(
    baseActiveArgb: Int,
    isDark: Boolean,
    strength: Float,
    bucket: Int,
): Int {
    if (bucket <= 0) return quietBaseDotArgb(baseActiveArgb, isDark, strength)
    val s = strength.coerceIn(0f, 1f)
    val a = (baseActiveArgb ushr 24) and 0xFF
    val r = (baseActiveArgb ushr 16) and 0xFF
    val g = (baseActiveArgb ushr 8) and 0xFF
    val b = baseActiveArgb and 0xFF
    val boost = when (bucket) {
        1 -> 0.28f * s
        2 -> 0.58f * s
        else -> 0.88f * s
    }
    return if (isDark) {
        val targetA = (a + ((255 - a) * boost)).toInt().coerceIn(25, 255)
        packArgb(
            targetA,
            scaleChannel(r, 255, boost * 0.55f),
            scaleChannel(g, 255, boost * 0.55f),
            scaleChannel(b, 255, boost * 0.55f),
        )
    } else {
        val targetA = (a + ((255 - a) * boost)).toInt().coerceIn(30, 255)
        packArgb(
            targetA,
            scaleChannel(r, 0, boost * 0.28f),
            scaleChannel(g, 0, boost * 0.28f),
            scaleChannel(b, 0, boost * 0.28f),
        )
    }
}

internal fun twinkleHaloArgb(baseActiveArgb: Int, isDark: Boolean, strength: Float): Int {
    val s = strength.coerceIn(0f, 1f)
    val r = (baseActiveArgb ushr 16) and 0xFF
    val g = (baseActiveArgb ushr 8) and 0xFF
    val b = baseActiveArgb and 0xFF
    val haloA = ((if (isDark) 54f else 38f) * s).toInt().coerceIn(0, 255)
    return if (isDark) {
        packArgb(haloA, scaleChannel(r, 255, 0.22f), scaleChannel(g, 255, 0.22f), scaleChannel(b, 255, 0.22f))
    } else {
        packArgb(haloA, r, g, b)
    }
}

/**
 * Caches projected 2D coordinates for front-hemisphere dots while camera/viewport are unchanged.
 * Keeps idle twinkle ticks free of 3D rotation matrix math and heap allocations.
 */
internal class ProjectedAndroidDotsCache {
    var staticCoords = FloatArray(3072)
    var staticCount = 0

    var twinkleX = FloatArray(512)
    var twinkleY = FloatArray(512)
    var twinklePhase = FloatArray(512)
    var twinkleSpeed = FloatArray(512)
    var twinkleSpark = BooleanArray(512)
    var twinkleCount = 0

    private var phiBits = 0
    private var thetaBits = 0
    private var radiusBits = 0
    private var cxBits = 0
    private var cyBits = 0
    private var pointsRef: FloatArray? = null
    private var twinkleActive = false
    private var initialized = false

    fun updateIfNeeded(
        phi: Float,
        theta: Float,
        radius: Float,
        cx: Float,
        cy: Float,
        sp: Float,
        cp: Float,
        st: Float,
        ct: Float,
        spst: Float,
        cpst: Float,
        spct: Float,
        cpct: Float,
        points: FloatArray,
        layers: GlobeDotLayers?,
        useTwinkle: Boolean,
    ): Boolean {
        val nextPhi = phi.toRawBits()
        val nextTheta = theta.toRawBits()
        val nextRadius = radius.toRawBits()
        val nextCx = cx.toRawBits()
        val nextCy = cy.toRawBits()
        if (initialized &&
            phiBits == nextPhi &&
            thetaBits == nextTheta &&
            radiusBits == nextRadius &&
            cxBits == nextCx &&
            cyBits == nextCy &&
            pointsRef === points &&
            twinkleActive == useTwinkle
        ) {
            return false
        }

        val srcStatic = if (useTwinkle && layers != null) layers.staticPos else points
        var outStatic = staticCoords
        var outPos = 0
        var idx = 0
        val totalStatic = srcStatic.size
        while (idx + 2 < totalStatic) {
            val x = srcStatic[idx]
            val y = srcStatic[idx + 1]
            val z = srcStatic[idx + 2]
            idx += 3
            val depth = -spct * x + st * y + cpct * z
            if (depth >= 0.0f) {
                if (outPos + 2 > outStatic.size) {
                    outStatic = outStatic.copyOf(outStatic.size * 2)
                    staticCoords = outStatic
                }
                outStatic[outPos] = cx + (cp * x + sp * z) * radius
                outStatic[outPos + 1] = cy - (spst * x + ct * y - cpst * z) * radius
                outPos += 2
            }
        }
        staticCount = outPos

        var tOut = 0
        if (useTwinkle && layers != null) {
            val tPos = layers.twinklePos
            val tPhase = layers.twinklePhase
            val tSpeed = layers.twinkleSpeed
            val tSpark = layers.twinkleIsSpark
            var pIdx = 0
            var tIdx = 0
            val totalT = tPos.size
            while (tIdx + 2 < totalT && pIdx < tPhase.size) {
                val x = tPos[tIdx]
                val y = tPos[tIdx + 1]
                val z = tPos[tIdx + 2]
                tIdx += 3
                val depth = -spct * x + st * y + cpct * z
                if (depth >= 0.0f) {
                    if (tOut >= twinkleX.size) {
                        val nextCap = twinkleX.size * 2
                        twinkleX = twinkleX.copyOf(nextCap)
                        twinkleY = twinkleY.copyOf(nextCap)
                        twinklePhase = twinklePhase.copyOf(nextCap)
                        twinkleSpeed = twinkleSpeed.copyOf(nextCap)
                        twinkleSpark = twinkleSpark.copyOf(nextCap)
                    }
                    twinkleX[tOut] = cx + (cp * x + sp * z) * radius
                    twinkleY[tOut] = cy - (spst * x + ct * y - cpst * z) * radius
                    twinklePhase[tOut] = tPhase[pIdx]
                    twinkleSpeed[tOut] = tSpeed[pIdx]
                    twinkleSpark[tOut] = tSpark[pIdx]
                    tOut++
                }
                pIdx++
            }
        }
        twinkleCount = tOut

        phiBits = nextPhi
        thetaBits = nextTheta
        radiusBits = nextRadius
        cxBits = nextCx
        cyBits = nextCy
        pointsRef = points
        twinkleActive = useTwinkle
        initialized = true
        return true
    }
}

internal fun globeRouteColor(index: Int, isDark: Boolean): Color {
    val colors = baseGlobeRouteColors(isDark)
    return colors[Math.floorMod(index, colors.size)]
}

internal fun lonLatToVec(lon: Float, lat: Float): FloatArray {
    val rad = (PI / 180.0).toFloat()
    val lonR = lon * rad
    val latR = lat * rad
    val cl = cos(latR)
    return floatArrayOf(cl * cos(lonR), sin(latR), -cl * sin(lonR))
}

internal fun snapToLandPoint(target: FloatArray, samples: FloatArray): FloatArray {
    if (samples.size < 3) return target
    val tx = target[0]
    val ty = target[1]
    val tz = target[2]
    var best = tx * samples[0] + ty * samples[1] + tz * samples[2]
    var bestIdx = 0
    var idx = 3
    val total = samples.size
    while (idx + 2 < total) {
        val alignment = tx * samples[idx] + ty * samples[idx + 1] + tz * samples[idx + 2]
        if (alignment > best) {
            best = alignment
            bestIdx = idx
        }
        idx += 3
    }
    return floatArrayOf(samples[bestIdx], samples[bestIdx + 1], samples[bestIdx + 2])
}

internal fun surfacePoint(lon: Float, lat: Float, landSamples: FloatArray): FloatArray =
    snapToLandPoint(lonLatToVec(lon, lat), landSamples)

internal fun validLonLat(lon: Float, lat: Float): Boolean = lon.isFinite() && lat.isFinite()

internal fun easeOutCubic(t: Float): Float {
    val x = t.coerceIn(0f, 1f)
    val inv = 1f - x
    return 1f - inv * inv * inv
}

private val RUSSIAN_LOCALE: Locale = Locale.forLanguageTag("ru")

internal fun resolveCountryLabel(point: GlobePoint, isRu: Boolean): String {
    val code = point.countryCode?.trim()?.uppercase(Locale.US)?.takeIf { it.length == 2 }
    if (code != null && code.all { it in 'A'..'Z' }) {
        val displayLocale = if (isRu) RUSSIAN_LOCALE else Locale.ENGLISH
        val localized = runCatching {
            Locale.Builder().setRegion(code).build().getDisplayCountry(displayLocale)
        }.getOrNull()
        if (!localized.isNullOrBlank() && !localized.equals(code, ignoreCase = true)) {
            return localized
        }
    }
    val tail = point.label.substringAfterLast(", ").trim()
    return tail.ifEmpty { code ?: point.label.trim() }
}

internal class CachedRouteGeom(
    val colorIndex: Int,
    // Each segment is packed [x0, y0, z0, x1, y1, z1, ...]
    val arcSegments: List<FloatArray>,
    val hopVecs: List<FloatArray>,
    val destVec: FloatArray,
    val destinationLabel: String,
) {
    private var cachedTextSize: Float = -1f
    private var cachedSingleWidth: Float = -1f
    private var cachedCount: Int = 1
    private var cachedCountText: String = destinationLabel
    private var cachedCountWidth: Float = -1f

    fun measureLabelWidth(count: Int, labelPaint: Paint, density: Float): Float {
        val textSize = labelPaint.textSize
        if (cachedTextSize != textSize) {
            cachedTextSize = textSize
            cachedSingleWidth = -1f
            cachedCountWidth = -1f
        }
        if (count <= 1) {
            if (cachedSingleWidth < 0f) {
                cachedSingleWidth = labelPaint.measureText(destinationLabel) + 4f * density
            }
            return cachedSingleWidth
        }
        if (cachedCount != count || cachedCountWidth < 0f) {
            cachedCount = count
            cachedCountText = "$destinationLabel · $count"
            cachedCountWidth = labelPaint.measureText(cachedCountText) + 4f * density
        }
        return cachedCountWidth
    }

    fun formattedLabel(count: Int): String =
        if (count <= 1) destinationLabel else cachedCountText
}

internal class CachedGlobeGeometry(
    val originVec: FloatArray?,
    val routes: List<CachedRouteGeom>,
)

internal fun buildGlobeGeometry(
    loc: GlobeLocations,
    isRu: Boolean,
    landSamples: FloatArray = GlobeLandCache.peek() ?: FloatArray(0),
): CachedGlobeGeometry {
    val originVec = loc.origin
        ?.takeIf { validLonLat(it.lon, it.lat) }
        ?.let { surfacePoint(it.lon, it.lat, landSamples) }

    val routes = ArrayList<CachedRouteGeom>(loc.routes.size)
    for (route in loc.routes) {
        if (!validLonLat(route.from.lon, route.from.lat) || !validLonLat(route.to.lon, route.to.lat)) {
            continue
        }
        val waypoints = ArrayList<FloatArray>(2 + route.hops.size)
        waypoints.add(surfacePoint(route.from.lon, route.from.lat, landSamples))
        val hopVecs = ArrayList<FloatArray>(route.hops.size)
        for (hop in route.hops) {
            if (!validLonLat(hop.lon, hop.lat)) continue
            val hv = surfacePoint(hop.lon, hop.lat, landSamples)
            hopVecs.add(hv)
            waypoints.add(hv)
        }
        val destVec = surfacePoint(route.to.lon, route.to.lat, landSamples)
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

/**
 * Gently frames [firstRoute]'s midpoint on the front hemisphere if currently rotated away.
 * Returns `true` when [physics] target angles were updated.
 */
internal fun frameRouteOnFrontHemisphere(
    firstRoute: CachedRouteGeom,
    currentPhi: Float,
    currentTheta: Float,
    physics: GlobePhysicsState,
): Boolean {
    val mid = firstRoute.arcSegments.firstOrNull()?.let { seg ->
        val midIdx = (ARC_SEGS / 2) * 3
        if (midIdx + 2 < seg.size) floatArrayOf(seg[midIdx], seg[midIdx + 1], seg[midIdx + 2]) else null
    } ?: firstRoute.destVec
    val len = sqrt(mid[0] * mid[0] + mid[1] * mid[1] + mid[2] * mid[2]).coerceAtLeast(0.001f)
    val nx = mid[0] / len
    val ny = mid[1] / len
    val nz = mid[2] / len
    val sp = sin(currentPhi)
    val cp = cos(currentPhi)
    val st = sin(currentTheta)
    val ct = cos(currentTheta)
    val currentDepth = -sp * ct * nx + st * ny + cp * ct * nz
    if (currentDepth >= 0.35f) return false

    val desiredPhi = atan2(-nx, nz)
    val desiredTheta = asin(ny.coerceIn(-0.92f, 0.92f)).coerceIn(-0.95f, 0.95f)
    // Shortest angular delta for phi
    var diff = desiredPhi - currentPhi
    while (diff > PI.toFloat()) diff -= (2.0 * PI).toFloat()
    while (diff < -PI.toFloat()) diff += (2.0 * PI).toFloat()
    physics.targetPhi = currentPhi + diff
    physics.targetTheta = desiredTheta
    return true
}

internal class GlobePhysicsState {
    var targetPhi: Float = DEFAULT_PHI
    var targetTheta: Float = DEFAULT_THETA
    var velPhi: Float = 0f
    var velTheta: Float = 0f
    var dragging: Boolean = false
    var userTouched: Boolean = false
    var lastDragNanos: Long = 0L
}

internal class CachedBgBitmapHolder {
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
        val bw = (ceil(extent * 2f).toInt()).coerceIn(8, w)
        val bh = (ceil(extent * 2f).toInt()).coerceIn(8, h)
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
        val target = runCatching { Bitmap.createBitmap(bw, bh, Bitmap.Config.ARGB_8888) }.getOrNull() ?: return null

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

    fun clear() {
        bitmap = null
        width = 0
        height = 0
        drawLeft = 0f
        drawTop = 0f
        key = 0
    }
}

internal class ProjectedEndpoint(
    var x: Float = 0f,
    var y: Float = 0f,
    var depth: Float = 0f,
    var colorArgb: Int = 0,
    var route: CachedRouteGeom? = null,
    var count: Int = 1,
)

internal class PlacedLabelBox(
    var x: Float = 0f,
    var y: Float = 0f,
    var w: Float = 0f,
)

/**
 * Places and draws country destination labels with leader lines and 2D bounding-box overlap avoidance
 * matching Desktop `globe.rs`. Reuses preallocated mutable pools for zero steady-state allocations.
 */
internal fun drawDestinationLabels(
    nc: AndroidCanvas,
    w: Float,
    h: Float,
    density: Float,
    markersAlpha: Float,
    labelTextArgb: Int,
    endpointCount: Int,
    endpointsPool: ArrayList<ProjectedEndpoint>,
    placedLabelsPool: ArrayList<PlacedLabelBox>,
    dyOffsetsBuf: FloatArray,
    candidatesXBuf: FloatArray,
    leaderPaint: Paint,
    labelPaint: Paint,
) {
    // In-place insertion sort descending by depth on active prefix [0, endpointCount) (zero allocations)
    for (i in 1 until endpointCount) {
        val cur = endpointsPool[i]
        val curDepth = cur.depth
        var j = i - 1
        while (j >= 0 && endpointsPool[j].depth < curDepth) {
            endpointsPool[j + 1] = endpointsPool[j]
            j--
        }
        endpointsPool[j + 1] = cur
    }
    var placedCount = 0
    val textAlpha = (markersAlpha * 255f).toInt().coerceIn(0, 255)
    labelPaint.color = (textAlpha shl 24) or (labelTextArgb and 0x00FFFFFF)
    val padX = 8f * density
    val padY = 10f * density
    val textOffsetX = 9f * density
    val rowH = 18f * density
    dyOffsetsBuf[0] = 0f
    dyOffsetsBuf[1] = -rowH
    dyOffsetsBuf[2] = rowH
    dyOffsetsBuf[3] = -rowH * 2f
    dyOffsetsBuf[4] = rowH * 2f

    for (epIdx in 0 until endpointCount) {
        val ep = endpointsPool[epIdx]
        val route = ep.route ?: continue
        if (route.destinationLabel.isBlank()) continue
        val textW = route.measureLabelWidth(ep.count, labelPaint, density)
        val text = route.formattedLabel(ep.count)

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
                for (boxIdx in 0 until placedCount) {
                    val box = placedLabelsPool[boxIdx]
                    if (abs(ly - box.y) < rowH && lx < box.x + box.w + 4f * density && lx + textW + 4f * density > box.x) {
                        overlaps = true
                        break
                    }
                }
                if (overlaps) continue

                val box = if (placedCount < placedLabelsPool.size) {
                    placedLabelsPool[placedCount]
                } else {
                    PlacedLabelBox().also { placedLabelsPool.add(it) }
                }
                box.x = lx
                box.y = ly
                box.w = textW
                placedCount++

                val leaderAlpha = (0.72f * markersAlpha * 255f).toInt().coerceIn(0, 255)
                leaderPaint.color = (leaderAlpha shl 24) or (ep.colorArgb and 0x00FFFFFF)
                val anchorX = if (lx < ep.x) lx + textW else lx - 2f * density
                nc.drawLine(ep.x, ep.y, anchorX, ly, leaderPaint)
                nc.drawText(text, lx + 2f * density, ly + 4f * density, labelPaint)
                placed = true
                break
            }
        }
    }
}
