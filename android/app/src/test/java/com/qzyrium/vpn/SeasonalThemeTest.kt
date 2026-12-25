package com.qzyrium.vpn

import androidx.compose.ui.graphics.Color
import com.qzyrium.vpn.data.AppSettings
import com.qzyrium.vpn.data.CustomThemePack
import com.qzyrium.vpn.data.ThemePreference
import com.qzyrium.vpn.ui.QzyriumUiState
import com.qzyrium.vpn.ui.RootThemeState
import com.qzyrium.vpn.ui.theme.ANDROID_DYNAMIC_THEME_ID
import com.qzyrium.vpn.ui.theme.AUTUMN_THEME_ID
import com.qzyrium.vpn.ui.theme.HALLOWEEN_SEASONAL_THEME
import com.qzyrium.vpn.ui.theme.HALLOWEEN_THEME_ID
import com.qzyrium.vpn.ui.theme.MonthDay
import com.qzyrium.vpn.ui.theme.NEW_YEAR_SEASONAL_THEME
import com.qzyrium.vpn.ui.theme.NEW_YEAR_THEME_ID
import com.qzyrium.vpn.ui.theme.QzyriumDarkColors
import com.qzyrium.vpn.ui.theme.SEASONAL_THEMES
import com.qzyrium.vpn.ui.theme.SPRING_BLOSSOM_THEME_ID
import com.qzyrium.vpn.ui.theme.SUMMER_SOLSTICE_THEME_ID
import com.qzyrium.vpn.ui.theme.SeasonalEffect
import com.qzyrium.vpn.ui.theme.VALENTINES_THEME_ID
import com.qzyrium.vpn.ui.theme.activeSeasonalThemeOn
import com.qzyrium.vpn.ui.theme.contrastRatio
import com.qzyrium.vpn.ui.theme.paletteFromPack
import com.qzyrium.vpn.ui.theme.resolveQzyriumPalette
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SeasonalThemeTest {

    @Test
    fun newYearWindowBoundariesInclusiveAndWrapsAcrossYear() {
        assertNull(activeSeasonalThemeOn(MonthDay(11, 30)))
        assertEquals(NEW_YEAR_THEME_ID, activeSeasonalThemeOn(MonthDay(12, 1))?.id)
        assertEquals(SeasonalEffect.SNOW, activeSeasonalThemeOn(MonthDay(12, 1))?.effect)
        assertEquals(NEW_YEAR_THEME_ID, activeSeasonalThemeOn(MonthDay(12, 25))?.id)
        assertEquals(NEW_YEAR_THEME_ID, activeSeasonalThemeOn(MonthDay(12, 31))?.id)
        assertEquals(NEW_YEAR_THEME_ID, activeSeasonalThemeOn(MonthDay(1, 1))?.id)
        assertEquals(NEW_YEAR_THEME_ID, activeSeasonalThemeOn(MonthDay(1, 31))?.id)
        assertNull(activeSeasonalThemeOn(MonthDay(2, 1)))
        assertNull(activeSeasonalThemeOn(MonthDay(6, 15)))
    }

    @Test
    fun allSixInternationalSeasonalThemesHaveNoOverlapsAndExactBoundaries() {
        assertEquals(6, SEASONAL_THEMES.size)
        for (month in 1..12) {
            for (day in 1..31) {
                val md = MonthDay(month, day)
                if (!md.isValid()) continue
                val matches = SEASONAL_THEMES.filter { it.isActiveOn(md) }
                assertTrue(
                    "Overlapping seasonal themes on $day.$month: ${matches.map { it.id }}",
                    matches.size <= 1,
                )
            }
        }

        val checks = listOf(
            MonthDay(2, 11) to null,
            MonthDay(2, 12) to VALENTINES_THEME_ID,
            MonthDay(2, 16) to VALENTINES_THEME_ID,
            MonthDay(2, 17) to null,
            MonthDay(3, 19) to null,
            MonthDay(3, 20) to SPRING_BLOSSOM_THEME_ID,
            MonthDay(4, 5) to SPRING_BLOSSOM_THEME_ID,
            MonthDay(4, 6) to null,
            MonthDay(6, 19) to null,
            MonthDay(6, 20) to SUMMER_SOLSTICE_THEME_ID,
            MonthDay(6, 30) to SUMMER_SOLSTICE_THEME_ID,
            MonthDay(7, 1) to null,
            MonthDay(9, 21) to null,
            MonthDay(9, 22) to AUTUMN_THEME_ID,
            MonthDay(10, 10) to AUTUMN_THEME_ID,
            MonthDay(10, 11) to null,
            MonthDay(10, 23) to null,
            MonthDay(10, 24) to HALLOWEEN_THEME_ID,
            MonthDay(11, 3) to HALLOWEEN_THEME_ID,
            MonthDay(11, 4) to null,
        )
        for ((date, expected) in checks) {
            assertEquals("Date ${date.day}.${date.month}", expected, activeSeasonalThemeOn(date)?.id)
        }
    }

    @Test
    fun seasonalEffectWireValuesRoundtrip() {
        for (effect in SeasonalEffect.entries) {
            assertEquals(effect, SeasonalEffect.fromWire(effect.wireValue))
        }
        assertNull(SeasonalEffect.fromWire("unknown"))
        assertNull(SeasonalEffect.fromWire(null))
    }

    @Test
    fun seasonDismissKeyGroupsCrossYearWindow() {
        assertEquals("seasonal-new-year-2026", NEW_YEAR_SEASONAL_THEME.seasonDismissKey(2026, 12))
        assertEquals("seasonal-new-year-2026", NEW_YEAR_SEASONAL_THEME.seasonDismissKey(2027, 1))
        assertEquals("seasonal-new-year-2027", NEW_YEAR_SEASONAL_THEME.seasonDismissKey(2027, 12))
        assertEquals("seasonal-halloween-2026", HALLOWEEN_SEASONAL_THEME.seasonDismissKey(2026, 10))
        for (spec in SEASONAL_THEMES) {
            val (ruT, ruB) = spec.localizedGreeting(true)
            val (enT, enB) = spec.localizedGreeting(false)
            assertTrue(ruT.isNotBlank() && ruB.isNotBlank())
            assertTrue(enT.isNotBlank() && enB.isNotBlank())
        }
    }

    @Test
    fun seasonalThemeHasHighestPriorityOverDynamicAndCustomThemes() {
        val customPack = CustomThemePack(
            id = "custom-rose",
            name = "Custom Rose",
            mode = "light",
            colors = mapOf("--background" to "#fff5f7", "--primary" to "#e11d48"),
        )
        val fakeDynamic = QzyriumDarkColors.copy(
            id = ANDROID_DYNAMIC_THEME_ID,
            primary = Color(0xFF9C27B0),
        )
        val dec25 = MonthDay(12, 25)
        val feb10 = MonthDay(2, 10)

        val activeSeasonal = resolveQzyriumPalette(
            activeThemeId = customPack.id,
            fallbackPreference = ThemePreference.LIGHT,
            systemDark = false,
            customThemes = listOf(customPack),
            useDynamicTheme = true,
            dynamicSystemPalette = fakeDynamic,
            seasonalThemes = true,
            seasonalDate = dec25,
        )
        assertEquals(NEW_YEAR_THEME_ID, activeSeasonal.id)
        assertEquals(SeasonalEffect.SNOW, activeSeasonal.seasonalEffect)

        val toggleOff = resolveQzyriumPalette(
            activeThemeId = customPack.id,
            fallbackPreference = ThemePreference.LIGHT,
            systemDark = false,
            customThemes = listOf(customPack),
            useDynamicTheme = true,
            dynamicSystemPalette = fakeDynamic,
            seasonalThemes = false,
            seasonalDate = dec25,
        )
        assertEquals(ANDROID_DYNAMIC_THEME_ID, toggleOff.id)
        assertNull(toggleOff.seasonalEffect)

        val outOfSeason = resolveQzyriumPalette(
            activeThemeId = customPack.id,
            fallbackPreference = ThemePreference.LIGHT,
            systemDark = false,
            customThemes = listOf(customPack),
            useDynamicTheme = false,
            dynamicSystemPalette = null,
            seasonalThemes = true,
            seasonalDate = feb10,
        )
        assertEquals(customPack.id, outOfSeason.id)
        assertNull(outOfSeason.seasonalEffect)
    }

    @Test
    fun allSeasonalPalettesMeetWcagContrast() {
        for (spec in SEASONAL_THEMES) {
            val p = paletteFromPack(spec.pack)
            assertTrue("${spec.id} fg/bg", contrastRatio(p.foreground, p.background) >= 4.5f)
            assertTrue("${spec.id} fg/card", contrastRatio(p.foreground, p.card) >= 4.5f)
            assertTrue("${spec.id} primaryFg/primary", contrastRatio(p.primaryForeground, p.primary) >= 4.5f)
            assertTrue("${spec.id} primary/card", contrastRatio(p.primary, p.card) >= 3.0f)
            assertTrue("${spec.id} mutedFg/card", contrastRatio(p.mutedForeground, p.card) >= 3.5f)
        }
    }

    @Test
    fun rootThemeStatePropagatesSeasonalThemesDefaultTrue() {
        val defaultState = RootThemeState.from(QzyriumUiState())
        assertTrue(defaultState.seasonalThemes)

        val disabledState = RootThemeState.from(
            QzyriumUiState(settings = AppSettings(seasonalThemes = false)),
        )
        assertFalse(disabledState.seasonalThemes)
    }
}
