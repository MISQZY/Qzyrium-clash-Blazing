package com.qzyrium.vpn

import com.qzyrium.vpn.ui.components.DEFAULT_GLOBE_SCALE
import com.qzyrium.vpn.ui.components.MAX_GLOBE_SCALE
import com.qzyrium.vpn.ui.components.MIN_GLOBE_SCALE
import com.qzyrium.vpn.ui.components.POWER_REST_ARC_ANGLE
import com.qzyrium.vpn.ui.components.PowerButtonMotionState
import com.qzyrium.vpn.ui.components.applyPinchZoomScale
import com.qzyrium.vpn.ui.components.computeGlobeLayout
import com.qzyrium.vpn.ui.components.computeScrollZoomScale
import com.qzyrium.vpn.ui.components.dotEdgeAlpha
import com.qzyrium.vpn.ui.components.edgeFadeStrength
import com.qzyrium.vpn.ui.components.effectiveGlobeIntensity
import com.qzyrium.vpn.ui.components.nextDoubleTapZoomScale
import com.qzyrium.vpn.ui.components.stepPowerButtonMotion
import com.qzyrium.vpn.ui.components.wrapAngleDiff
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.math.PI
import kotlin.math.abs

class GlobeZoomAndPowerMotionTest {
    @Test
    fun computeGlobeLayoutRespectsReservedInsetsAndClampsScale() {
        val defaultLayout = computeGlobeLayout(
            w = 1000f,
            h = 600f,
            density = 1f,
            reservedEndPx = 324f,
            reservedTopPx = 56f,
            reservedBottomPx = 84f,
            scale = DEFAULT_GLOBE_SCALE,
        )
        assertEquals(676f, defaultLayout.availableW, 0.01f)
        assertEquals(460f, defaultLayout.availableH, 0.01f)
        assertEquals(460f * 0.43f, defaultLayout.baseRadius, 0.01f)
        assertEquals(defaultLayout.baseRadius, defaultLayout.radius, 0.01f)
        assertEquals(338f, defaultLayout.cx, 0.01f)
        assertEquals(56f + 230f, defaultLayout.cy, 0.01f)

        val maxLayout = computeGlobeLayout(
            w = 1000f,
            h = 600f,
            density = 1f,
            reservedEndPx = 324f,
            reservedTopPx = 56f,
            reservedBottomPx = 84f,
            scale = 99f,
        )
        assertEquals(defaultLayout.baseRadius * MAX_GLOBE_SCALE, maxLayout.radius, 0.01f)

        val minLayout = computeGlobeLayout(
            w = 1000f,
            h = 600f,
            density = 1f,
            reservedEndPx = 324f,
            reservedTopPx = 56f,
            reservedBottomPx = 84f,
            scale = 0.01f,
        )
        assertEquals(defaultLayout.baseRadius * MIN_GLOBE_SCALE, minLayout.radius, 0.01f)
    }

    @Test
    fun effectiveGlobeIntensityMatchesDesktopFormula() {
        val (d0, g0) = effectiveGlobeIntensity(0f, 0f, running = false)
        assertEquals(0f, d0, 1e-6f)
        assertEquals(0f, g0, 1e-6f)

        val (d1, g1) = effectiveGlobeIntensity(1f, 0f, running = true)
        assertEquals(1f, d1, 1e-6f)
        assertEquals(1f, g1, 1e-6f)

        val (dWake, gWake) = effectiveGlobeIntensity(0f, 1f, running = false)
        assertEquals(0.28f, dWake, 1e-6f)
        assertEquals(0.32f, gWake, 1e-6f)

        val (dDim, gDim) = effectiveGlobeIntensity(1f, 1f, running = true)
        assertEquals(0.86f, dDim, 1e-6f)
        assertEquals(0.78f, gDim, 1e-6f)
    }

    @Test
    fun edgeFadeAndDotEdgeAlphaWorkProperly() {
        assertEquals(0f, edgeFadeStrength(40f, 24f), 1e-5f)
        assertEquals(0.5f, edgeFadeStrength(12f, 24f), 1e-5f)
        assertEquals(1f, edgeFadeStrength(0f, 24f), 1e-5f)
        assertEquals(1f, edgeFadeStrength(-10f, 24f), 1e-5f)

        assertEquals(1f, dotEdgeAlpha(200f, 200f, 400f, 400f, 30f, 1f, 1f, 1f, 1f), 1e-5f)
        assertEquals(0f, dotEdgeAlpha(0f, 200f, 400f, 400f, 30f, 1f, 0f, 0f, 0f), 1e-5f)
        assertEquals(0.5f, dotEdgeAlpha(15f, 200f, 400f, 400f, 30f, 1f, 0f, 0f, 0f), 1e-5f)
    }

    @Test
    fun wrapAngleDiffAndStepPowerButtonMotionConverge() {
        val diff = wrapAngleDiff((3.0 * PI / 2.0).toFloat())
        assertEquals((-PI / 2.0).toFloat(), diff, 1e-4f)
        assertTrue(abs(wrapAngleDiff(0f)) < 1e-5f)

        // Reduced-motion snap
        val snapState = PowerButtonMotionState(active = true, pressed = true, targetAngle = 0.5f)
        assertFalse(stepPowerButtonMotion(snapState, dt = 0.016f, animate = false))
        assertEquals(1f, snapState.hoverT, 1e-5f)
        assertEquals(1f, snapState.pressT, 1e-5f)
        assertEquals(0.5f, snapState.rimAngle, 1e-5f)

        // Animated convergence
        val animState = PowerButtonMotionState(
            active = true,
            pressed = true,
            rimAngle = POWER_REST_ARC_ANGLE,
            targetAngle = 0.2f,
        )
        var stillAnimating = false
        for (i in 0 until 120) {
            stillAnimating = stepPowerButtonMotion(animState, dt = 0.016f, animate = true)
            if (!stillAnimating) break
        }
        assertFalse(stillAnimating)
        assertEquals(1f, animState.hoverT, 1e-3f)
        assertEquals(1f, animState.pressT, 1e-3f)
        assertEquals(0.2f, animState.rimAngle, 1e-3f)
    }

    @Test
    fun scrollDoubleTapAndPinchZoomMatchDesktopLimits() {
        // Scroll up (negative deltaY) zooms in; scroll down (positive deltaY) zooms out.
        val zoomedIn = computeScrollZoomScale(DEFAULT_GLOBE_SCALE, -1f)
        assertTrue(zoomedIn > DEFAULT_GLOBE_SCALE)
        val zoomedOut = computeScrollZoomScale(zoomedIn, 1f)
        assertEquals(DEFAULT_GLOBE_SCALE, zoomedOut, 1e-4f)
        assertEquals(MAX_GLOBE_SCALE, computeScrollZoomScale(MAX_GLOBE_SCALE, -5f), 1e-4f)
        assertEquals(MIN_GLOBE_SCALE, computeScrollZoomScale(MIN_GLOBE_SCALE, 5f), 1e-4f)
        assertEquals(DEFAULT_GLOBE_SCALE, computeScrollZoomScale(DEFAULT_GLOBE_SCALE, Float.NaN), 1e-4f)

        // Double-tap cycles 1.0 -> 2.2 -> MAX_GLOBE_SCALE (4.5) -> 1.0.
        val step1 = nextDoubleTapZoomScale(DEFAULT_GLOBE_SCALE)
        assertEquals(2.2f, step1, 1e-4f)
        val step2 = nextDoubleTapZoomScale(step1)
        assertEquals(MAX_GLOBE_SCALE, step2, 1e-4f)
        val step3 = nextDoubleTapZoomScale(step2)
        assertEquals(DEFAULT_GLOBE_SCALE, step3, 1e-4f)

        // Pinch zoom applies 1.35x ergonomic gain with fine deadzone and clamps cleanly.
        val pinched = applyPinchZoomScale(DEFAULT_GLOBE_SCALE, 1.5f)
        assertTrue(pinched > 1.5f && pinched < MAX_GLOBE_SCALE)
        assertEquals(MAX_GLOBE_SCALE, applyPinchZoomScale(3.5f, 3.0f), 1e-4f)
        assertEquals(MIN_GLOBE_SCALE, applyPinchZoomScale(0.8f, 0.2f), 1e-4f)
        assertTrue(applyPinchZoomScale(DEFAULT_GLOBE_SCALE, 1.001f) > DEFAULT_GLOBE_SCALE)
        assertEquals(DEFAULT_GLOBE_SCALE, applyPinchZoomScale(DEFAULT_GLOBE_SCALE, 1.00005f), 1e-4f)
        assertEquals(DEFAULT_GLOBE_SCALE, applyPinchZoomScale(DEFAULT_GLOBE_SCALE, Float.NaN), 1e-4f)
    }
}
