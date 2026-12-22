package com.qzyrium.vpn

import com.qzyrium.vpn.data.CustomThemePack
import com.qzyrium.vpn.ui.components.DelayTier
import com.qzyrium.vpn.ui.components.classifyDelayMs
import com.qzyrium.vpn.ui.theme.QzyriumDarkColors
import com.qzyrium.vpn.ui.theme.QzyriumLightColors
import com.qzyrium.vpn.ui.theme.cardBorderColor
import com.qzyrium.vpn.ui.theme.contrastRatio
import com.qzyrium.vpn.ui.theme.dividerColor
import com.qzyrium.vpn.ui.theme.oklabDistance
import com.qzyrium.vpn.ui.theme.paletteFromPack
import com.qzyrium.vpn.ui.theme.tonalControlBg
import com.qzyrium.vpn.ui.theme.tonalThumbBg
import com.qzyrium.vpn.ui.theme.tonalTrackBg
import com.qzyrium.vpn.ui.theme.tonalWellBg
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class ThemeTonalContrastTest {
    @Test
    fun cardBorderColorPreservesTranslucentDarkBorderAlpha() {
        val darkBorder = cardBorderColor(QzyriumDarkColors)
        assertTrue(
            "Expected dark cardBorderColor alpha in 0.07..0.12, got ${darkBorder.alpha}",
            darkBorder.alpha in 0.07f..0.12f,
        )
        val lightBorder = cardBorderColor(QzyriumLightColors)
        assertTrue(
            "Expected light cardBorderColor alpha >= 0.5, got ${lightBorder.alpha}",
            lightBorder.alpha >= 0.5f,
        )
    }

    @Test
    fun tonalSurfacesPreserveContrastAndSeparationAcrossThemes() {
        val obsidianGold = paletteFromPack(
            CustomThemePack(
                id = "obsidian-gold",
                name = "Obsidian Gold",
                mode = "dark",
                colors = mapOf(
                    "--background" to "#09090b",
                    "--card" to "#111114",
                    "--secondary" to "#18181d",
                    "--muted" to "#151519",
                    "--foreground" to "#f8f6f0",
                    "--muted-foreground" to "#a6a298",
                    "--primary" to "#eab308",
                    "--primary-foreground" to "#1a1302",
                    "--border" to "#26252b",
                ),
            ),
        )

        val oledDark = paletteFromPack(
            CustomThemePack(
                id = "oled-dark",
                name = "OLED Dark",
                mode = "dark",
                colors = mapOf(
                    "--background" to "#000000",
                    "--card" to "#0A0A0C",
                    "--secondary" to "#121215",
                    "--muted" to "#0E0E11",
                    "--foreground" to "#F5F5F7",
                    "--muted-foreground" to "#9A9AA2",
                    "--primary" to "#10B981",
                    "--primary-foreground" to "#041810",
                    "--border" to "#1E1E24",
                ),
            ),
        )

        val crispLight = paletteFromPack(
            CustomThemePack(
                id = "crisp-light",
                name = "Crisp Light",
                mode = "light",
                colors = mapOf(
                    "--background" to "#F4F5F7",
                    "--card" to "#FFFFFF",
                    "--secondary" to "#ECEEF2",
                    "--muted" to "#F0F2F5",
                    "--foreground" to "#111827",
                    "--muted-foreground" to "#525866",
                    "--primary" to "#059669",
                    "--primary-foreground" to "#FFFFFF",
                    "--border" to "#D5D9E0",
                ),
            ),
        )

        val palettes = listOf(
            "dark" to QzyriumDarkColors,
            "light" to QzyriumLightColors,
            "obsidian-gold" to obsidianGold,
            "oled-dark" to oledDark,
            "crisp-light" to crispLight,
        )

        val issues = mutableListOf<String>()
        for ((name, p) in palettes) {
            val ctrl = tonalControlBg(p)
            val well = tonalWellBg(p)
            val track = tonalTrackBg(p)
            val thumb = tonalThumbBg(p)
            val border = cardBorderColor(p)
            val divider = dividerColor(p)

            val contrastChecks = listOf(
                Triple("fg/tonalControlBg", contrastRatio(p.foreground, ctrl), 4.5f),
                Triple("mutedFg/tonalControlBg", contrastRatio(p.mutedForeground, ctrl), 3.0f),
                Triple("fg/tonalWellBg", contrastRatio(p.foreground, well), 4.5f),
                Triple("fg/tonalThumbBg", contrastRatio(p.foreground, thumb), 4.5f),
                Triple("primary/tonalThumbBg", contrastRatio(p.primary, thumb), 3.0f),
                Triple("mutedFg/tonalTrackBg", contrastRatio(p.mutedForeground, track), 3.0f),
                Triple("success/card", contrastRatio(p.success, p.card), 3.0f),
            )
            for ((label, ratio, minRatio) in contrastChecks) {
                if (ratio < minRatio) {
                    issues.add("$name: $label contrast=$ratio < $minRatio")
                }
            }

            val separationChecks = listOf(
                Triple("tonalControlBg vs card", oklabDistance(ctrl, p.card), 0.035f),
                Triple("tonalWellBg vs card", oklabDistance(well, p.card), 0.025f),
                Triple("tonalThumbBg vs tonalTrackBg", oklabDistance(thumb, track), 0.045f),
            )
            for ((label, dist, minDist) in separationChecks) {
                if (dist < minDist) {
                    issues.add("$name: $label oklabDist=$dist < $minDist")
                }
            }

            if (border.alpha < 0.07f) {
                issues.add("$name: cardBorderColor alpha=${border.alpha} < 0.07")
            }
            if (divider.alpha < 0.07f) {
                issues.add("$name: dividerColor alpha=${divider.alpha} < 0.07")
            }
        }

        assertTrue("Tonal contrast/separation issues:\n${issues.joinToString("\n")}", issues.isEmpty())
    }

    @Test
    fun delayClassificationMatchesDesktopThresholds() {
        assertEquals(DelayTier.NONE, classifyDelayMs(null))
        assertEquals(DelayTier.TIMEOUT, classifyDelayMs(-1))
        assertEquals(DelayTier.TIMEOUT, classifyDelayMs(0))
        assertEquals(DelayTier.GOOD, classifyDelayMs(1))
        assertEquals(DelayTier.GOOD, classifyDelayMs(199))
        assertEquals(DelayTier.MEDIUM, classifyDelayMs(200))
        assertEquals(DelayTier.MEDIUM, classifyDelayMs(499))
        assertEquals(DelayTier.HIGH, classifyDelayMs(500))
    }
}
