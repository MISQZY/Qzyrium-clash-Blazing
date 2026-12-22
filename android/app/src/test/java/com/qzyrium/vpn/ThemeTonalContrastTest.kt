package com.qzyrium.vpn

import com.qzyrium.vpn.data.CustomThemePack
import com.qzyrium.vpn.ui.theme.QzyriumDarkColors
import com.qzyrium.vpn.ui.theme.QzyriumLightColors
import com.qzyrium.vpn.ui.theme.cardBorderColor
import com.qzyrium.vpn.ui.theme.contrastRatio
import com.qzyrium.vpn.ui.theme.oklabDistance
import com.qzyrium.vpn.ui.theme.paletteFromPack
import com.qzyrium.vpn.ui.theme.tonalControlBg
import com.qzyrium.vpn.ui.theme.tonalThumbBg
import com.qzyrium.vpn.ui.theme.tonalTrackBg
import com.qzyrium.vpn.ui.theme.tonalWellBg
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

        val palettes = listOf(
            "dark" to QzyriumDarkColors,
            "light" to QzyriumLightColors,
            "obsidian-gold" to obsidianGold,
        )

        val issues = mutableListOf<String>()
        for ((name, p) in palettes) {
            val ctrl = tonalControlBg(p)
            val well = tonalWellBg(p)
            val track = tonalTrackBg(p)
            val thumb = tonalThumbBg(p)
            val border = cardBorderColor(p)

            val contrastChecks = listOf(
                Triple("fg/tonalControlBg", contrastRatio(p.foreground, ctrl), 4.5f),
                Triple("mutedFg/tonalControlBg", contrastRatio(p.mutedForeground, ctrl), 3.0f),
                Triple("fg/tonalWellBg", contrastRatio(p.foreground, well), 4.5f),
                Triple("fg/tonalThumbBg", contrastRatio(p.foreground, thumb), 4.5f),
                Triple("primary/tonalThumbBg", contrastRatio(p.primary, thumb), 3.0f),
                Triple("mutedFg/tonalTrackBg", contrastRatio(p.mutedForeground, track), 3.0f),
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
        }

        assertTrue("Tonal contrast/separation issues:\n${issues.joinToString("\n")}", issues.isEmpty())
    }
}
