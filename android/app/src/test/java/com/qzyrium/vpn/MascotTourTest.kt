package com.qzyrium.vpn

import com.qzyrium.vpn.data.CustomThemePack
import com.qzyrium.vpn.data.NavDestination
import com.qzyrium.vpn.ui.components.MASCOT_TOUR_STEPS
import com.qzyrium.vpn.ui.components.MascotPose
import com.qzyrium.vpn.ui.components.TourBox
import com.qzyrium.vpn.ui.components.computeTourCardRect
import com.qzyrium.vpn.ui.components.placeTourMascot
import com.qzyrium.vpn.ui.components.seasonalGreetingMascotPose
import com.qzyrium.vpn.ui.components.tourBoxesOverlap
import com.qzyrium.vpn.ui.theme.QzyriumDarkColors
import com.qzyrium.vpn.ui.theme.QzyriumLightColors
import com.qzyrium.vpn.ui.theme.SeasonalEffect
import com.qzyrium.vpn.ui.theme.paletteFromPack
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test

class MascotTourTest {

    @Test
    fun tourStepsMatchDesktopNineStepSequenceAndPoses() {
        assertEquals(9, MASCOT_TOUR_STEPS.size)
        assertEquals(
            listOf(
                NavDestination.DASHBOARD,
                NavDestination.DASHBOARD,
                NavDestination.PROFILES,
                NavDestination.PROXIES,
                NavDestination.SETTINGS,
                NavDestination.DASHBOARD,
                NavDestination.DASHBOARD,
                NavDestination.CONNECTIONS,
                NavDestination.SETTINGS,
            ),
            MASCOT_TOUR_STEPS.map { it.destination },
        )
        assertEquals(
            listOf(
                MascotPose.SMIRK,
                MascotPose.NAVIGATE,
                MascotPose.FILE,
                MascotPose.COOL,
                MascotPose.GUARD,
                MascotPose.POWER,
                MascotPose.CONFUSED,
                MascotPose.NAVIGATE,
                MascotPose.PEACE,
            ),
            MASCOT_TOUR_STEPS.map { it.pose },
        )
        assertEquals(
            listOf(
                null,
                "navigation",
                "add-profile",
                "proxies",
                "capture",
                "connect",
                "routing",
                "connections",
                "restart-tour",
            ),
            MASCOT_TOUR_STEPS.map { it.targetKey },
        )
    }

    @Test
    fun placeTourMascotAvoidsCardAndSpotlightOnTabletAndTv() {
        val area = TourBox(left = 24f, top = 24f, width = 912f, height = 492f)
        val spotlight = TourBox(left = 40f, top = 80f, width = 200f, height = 340f)
        val card = computeTourCardRect(area, cardWidth = 360f, cardHeight = 320f, spotlight = spotlight)

        assertFalse("Tour card should not overlap spotlight when space is available", tourBoxesOverlap(card, spotlight, 0f))

        val mascot = placeTourMascot(area, card, spotlight)
        assertNotNull("Mascot should fit in a clear corner on wide screens", mascot)
        mascot!!
        assertFalse(tourBoxesOverlap(mascot, card, 11.5f))
        assertFalse(tourBoxesOverlap(mascot, spotlight, 7.5f))
        assertTrue(mascot.left >= area.left && mascot.right <= area.right)
        assertTrue(mascot.top >= area.top && mascot.bottom <= area.bottom)
    }

    @Test
    fun computeTourCardRectCentersWhenSpotlightMissingAndClampsInsideSafeArea() {
        val safe = TourBox(left = 12f, top = 36f, width = 360f, height = 700f)
        val card = computeTourCardRect(safe, cardWidth = 340f, cardHeight = 310f, spotlight = null)
        assertEquals(22f, card.left, 0.5f)
        assertEquals(231f, card.top, 0.5f)

        val edgeSpotlight = TourBox(left = 12f, top = 660f, width = 360f, height = 64f)
        val above = computeTourCardRect(safe, cardWidth = 340f, cardHeight = 310f, spotlight = edgeSpotlight)
        assertTrue(above.top >= safe.top)
        assertTrue(above.bottom <= edgeSpotlight.top)
    }

    @Test
    fun mascotColorsAdaptAcrossDarkLightAndCustomThemes() {
        assertNotEquals(QzyriumDarkColors.mascotFurTop, QzyriumLightColors.mascotFurTop)
        assertNotEquals(QzyriumDarkColors.mascotInk, QzyriumLightColors.mascotInk)

        val crimsonPack = CustomThemePack(
            id = "test-crimson",
            name = "Crimson",
            mode = "dark",
            colors = mapOf("--primary" to "#ef4444"),
        )
        val crimsonPalette = paletteFromPack(crimsonPack)
        assertNotEquals(QzyriumDarkColors.mascotEdge, crimsonPalette.mascotEdge)
        assertNotEquals(QzyriumDarkColors.mascotGlitch, crimsonPalette.mascotGlitch)
    }

    @Test
    fun seasonalGreetingMascotPosesCoverAllSixEffects() {
        assertEquals(MascotPose.PEACE, seasonalGreetingMascotPose(SeasonalEffect.SNOW))
        assertEquals(MascotPose.PEACE, seasonalGreetingMascotPose(SeasonalEffect.SAKURA))
        assertEquals(MascotPose.COOL, seasonalGreetingMascotPose(SeasonalEffect.FIREFLIES))
        assertEquals(MascotPose.SMIRK, seasonalGreetingMascotPose(SeasonalEffect.HEARTS))
        assertEquals(MascotPose.SMIRK, seasonalGreetingMascotPose(SeasonalEffect.LEAVES))
        assertEquals(MascotPose.SMIRK, seasonalGreetingMascotPose(SeasonalEffect.SPOOKY))
    }
}
