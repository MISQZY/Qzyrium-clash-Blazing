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
import com.qzyrium.vpn.ui.theme.oklchColor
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

internal const val DEFAULT_PHI = -1.95f
internal const val DEFAULT_THETA = 0.55f
internal const val INERTIA_FRICTION = 3.2f
internal const val CAMERA_LERP_SPEED = 22.0f
internal const val MAX_THETA = 1.45f
internal const val AUTO_ROTATE_SPEED = 0.11f // ~57s per full revolution on Android TV
internal const val REVEAL_SECONDS = 2.2f
internal const val ARC_SEGS = 24

internal val GLOBE_ROUTE_HUES = floatArrayOf(
    149f, 210f, 38f, 285f, 345f, 180f, 82f, 250f, 15f, 315f, 120f, 200f,
)

internal fun globeRouteColor(index: Int, isDark: Boolean): Color {
    val hue = GLOBE_ROUTE_HUES[Math.floorMod(index, GLOBE_ROUTE_HUES.size)]
    return oklchColor(if (isDark) 0.76f else 0.56f, 0.17f, hue, 1f)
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
