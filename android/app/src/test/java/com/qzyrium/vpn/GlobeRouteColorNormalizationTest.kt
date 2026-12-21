package com.qzyrium.vpn

import androidx.compose.ui.graphics.Color
import com.qzyrium.vpn.data.CustomThemePack
import com.qzyrium.vpn.ui.theme.QzyriumDarkColors
import com.qzyrium.vpn.ui.theme.QzyriumLightColors
import com.qzyrium.vpn.ui.theme.baseGlobeRouteColors
import com.qzyrium.vpn.ui.theme.colorToOklch
import com.qzyrium.vpn.ui.theme.hueDistanceDeg
import com.qzyrium.vpn.ui.theme.normalizeGlobeRouteColors
import com.qzyrium.vpn.ui.theme.paletteFromPack
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class GlobeRouteColorNormalizationTest {
    @Test
    fun builtinDarkAndLightFilterOutClashingGreenHues() {
        val darkRawGreen = baseGlobeRouteColors(isDark = true)[0]
        val darkRawCyan = baseGlobeRouteColors(isDark = true)[5]
        val darkRawGreen120 = baseGlobeRouteColors(isDark = true)[10]
        assertTrue(QzyriumDarkColors.globeRoutes.size in 6..11)
        assertFalse(QzyriumDarkColors.globeRoutes.contains(darkRawGreen))
        assertFalse(QzyriumDarkColors.globeRoutes.contains(darkRawCyan))
        assertFalse(QzyriumDarkColors.globeRoutes.contains(darkRawGreen120))

        val lightRawGreen = baseGlobeRouteColors(isDark = false)[0]
        val lightRawCyan = baseGlobeRouteColors(isDark = false)[5]
        val lightRawGreen120 = baseGlobeRouteColors(isDark = false)[10]
        assertTrue(QzyriumLightColors.globeRoutes.size in 6..11)
        assertFalse(QzyriumLightColors.globeRoutes.contains(lightRawGreen))
        assertFalse(QzyriumLightColors.globeRoutes.contains(lightRawCyan))
        assertFalse(QzyriumLightColors.globeRoutes.contains(lightRawGreen120))
    }

    @Test
    fun customBlueAndPurpleThemesRemoveMatchingHues() {
        val cases = listOf(
            "#38bdf8" to 210f,
            "#a855f7" to 285f,
        )
        for ((primary, clashingHue) in cases) {
            val pack = CustomThemePack(
                id = "custom-test",
                name = "Custom Test",
                mode = "dark",
                colors = mapOf("--primary" to primary),
            )
            val palette = paletteFromPack(pack)
            assertTrue(
                "primary=$primary expected 6..11 routes, got ${palette.globeRoutes.size}",
                palette.globeRoutes.size in 6..11,
            )
            for (rc in palette.globeRoutes) {
                val (_, _, h) = colorToOklch(rc)
                assertTrue(
                    "primary=$primary retained hue=$h near $clashingHue",
                    hueDistanceDeg(h, clashingHue) >= 20f,
                )
            }
        }
    }

    @Test
    fun monochromeThemeKeepsAll12Colors() {
        val pack = CustomThemePack(
            id = "mono",
            name = "Mono",
            mode = "dark",
            colors = mapOf(
                "--background" to "oklch(0.13 0.005 260)",
                "--foreground" to "oklch(0.96 0.004 260)",
                "--card" to "oklch(0.18 0.006 260)",
                "--primary" to "#f4f4f5",
                "--primary-foreground" to "#111113",
            ),
        )
        val palette = paletteFromPack(pack)
        assertEquals(12, palette.globeRoutes.size)
    }

    @Test
    fun extremeMidGraySurfaceFallsBackToNonEmptyList() {
        val midGray = Color(0xFF7D7D7D)
        val result = normalizeGlobeRouteColors(
            candidates = baseGlobeRouteColors(isDark = false),
            globeActive = midGray,
            globeSurface = midGray,
            isDark = false,
        )
        assertTrue(result.isNotEmpty())
        assertTrue(result.size <= 4)
    }
}
