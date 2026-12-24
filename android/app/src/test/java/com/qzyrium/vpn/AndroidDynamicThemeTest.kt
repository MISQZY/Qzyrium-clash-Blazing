package com.qzyrium.vpn

import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.ui.graphics.Color
import com.qzyrium.vpn.data.CustomThemePack
import com.qzyrium.vpn.data.ThemePreference
import com.qzyrium.vpn.ui.theme.ANDROID_DYNAMIC_THEME_ID
import com.qzyrium.vpn.ui.theme.androidColorSchemeToThemePack
import com.qzyrium.vpn.ui.theme.contrastRatio
import com.qzyrium.vpn.ui.theme.convertAndroidThemeToQzyriumColors
import com.qzyrium.vpn.ui.theme.resolveQzyriumPalette
import com.qzyrium.vpn.ui.theme.toCssHex
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test

class AndroidDynamicThemeTest {

    private val sampleDarkScheme = darkColorScheme(
        primary = Color(0xFF9ECAFF),
        onPrimary = Color(0xFF003258),
        primaryContainer = Color(0xFF00497D),
        onPrimaryContainer = Color(0xFFD1E4FF),
        secondaryContainer = Color(0xFF3B4858),
        onSecondaryContainer = Color(0xFFD7E3F7),
        surface = Color(0xFF111418),
        onSurface = Color(0xFFE1E2E8),
        onSurfaceVariant = Color(0xFFC3C7CF),
        surfaceContainerLowest = Color(0xFF0C0E13),
        surfaceContainerLow = Color(0xFF191C20),
        surfaceContainer = Color(0xFF1D2024),
        surfaceContainerHigh = Color(0xFF282A2F),
        outline = Color(0xFF8D9199),
        outlineVariant = Color(0xFF43474E),
        error = Color(0xFFFFB4AB),
        onError = Color(0xFF690005),
    )

    private val sampleLightScheme = lightColorScheme(
        primary = Color(0xFF0061A4),
        onPrimary = Color(0xFFFFFFFF),
        primaryContainer = Color(0xFFD1E4FF),
        onPrimaryContainer = Color(0xFF001D36),
        secondaryContainer = Color(0xFFD7E3F7),
        onSecondaryContainer = Color(0xFF101C2B),
        surface = Color(0xFFFDFCFF),
        onSurface = Color(0xFF1A1C1E),
        onSurfaceVariant = Color(0xFF43474E),
        surfaceContainerLowest = Color(0xFFFFFFFF),
        surfaceContainerLow = Color(0xFFF2F3FA),
        surfaceContainer = Color(0xFFECEEF4),
        surfaceContainerHigh = Color(0xFFE6E8EE),
        outline = Color(0xFF73777F),
        outlineVariant = Color(0xFFC3C7CF),
        error = Color(0xFFBA1A1A),
        onError = Color(0xFFFFFFFF),
    )

    @Test
    fun colorSchemeConvertsToValidThemePackForDarkAndLight() {
        val darkPack = androidColorSchemeToThemePack(sampleDarkScheme, isDark = true)
        assertEquals(ANDROID_DYNAMIC_THEME_ID, darkPack.id)
        assertEquals("dark", darkPack.mode)
        assertTrue(darkPack.builtIn)
        assertEquals(sampleDarkScheme.primary.toCssHex(), darkPack.colors["--primary"])
        assertNotNull(darkPack.colors["--background"])
        assertNotNull(darkPack.colors["--card"])
        assertNotNull(darkPack.colors["--destructive"])
        assertFalse(darkPack.colors.containsKey("--success"))
        assertFalse(darkPack.colors.containsKey("--warning"))
        assertFalse(darkPack.colors.containsKey("--info"))

        val lightPack = androidColorSchemeToThemePack(sampleLightScheme, isDark = false)
        assertEquals(ANDROID_DYNAMIC_THEME_ID, lightPack.id)
        assertEquals("light", lightPack.mode)
        assertTrue(lightPack.builtIn)
        assertEquals(sampleLightScheme.primary.toCssHex(), lightPack.colors["--primary"])
        assertNotNull(lightPack.colors["--background"])
        assertNotNull(lightPack.colors["--card"])
        assertNotNull(lightPack.colors["--destructive"])
    }

    @Test
    fun convertedColorsKeepReadableContrastAndGlobeRoutes() {
        val dark = convertAndroidThemeToQzyriumColors(sampleDarkScheme, isDark = true)
        assertTrue(dark.isDark)
        assertTrue(contrastRatio(dark.foreground, dark.background) >= 4.5f)
        assertTrue(contrastRatio(dark.foreground, dark.card) >= 4.5f)
        assertTrue(dark.globeRoutes.isNotEmpty())

        val light = convertAndroidThemeToQzyriumColors(sampleLightScheme, isDark = false)
        assertFalse(light.isDark)
        assertTrue(contrastRatio(light.foreground, light.background) >= 4.5f)
        assertTrue(contrastRatio(light.foreground, light.card) >= 4.5f)
        assertTrue(light.globeRoutes.isNotEmpty())
    }

    @Test
    fun dynamicThemeOverridesCustomThemeAndFallsBackWhenDisabledOrUnavailable() {
        val customPack = CustomThemePack(
            id = "sunset-custom",
            name = "Sunset Custom",
            mode = "dark",
            colors = mapOf(
                "--background" to "#1b1020",
                "--primary" to "#ff6b6b",
            ),
            builtIn = false,
        )
        val dynamicPalette = convertAndroidThemeToQzyriumColors(sampleDarkScheme, isDark = true)

        // Priority 1: Dynamic phone theme enabled and available -> overrides custom theme.
        val overridden = resolveQzyriumPalette(
            activeThemeId = customPack.id,
            fallbackPreference = ThemePreference.DARK,
            systemDark = true,
            customThemes = listOf(customPack),
            useDynamicTheme = true,
            dynamicSystemPalette = dynamicPalette,
        )
        assertEquals(ANDROID_DYNAMIC_THEME_ID, overridden.id)
        assertEquals(dynamicPalette.primary, overridden.primary)

        // Disabled -> uses selected custom theme.
        val disabled = resolveQzyriumPalette(
            activeThemeId = customPack.id,
            fallbackPreference = ThemePreference.DARK,
            systemDark = true,
            customThemes = listOf(customPack),
            useDynamicTheme = false,
            dynamicSystemPalette = dynamicPalette,
        )
        assertEquals(customPack.id, disabled.id)

        // Enabled but unavailable (pre-Android 12) -> falls back to selected custom theme.
        val unavailable = resolveQzyriumPalette(
            activeThemeId = customPack.id,
            fallbackPreference = ThemePreference.DARK,
            systemDark = true,
            customThemes = listOf(customPack),
            useDynamicTheme = true,
            dynamicSystemPalette = null,
        )
        assertEquals(customPack.id, unavailable.id)
    }

    @Test
    fun deletingCustomThemePreservesMaterialYouSetting() {
        val settings = com.qzyrium.vpn.data.AppSettings(
            theme = ThemePreference.LIGHT,
            activeThemeId = "custom-1",
            useDynamicTheme = true,
        )
        val afterDelete = com.qzyrium.vpn.ui.resolveSettingsAfterDeletingCustomTheme(settings, "custom-1")
        assertEquals("dark", afterDelete.activeThemeId)
        assertEquals(ThemePreference.DARK, afterDelete.theme)
        assertTrue("Material You must remain enabled when deleting a dormant custom theme", afterDelete.useDynamicTheme)

        val untouched = com.qzyrium.vpn.ui.resolveSettingsAfterDeletingCustomTheme(settings, "other-id")
        assertEquals(settings, untouched)
    }
}
