package com.qzyrium.vpn

import com.qzyrium.vpn.ui.components.ProjectedAndroidDotsCache
import com.qzyrium.vpn.ui.components.ProjectedEndpointPulsePool
import com.qzyrium.vpn.ui.components.TWINKLE_IDLE_DELAY_MS
import com.qzyrium.vpn.ui.components.TWINKLE_POWER_SAVER_DELAY_MS
import com.qzyrium.vpn.ui.components.androidEndpointPulseTimings
import com.qzyrium.vpn.ui.components.androidTwinkleDelayMs
import com.qzyrium.vpn.ui.components.androidVpnDotRippleTimings
import com.qzyrium.vpn.ui.components.buildGlobeDotLayers
import com.qzyrium.vpn.ui.components.quietBaseDotArgb
import com.qzyrium.vpn.ui.components.shouldRunAndroidEndpointPulseLoop
import com.qzyrium.vpn.ui.components.shouldRunAndroidTwinkleLoop
import com.qzyrium.vpn.ui.components.twinkleBucketArgb
import com.qzyrium.vpn.ui.components.twinkleBucketIndex
import com.qzyrium.vpn.ui.components.twinkleHaloArgb
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.sin
import kotlin.math.sqrt

class GlobeTwinkleTest {
    private fun syntheticSpherePoints(count: Int = 600): FloatArray {
        val golden = PI.toFloat() * (3f - sqrt(5f))
        val out = FloatArray(count * 3)
        for (i in 0 until count) {
            val y = 1f - 2f * (i + 0.5f) / count.toFloat()
            val lon = (i * golden) % (2f * PI.toFloat())
            val ring = sqrt((1f - y * y).coerceAtLeast(0f))
            out[i * 3] = -cos(lon) * ring
            out[i * 3 + 1] = y
            out[i * 3 + 2] = sin(lon) * ring
        }
        return out
    }

    @Test
    fun buildGlobeDotLayersPreservesTotalCountAndFiltersPoles() {
        val pts = syntheticSpherePoints(800)
        val layers = buildGlobeDotLayers(pts)
        val staticCount = layers.staticPos.size / 3
        val twinkleCount = layers.twinklePos.size / 3

        assertEquals(800, staticCount + twinkleCount)
        assertTrue(twinkleCount > 0)
        assertEquals(twinkleCount, layers.twinklePhase.size)
        assertEquals(twinkleCount, layers.twinkleSpeed.size)
        assertEquals(twinkleCount, layers.twinkleIsSpark.size)

        var sparks = 0
        var breathing = 0
        for (i in 0 until twinkleCount) {
            val y = layers.twinklePos[i * 3 + 1]
            assertTrue("polar dot leaked into twinkle layer: y=$y", y > -0.78f && y < 0.88f)
            assertTrue(layers.twinkleSpeed[i] in 0.18f..0.51f)
            if (layers.twinkleIsSpark[i]) sparks++ else breathing++
        }
        assertTrue(sparks > 0)
        assertTrue(breathing > 0)
    }

    @Test
    fun quietBaseDotAndBucketsBehaveProperly() {
        val darkActive = 0xD634D399.toInt()
        val lightActive = 0xB510B981.toInt()

        assertEquals(darkActive, quietBaseDotArgb(darkActive, isDark = true, strength = 0f))
        assertEquals(lightActive, quietBaseDotArgb(lightActive, isDark = false, strength = 0f))

        val darkQuiet = quietBaseDotArgb(darkActive, isDark = true, strength = 1f)
        val lightQuiet = quietBaseDotArgb(lightActive, isDark = false, strength = 1f)
        assertTrue(((darkQuiet ushr 24) and 0xFF) < ((darkActive ushr 24) and 0xFF))
        assertTrue(((lightQuiet ushr 24) and 0xFF) < ((lightActive ushr 24) and 0xFF))

        assertEquals(0, twinkleBucketIndex(1f, isSpark = true, strength = 0f))
        assertEquals(0, twinkleBucketIndex(0f, isSpark = false, strength = 1f))
        assertEquals(0, twinkleBucketIndex(0f, isSpark = true, strength = 1f))
        assertEquals(2, twinkleBucketIndex(1f, isSpark = false, strength = 1f))
        assertEquals(3, twinkleBucketIndex(1f, isSpark = true, strength = 1f))

        val b3 = twinkleBucketArgb(darkActive, isDark = true, strength = 1f, bucket = 3)
        assertTrue(((b3 ushr 24) and 0xFF) > ((darkQuiet ushr 24) and 0xFF))
        val halo = twinkleHaloArgb(darkActive, isDark = true, strength = 1f)
        assertTrue(((halo ushr 24) and 0xFF) in 1..120)
    }

    @Test
    fun twinkleLoopGuardsAndPowerSaverInterval() {
        assertTrue(shouldRunAndroidTwinkleLoop(true, true, true, true))
        assertFalse(shouldRunAndroidTwinkleLoop(false, true, true, true))
        assertFalse(shouldRunAndroidTwinkleLoop(true, false, true, true))
        assertFalse(shouldRunAndroidTwinkleLoop(true, true, false, true))
        assertFalse(shouldRunAndroidTwinkleLoop(true, true, true, false))

        assertEquals(TWINKLE_IDLE_DELAY_MS, androidTwinkleDelayMs(false))
        assertEquals(TWINKLE_POWER_SAVER_DELAY_MS, androidTwinkleDelayMs(true))
    }

    @Test
    fun endpointPulseAndVpnDotTimingsGuardsAndPoolBehaveProperly() {
        assertTrue(shouldRunAndroidEndpointPulseLoop(true, true, true, true))
        assertFalse(shouldRunAndroidEndpointPulseLoop(false, true, true, true))
        assertFalse(shouldRunAndroidEndpointPulseLoop(true, false, true, true))
        assertFalse(shouldRunAndroidEndpointPulseLoop(true, true, false, true))
        assertFalse(shouldRunAndroidEndpointPulseLoop(true, true, true, false))

        val normalEp = androidEndpointPulseTimings(powerSaveMode = false)
        val psEp = androidEndpointPulseTimings(powerSaveMode = true)
        assertTrue(normalEp.frameMs >= 33L)
        assertTrue(normalEp.pauseMs > normalEp.activeMs)
        assertTrue(psEp.frameMs > normalEp.frameMs)
        assertTrue(psEp.pauseMs > normalEp.pauseMs)

        val busyDot = androidVpnDotRippleTimings(connecting = true, powerSaveMode = false)
        val idleDot = androidVpnDotRippleTimings(connecting = false, powerSaveMode = false)
        val psIdleDot = androidVpnDotRippleTimings(connecting = false, powerSaveMode = true)
        assertTrue(idleDot.pauseMs > busyDot.pauseMs)
        assertTrue(psIdleDot.pauseMs > idleDot.pauseMs)
        assertTrue(psIdleDot.frameMs > idleDot.frameMs)

        val pool = ProjectedEndpointPulsePool()
        pool.addOrMerge(100f, 200f, 3.8f, 0x001122, 1f, active = false)
        pool.addOrMerge(100.5f, 200.5f, 5.0f, 0x334455, 1f, active = true)
        assertEquals(1, pool.count)
        assertTrue(pool.get(0).active)
        assertEquals(0x334455, pool.get(0).rgb)
        pool.clear()
        assertEquals(0, pool.count)
    }

    @Test
    fun projectedAndroidDotsCacheReusesOnSameCameraAndRecomputesOnChange() {
        val pts = syntheticSpherePoints(200)
        val layers = buildGlobeDotLayers(pts)
        val cache = ProjectedAndroidDotsCache()

        val phi = -1.95f
        val theta = 0.55f
        val sp = sin(phi)
        val cp = cos(phi)
        val st = sin(theta)
        val ct = cos(theta)
        val first = cache.updateIfNeeded(
            phi = phi, theta = theta, radius = 200f, cx = 250f, cy = 250f,
            sp = sp, cp = cp, st = st, ct = ct,
            spst = sp * st, cpst = cp * st, spct = sp * ct, cpct = cp * ct,
            points = pts, layers = layers, useTwinkle = true,
        )
        assertTrue(first)
        assertTrue(cache.staticCount > 0)
        assertTrue(cache.twinkleCount > 0)

        val second = cache.updateIfNeeded(
            phi = phi, theta = theta, radius = 200f, cx = 250f, cy = 250f,
            sp = sp, cp = cp, st = st, ct = ct,
            spst = sp * st, cpst = cp * st, spct = sp * ct, cpct = cp * ct,
            points = pts, layers = layers, useTwinkle = true,
        )
        assertFalse(second)

        val phi2 = phi + 0.25f
        val sp2 = sin(phi2)
        val cp2 = cos(phi2)
        val third = cache.updateIfNeeded(
            phi = phi2, theta = theta, radius = 200f, cx = 250f, cy = 250f,
            sp = sp2, cp = cp2, st = st, ct = ct,
            spst = sp2 * st, cpst = cp2 * st, spct = sp2 * ct, cpct = cp2 * ct,
            points = pts, layers = layers, useTwinkle = true,
        )
        assertTrue(third)
    }
}
