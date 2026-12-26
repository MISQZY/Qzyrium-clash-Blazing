package com.qzyrium.vpn.ui.theme

import android.app.Activity
import android.app.UiModeManager
import android.content.Context
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.content.res.Resources
import android.os.Build
import androidx.annotation.PluralsRes
import androidx.annotation.StringRes
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.text.ExperimentalTextApi
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontVariation
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp
import androidx.core.view.WindowCompat
import com.qzyrium.vpn.NativeCore
import com.qzyrium.vpn.R
import com.qzyrium.vpn.ResolvedPaletteArgbDto
import com.qzyrium.vpn.core.JsonFormats
import com.qzyrium.vpn.core.localizedContext
import com.qzyrium.vpn.data.CustomThemePack
import com.qzyrium.vpn.data.ThemePreference
import com.qzyrium.vpn.data.VpnConnectionState

enum class UiDeviceClass {
    PHONE,
    TABLET,
    TV,
}

@OptIn(ExperimentalTextApi::class)
private fun scienceGothicFont(weight: FontWeight): Font =
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
        Font(
            resId = R.font.science_gothic,
            weight = weight,
            variationSettings = FontVariation.Settings(FontVariation.weight(weight.weight)),
        )
    } else {
        Font(R.font.science_gothic, weight)
    }

val ScienceGothicFontFamily = FontFamily(
    scienceGothicFont(FontWeight.Normal),
    scienceGothicFont(FontWeight.Medium),
    scienceGothicFont(FontWeight.SemiBold),
    scienceGothicFont(FontWeight.Bold),
)

private val BaseTypography = Typography()
val QzyriumTypography = Typography(
    // Keep Science Gothic for brand / hero / page titles; use crisp system sans for body & UI controls
    displayLarge = BaseTypography.displayLarge.copy(fontFamily = ScienceGothicFontFamily),
    displayMedium = BaseTypography.displayMedium.copy(fontFamily = ScienceGothicFontFamily),
    displaySmall = BaseTypography.displaySmall.copy(fontFamily = ScienceGothicFontFamily),
    headlineLarge = BaseTypography.headlineLarge.copy(fontFamily = ScienceGothicFontFamily),
    headlineMedium = BaseTypography.headlineMedium.copy(fontFamily = ScienceGothicFontFamily),
    headlineSmall = BaseTypography.headlineSmall.copy(fontFamily = ScienceGothicFontFamily),
    titleLarge = BaseTypography.titleLarge.copy(fontFamily = ScienceGothicFontFamily),
    titleMedium = BaseTypography.titleMedium.copy(fontFamily = FontFamily.SansSerif, fontSize = 17.sp),
    titleSmall = BaseTypography.titleSmall.copy(fontFamily = FontFamily.SansSerif, fontSize = 15.sp),
    bodyLarge = BaseTypography.bodyLarge.copy(fontFamily = FontFamily.SansSerif, fontSize = 16.sp),
    bodyMedium = BaseTypography.bodyMedium.copy(fontFamily = FontFamily.SansSerif, fontSize = 15.sp),
    bodySmall = BaseTypography.bodySmall.copy(fontFamily = FontFamily.SansSerif, fontSize = 13.sp),
    labelLarge = BaseTypography.labelLarge.copy(fontFamily = FontFamily.SansSerif, fontSize = 14.sp),
    labelMedium = BaseTypography.labelMedium.copy(fontFamily = FontFamily.SansSerif, fontSize = 13.sp),
    labelSmall = BaseTypography.labelSmall.copy(fontFamily = FontFamily.SansSerif, fontSize = 12.sp),
)

/**
 * Full semantic palette ported 1-to-1 from Desktop `QzyriumPalette` (`crates/qzyrium-gpui/src/theme.rs`).
 */
@Immutable
data class QzyriumColors(
    val id: String,
    val isDark: Boolean,
    val background: Color,
    val foreground: Color,
    val card: Color,
    val popover: Color,
    val primary: Color,
    val primaryForeground: Color,
    val primarySoft: Color,
    val secondary: Color,
    val secondaryForeground: Color,
    val muted: Color,
    val mutedForeground: Color,
    val accent: Color,
    val accentForeground: Color,
    val destructive: Color,
    val destructiveForeground: Color,
    val success: Color,
    val warning: Color,
    val info: Color,
    val border: Color,
    val input: Color,
    val ring: Color,
    val sidebar: Color,
    val sidebarForeground: Color,
    val sidebarPrimary: Color,
    val sidebarAccent: Color,
    val sidebarAccentForeground: Color,
    val sidebarBorder: Color,
    val globeActive: Color,
    val globeSurface: Color,
    val globeRoutes: List<Color>,
    val logDebug: Color,
    val logInfo: Color,
    val logWarning: Color,
    val logError: Color,
    val logDestination: Color,
    val logRule: Color,
    val logProxy: Color,
    val logNode: Color,
    val mascotFurTop: Color = Color(0xFF16102A),
    val mascotFurBottom: Color = Color(0xFF08060E),
    val mascotPaws: Color = Color(0xFF0E0A18),
    val mascotTag: Color = Color(0xFF12101E),
    val mascotInk: Color = Color(0xFF040208),
    val mascotEdge: Color = Color(0xFFD3D9F2),
    val mascotVisor: Color = Color(0xFF0C0816),
    val mascotEyeWhite: Color = Color(0xFFF0E6FF),
    val mascotGlitch: Color = Color(0xFF8CDDF8),
    val seasonalEffect: SeasonalEffect? = null,
) {
    val surface: Color get() = card
    val surfaceElevated: Color get() = secondary
    val onPrimary: Color get() = primaryForeground
    val focusRing: Color get() = primary
}

val QzyriumDarkColors: QzyriumColors = run {
    val background = oklchColor(0.115f, 0.002f, 165f)
    val foreground = oklchColor(0.965f, 0.003f, 160f)
    val primary = oklchColor(0.76f, 0.19f, 149f)
    val border = Color.White.copy(alpha = 0.08f)
    val mutedFg = oklchColor(0.70f, 0.005f, 160f)
    val info = oklchColor(0.70f, 0.18f, 250f)
    val success = oklchColor(0.76f, 0.11f, 178f)
    val warning = oklchColor(0.80f, 0.15f, 75f)
    val destructive = oklchColor(0.70f, 0.18f, 22f)
    val globeSurface = mixColor(foreground, 0.06f, background)
    QzyriumColors(
        id = "dark",
        isDark = true,
        background = background,
        foreground = foreground,
        card = oklchColor(0.16f, 0.0035f, 165f),
        popover = oklchColor(0.17f, 0.0035f, 165f),
        primary = primary,
        primaryForeground = oklchColor(0.18f, 0.04f, 149f),
        primarySoft = primary.copy(alpha = 0.14f),
        secondary = oklchColor(0.20f, 0.004f, 165f),
        secondaryForeground = foreground,
        muted = oklchColor(0.18f, 0.003f, 165f),
        mutedForeground = mutedFg,
        accent = oklchColor(0.29f, 0.06f, 149f),
        accentForeground = oklchColor(0.88f, 0.13f, 149f),
        destructive = destructive,
        destructiveForeground = oklchColor(0.12f, 0.02f, 22f),
        success = success,
        warning = warning,
        info = info,
        border = border,
        input = Color.White.copy(alpha = 0.12f),
        ring = primary,
        sidebar = oklchColor(0.13f, 0.0025f, 165f),
        sidebarForeground = foreground,
        sidebarPrimary = primary,
        sidebarAccent = oklchColor(0.19f, 0.003f, 165f),
        sidebarAccentForeground = foreground,
        sidebarBorder = border,
        globeActive = primary,
        globeSurface = globeSurface,
        globeRoutes = normalizeGlobeRouteColors(
            candidates = baseGlobeRouteColors(isDark = true),
            globeActive = primary,
            globeSurface = globeSurface,
            isDark = true,
        ),
        logDebug = mutedFg,
        logInfo = info,
        logWarning = warning,
        logError = destructive,
        logDestination = oklchColor(0.74f, 0.14f, 240f),
        logRule = oklchColor(0.75f, 0.15f, 300f),
        logProxy = primary,
        logNode = oklchColor(0.80f, 0.14f, 65f),
        mascotFurTop = mixColor(primary, 0.06f, Color(0xFF16102A)),
        mascotFurBottom = Color(0xFF08060E),
        mascotPaws = Color(0xFF0E0A18),
        mascotTag = Color(0xFF12101E),
        mascotInk = Color(0xFF040208),
        mascotEdge = mixColor(primary, 0.65f, Color(0xFFD3D9F2)),
        mascotVisor = Color(0xFF0C0816),
        mascotEyeWhite = mixColor(primary, 0.20f, Color(0xFFF0E6FF)),
        mascotGlitch = mixColor(primary, 0.45f, Color(0xFF8CDDF8)),
    )
}

val QzyriumLightColors: QzyriumColors = run {
    val background = oklchColor(0.975f, 0.002f, 160f)
    val foreground = oklchColor(0.17f, 0.004f, 160f)
    val primary = oklchColor(0.48f, 0.19f, 149f)
    val card = oklchColor(0.995f, 0.001f, 160f)
    val border = oklchColor(0.91f, 0.003f, 160f)
    val info = oklchColor(0.60f, 0.18f, 250f)
    val success = oklchColor(0.58f, 0.11f, 178f)
    val warning = oklchColor(0.50f, 0.15f, 62f)
    val destructive = oklchColor(0.577f, 0.215f, 27f)
    val mutedFg = oklchColor(0.40f, 0.005f, 160f)
    val globeSurface = mixColor(foreground, 0.08f, background)
    QzyriumColors(
        id = "light",
        isDark = false,
        background = background,
        foreground = foreground,
        card = card,
        popover = card,
        primary = primary,
        primaryForeground = oklchColor(0.99f, 0.01f, 149f),
        primarySoft = primary.copy(alpha = 0.12f),
        secondary = oklchColor(0.95f, 0.003f, 160f),
        secondaryForeground = oklchColor(0.22f, 0.004f, 160f),
        muted = oklchColor(0.95f, 0.003f, 160f),
        mutedForeground = mutedFg,
        accent = oklchColor(0.95f, 0.03f, 149f),
        accentForeground = oklchColor(0.36f, 0.10f, 149f),
        destructive = destructive,
        destructiveForeground = oklchColor(0.99f, 0.005f, 27f),
        success = success,
        warning = warning,
        info = info,
        border = border,
        input = border,
        ring = primary,
        sidebar = oklchColor(0.985f, 0.0015f, 160f),
        sidebarForeground = foreground,
        sidebarPrimary = primary,
        sidebarAccent = oklchColor(0.935f, 0.003f, 160f),
        sidebarAccentForeground = foreground,
        sidebarBorder = border,
        globeActive = primary,
        globeSurface = globeSurface,
        globeRoutes = normalizeGlobeRouteColors(
            candidates = baseGlobeRouteColors(isDark = false),
            globeActive = primary,
            globeSurface = globeSurface,
            isDark = false,
        ),
        logDebug = mutedFg,
        logInfo = info,
        logWarning = warning,
        logError = destructive,
        logDestination = oklchColor(0.45f, 0.14f, 250f),
        logRule = oklchColor(0.50f, 0.16f, 300f),
        logProxy = primary,
        logNode = oklchColor(0.55f, 0.14f, 55f),
        mascotFurTop = mixColor(primary, 0.07f, Color(0xFFFFFFFF)),
        mascotFurBottom = mixColor(primary, 0.13f, Color(0xFFD7DFEB)),
        mascotPaws = mixColor(primary, 0.09f, Color(0xFFEEF1F8)),
        mascotTag = Color(0xFFF9FAFC),
        mascotInk = Color(0xFF222532),
        mascotEdge = mixColor(primary, 0.50f, Color(0xFF35394A)),
        mascotVisor = mixColor(primary, 0.15f, Color(0xFFC5CEDC)),
        mascotEyeWhite = mixColor(primary, 0.07f, Color(0xFFFFFFFF)),
        mascotGlitch = mixColor(primary, 0.45f, Color(0xFF547BB8)),
    )
}

fun paletteFromPack(pack: CustomThemePack): QzyriumColors {
    val base = if (pack.mode.equals("light", ignoreCase = true)) QzyriumLightColors else QzyriumDarkColors
    val isDark = base.isDark
    val backdrop = if (isDark) DEFAULT_DARK_BACKDROP else DEFAULT_LIGHT_BACKDROP
    fun get(key: String, def: Color): Color =
        pack.colors[key]?.let { parseCssColor(it, def) } ?: def

    val hasCustomBg = pack.colors.containsKey("--background")
    val bg = get("--background", base.background)
    val defaultCard = if (hasCustomBg) {
        if (isDark) mixColor(Color.White, 0.05f, bg) else mixColor(Color.White, 0.65f, bg)
    } else {
        base.card
    }
    val card = get("--card", defaultCard)
    val popover = get("--popover", card)
    val defaultSidebar = if (hasCustomBg) {
        if (isDark) mixColor(Color.Black, 0.14f, bg) else mixColor(Color.Black, 0.03f, bg)
    } else {
        base.sidebar
    }
    val sidebar = get("--sidebar", defaultSidebar)

    val rawFg = get("--foreground", base.foreground)
    val fg = ensureReadableContrast(
        ensureReadableOnSurfaces(rawFg, bg, card, 4.5f, backdrop),
        popover,
        4.5f,
        backdrop,
    )

    val rawPrimary = get("--primary", base.primary)
    val primary = ensureReadableOnSurfaces(rawPrimary, card, bg, 3.0f, backdrop)
    val primaryFg = ensureReadableContrast(get("--primary-foreground", base.primaryForeground), primary, 4.5f, backdrop)

    // Derive harmonious secondary / muted / accent / sidebarAccent from the custom palette
    // when omitted, instead of leaking the built-in emerald green tint into unrelated themes.
    val defaultSecondary = mixColor(fg, if (isDark) 0.09f else 0.05f, card)
    val secondary = get("--secondary", defaultSecondary)
    val secondaryFg = ensureReadableContrast(get("--secondary-foreground", fg), secondary, 4.5f, backdrop)

    val defaultMuted = mixColor(fg, if (isDark) 0.07f else 0.04f, card)
    val muted = get("--muted", defaultMuted)
    val mutedFg = ensureReadableOnSurfaces(get("--muted-foreground", base.mutedForeground), bg, card, 3.5f, backdrop)

    val defaultAccent = mixColor(primary, if (isDark) 0.20f else 0.12f, card)
    val accent = get("--accent", defaultAccent)
    val accentFg = ensureReadableContrast(get("--accent-foreground", primary), accent, 4.5f, backdrop)

    val destructive = ensureReadableOnSurfaces(get("--destructive", base.destructive), card, bg, 3.0f, backdrop)
    val destructiveFg = ensureReadableContrast(
        get("--destructive-foreground", base.destructiveForeground),
        destructive,
        4.5f,
        backdrop,
    )
    val success = ensureReadableOnSurfaces(get("--success", base.success), card, bg, 3.0f, backdrop)
    val warning = ensureReadableOnSurfaces(get("--warning", base.warning), card, bg, 3.0f, backdrop)
    val info = ensureReadableOnSurfaces(get("--info", base.info), card, bg, 3.0f, backdrop)

    val defaultBorder = if (hasCustomBg) {
        mixColor(fg, if (isDark) 0.14f else 0.12f, card)
    } else {
        base.border
    }
    val border = get("--border", defaultBorder)
    val input = get("--input", border)

    val sidebarFg = ensureReadableContrast(get("--sidebar-foreground", fg), sidebar, 4.5f, backdrop)
    val sidebarPrimary = ensureReadableContrast(get("--sidebar-primary", primary), sidebar, 3.0f, backdrop)
    val defaultSidebarAccent = mixColor(sidebarFg, if (isDark) 0.09f else 0.06f, sidebar)
    val sidebarAccent = get("--sidebar-accent", defaultSidebarAccent)
    val sidebarAccentFg = ensureReadableContrast(
        get("--sidebar-accent-foreground", sidebarFg),
        sidebarAccent,
        4.5f,
        backdrop,
    )
    val sidebarBorder = get("--sidebar-border", border)
    val globeSurface = mixColor(fg, if (isDark) 0.06f else 0.08f, bg)

    return base.copy(
        id = pack.id,
        background = bg,
        foreground = fg,
        card = card,
        popover = popover,
        primary = primary,
        primaryForeground = primaryFg,
        primarySoft = primary.copy(alpha = if (isDark) 0.15f else 0.12f),
        secondary = secondary,
        secondaryForeground = secondaryFg,
        muted = muted,
        mutedForeground = mutedFg,
        accent = accent,
        accentForeground = accentFg,
        destructive = destructive,
        destructiveForeground = destructiveFg,
        success = success,
        warning = warning,
        info = info,
        border = border,
        input = input,
        ring = get("--ring", primary),
        sidebar = sidebar,
        sidebarForeground = sidebarFg,
        sidebarPrimary = sidebarPrimary,
        sidebarAccent = sidebarAccent,
        sidebarAccentForeground = sidebarAccentFg,
        sidebarBorder = sidebarBorder,
        globeActive = primary,
        globeSurface = globeSurface,
        globeRoutes = normalizeGlobeRouteColors(
            candidates = baseGlobeRouteColors(isDark = isDark),
            globeActive = primary,
            globeSurface = globeSurface,
            isDark = isDark,
        ),
        logDebug = mutedFg,
        logInfo = info,
        logWarning = warning,
        logError = destructive,
        logDestination = ensureReadableContrast(base.logDestination, card, 3.0f, backdrop),
        logRule = ensureReadableContrast(base.logRule, card, 3.0f, backdrop),
        logProxy = primary,
        logNode = ensureReadableContrast(base.logNode, card, 3.0f, backdrop),
        mascotFurTop = if (isDark) mixColor(primary, 0.06f, Color(0xFF16102A)) else mixColor(primary, 0.07f, Color(0xFFFFFFFF)),
        mascotFurBottom = if (isDark) Color(0xFF08060E) else mixColor(primary, 0.13f, Color(0xFFD7DFEB)),
        mascotPaws = if (isDark) Color(0xFF0E0A18) else mixColor(primary, 0.09f, Color(0xFFEEF1F8)),
        mascotTag = if (isDark) Color(0xFF12101E) else Color(0xFFF9FAFC),
        mascotInk = if (isDark) Color(0xFF040208) else Color(0xFF222532),
        mascotEdge = if (isDark) mixColor(primary, 0.65f, Color(0xFFD3D9F2)) else mixColor(primary, 0.50f, Color(0xFF35394A)),
        mascotVisor = if (isDark) Color(0xFF0C0816) else mixColor(primary, 0.15f, Color(0xFFC5CEDC)),
        mascotEyeWhite = if (isDark) mixColor(primary, 0.20f, Color(0xFFF0E6FF)) else mixColor(primary, 0.07f, Color(0xFFFFFFFF)),
        mascotGlitch = if (isDark) mixColor(primary, 0.45f, Color(0xFF8CDDF8)) else mixColor(primary, 0.45f, Color(0xFF547BB8)),
    )
}

private fun paletteFromResolvedArgb(dto: ResolvedPaletteArgbDto): QzyriumColors {
    val isDark = !dto.mode.equals("light", ignoreCase = true)
    val primary = Color(dto.primary.toInt())
    val primarySoftAlpha = when {
        !isDark -> 0.12f
        dto.id.equals("dark", ignoreCase = true) -> 0.14f
        else -> 0.15f
    }
    val globeActive = if (dto.globeActive != 0L) Color(dto.globeActive.toInt()) else primary
    val globeSurface = Color(dto.globeSurface.toInt())
    val globeRoutes = dto.globeRoutes
        .map { Color(it.toInt()) }
        .ifEmpty {
            normalizeGlobeRouteColors(
                candidates = baseGlobeRouteColors(isDark = isDark),
                globeActive = globeActive,
                globeSurface = globeSurface,
                isDark = isDark,
            )
        }
    return QzyriumColors(
        id = dto.id,
        isDark = isDark,
        background = Color(dto.background.toInt()),
        foreground = Color(dto.foreground.toInt()),
        card = Color(dto.card.toInt()),
        popover = Color(dto.popover.toInt()),
        primary = primary,
        primaryForeground = Color(dto.primaryForeground.toInt()),
        primarySoft = primary.copy(alpha = primarySoftAlpha),
        secondary = Color(dto.secondary.toInt()),
        secondaryForeground = Color(dto.secondaryForeground.toInt()),
        muted = Color(dto.muted.toInt()),
        mutedForeground = Color(dto.mutedForeground.toInt()),
        accent = Color(dto.accent.toInt()),
        accentForeground = Color(dto.accentForeground.toInt()),
        destructive = Color(dto.destructive.toInt()),
        destructiveForeground = Color(dto.destructiveForeground.toInt()),
        success = Color(dto.success.toInt()),
        warning = Color(dto.warning.toInt()),
        info = Color(dto.info.toInt()),
        border = Color(dto.border.toInt()),
        input = Color(dto.input.toInt()),
        ring = Color(dto.ring.toInt()),
        sidebar = Color(dto.sidebar.toInt()),
        sidebarForeground = Color(dto.sidebarForeground.toInt()),
        sidebarPrimary = Color(dto.sidebarPrimary.toInt()),
        sidebarAccent = Color(dto.sidebarAccent.toInt()),
        sidebarAccentForeground = Color(dto.sidebarAccentForeground.toInt()),
        sidebarBorder = Color(dto.sidebarBorder.toInt()),
        globeActive = globeActive,
        globeSurface = globeSurface,
        globeRoutes = globeRoutes,
        logDebug = Color(dto.logDebug.toInt()),
        logInfo = Color(dto.logInfo.toInt()),
        logWarning = Color(dto.logWarning.toInt()),
        logError = Color(dto.logError.toInt()),
        logDestination = Color(dto.logDestination.toInt()),
        logRule = Color(dto.logRule.toInt()),
        logProxy = Color(dto.logProxy.toInt()),
        logNode = Color(dto.logNode.toInt()),
        mascotFurTop = if (dto.mascotFurTop != 0L) Color(dto.mascotFurTop.toInt()) else if (isDark) mixColor(primary, 0.06f, Color(0xFF16102A)) else mixColor(primary, 0.07f, Color(0xFFFFFFFF)),
        mascotFurBottom = if (dto.mascotFurBottom != 0L) Color(dto.mascotFurBottom.toInt()) else if (isDark) Color(0xFF08060E) else mixColor(primary, 0.13f, Color(0xFFD7DFEB)),
        mascotPaws = if (dto.mascotPaws != 0L) Color(dto.mascotPaws.toInt()) else if (isDark) Color(0xFF0E0A18) else mixColor(primary, 0.09f, Color(0xFFEEF1F8)),
        mascotTag = if (dto.mascotTag != 0L) Color(dto.mascotTag.toInt()) else if (isDark) Color(0xFF12101E) else Color(0xFFF9FAFC),
        mascotInk = if (dto.mascotInk != 0L) Color(dto.mascotInk.toInt()) else if (isDark) Color(0xFF040208) else Color(0xFF222532),
        mascotEdge = if (dto.mascotEdge != 0L) Color(dto.mascotEdge.toInt()) else if (isDark) mixColor(primary, 0.65f, Color(0xFFD3D9F2)) else mixColor(primary, 0.50f, Color(0xFF35394A)),
        mascotVisor = if (dto.mascotVisor != 0L) Color(dto.mascotVisor.toInt()) else if (isDark) Color(0xFF0C0816) else mixColor(primary, 0.15f, Color(0xFFC5CEDC)),
        mascotEyeWhite = if (dto.mascotEyeWhite != 0L) Color(dto.mascotEyeWhite.toInt()) else if (isDark) mixColor(primary, 0.20f, Color(0xFFF0E6FF)) else mixColor(primary, 0.07f, Color(0xFFFFFFFF)),
        mascotGlitch = if (dto.mascotGlitch != 0L) Color(dto.mascotGlitch.toInt()) else if (isDark) mixColor(primary, 0.45f, Color(0xFF8CDDF8)) else mixColor(primary, 0.45f, Color(0xFF547BB8)),
        seasonalEffect = SeasonalEffect.fromWire(dto.seasonalEffect),
    )
}

fun resolveQzyriumPalette(
    activeThemeId: String,
    fallbackPreference: ThemePreference,
    systemDark: Boolean,
    customThemes: List<CustomThemePack>,
    useDynamicTheme: Boolean = false,
    dynamicSystemPalette: QzyriumColors? = null,
    seasonalThemes: Boolean = false,
    seasonalDate: MonthDay? = null,
): QzyriumColors {
    if (seasonalThemes) {
        val seasonal = activeSeasonalThemeOn(seasonalDate ?: MonthDay.today())
        if (seasonal != null) {
            if (NativeCore.isLoaded) {
                NativeCore.safeResolveThemePalette(
                    preference = seasonal.id,
                    isSystemDark = systemDark,
                    customPackJson = "",
                )?.takeIf { it.id.equals(seasonal.id, ignoreCase = true) }?.let { dto ->
                    return paletteFromResolvedArgb(dto).copy(seasonalEffect = seasonal.effect)
                }
            }
            return paletteFromPack(seasonal.pack).copy(seasonalEffect = seasonal.effect)
        }
    }
    if (useDynamicTheme && dynamicSystemPalette != null) {
        return dynamicSystemPalette
    }
    val id = activeThemeId.ifBlank {
        when (fallbackPreference) {
            ThemePreference.LIGHT -> "light"
            ThemePreference.SYSTEM -> "system"
            ThemePreference.DARK -> "dark"
        }
    }
    if (NativeCore.isLoaded) {
        val pack = when (id.lowercase()) {
            "system", "light", "dark" -> null
            else -> customThemes.firstOrNull { it.id == id }
        }
        val customPackJson = pack?.let {
            runCatching { JsonFormats.Default.encodeToString(CustomThemePack.serializer(), it) }.getOrNull()
        }.orEmpty()
        NativeCore.safeResolveThemePalette(
            preference = id,
            isSystemDark = systemDark,
            customPackJson = customPackJson,
        )?.let { return paletteFromResolvedArgb(it) }
    }
    return when (id.lowercase()) {
        "system" -> if (systemDark) QzyriumDarkColors else QzyriumLightColors
        "light" -> QzyriumLightColors
        "dark" -> QzyriumDarkColors
        else -> {
            val seasonal = seasonalThemeById(id)
            if (seasonal != null) {
                paletteFromPack(seasonal.pack).copy(seasonalEffect = seasonal.effect)
            } else {
                val pack = customThemes.firstOrNull { it.id == id }
                if (pack != null) paletteFromPack(pack) else QzyriumDarkColors
            }
        }
    }
}

val LocalQzyriumColors = staticCompositionLocalOf { QzyriumDarkColors }
val LocalDeviceClass = staticCompositionLocalOf { UiDeviceClass.PHONE }
val LocalIsRussian = staticCompositionLocalOf { true }
val LocalLocalizedResources = staticCompositionLocalOf<Resources> {
    error("LocalLocalizedResources not provided")
}

fun detectDeviceClass(
    context: Context,
    smallestScreenWidthDp: Int,
    screenWidthDp: Int = smallestScreenWidthDp,
): UiDeviceClass {
    val uiModeManager = context.getSystemService(Context.UI_MODE_SERVICE) as? UiModeManager
    val isTvMode = uiModeManager?.currentModeType == Configuration.UI_MODE_TYPE_TELEVISION
    val hasLeanback = context.packageManager.hasSystemFeature(PackageManager.FEATURE_LEANBACK)
    val hasTouch = context.packageManager.hasSystemFeature(PackageManager.FEATURE_TOUCHSCREEN)
    if (isTvMode || (hasLeanback && !hasTouch)) {
        return UiDeviceClass.TV
    }
    return if (smallestScreenWidthDp >= 600 || screenWidthDp >= 600) UiDeviceClass.TABLET else UiDeviceClass.PHONE
}

@Composable
fun QzyriumTheme(
    activeThemeId: String,
    preference: ThemePreference,
    customThemes: List<CustomThemePack>,
    language: String,
    useDynamicTheme: Boolean = false,
    seasonalThemes: Boolean = true,
    content: @Composable () -> Unit,
) {
    val context = LocalContext.current
    val config = LocalConfiguration.current
    val systemDark = isSystemInDarkTheme()
    val dynamicPalette = remember(useDynamicTheme, systemDark, context, config.uiMode) {
        if (useDynamicTheme) resolveAndroidDynamicTheme(context, systemDark) else null
    }
    val palette = remember(
        activeThemeId,
        preference,
        systemDark,
        customThemes,
        useDynamicTheme,
        dynamicPalette,
        seasonalThemes,
    ) {
        resolveQzyriumPalette(
            activeThemeId = activeThemeId,
            fallbackPreference = preference,
            systemDark = systemDark,
            customThemes = customThemes,
            useDynamicTheme = useDynamicTheme,
            dynamicSystemPalette = dynamicPalette,
            seasonalThemes = seasonalThemes,
        )
    }
    val colorScheme = remember(palette) {
        if (palette.isDark) {
            darkColorScheme(
                primary = palette.primary,
                onPrimary = palette.primaryForeground,
                inversePrimary = palette.primary,
                secondary = palette.secondary,
                onSecondary = palette.secondaryForeground,
                background = palette.background,
                onBackground = palette.foreground,
                surface = palette.card,
                onSurface = palette.foreground,
                inverseSurface = palette.popover,
                inverseOnSurface = palette.foreground,
                surfaceVariant = palette.muted,
                onSurfaceVariant = palette.mutedForeground,
                outline = palette.border,
                error = palette.destructive,
                onError = palette.destructiveForeground,
            )
        } else {
            lightColorScheme(
                primary = palette.primary,
                onPrimary = palette.primaryForeground,
                inversePrimary = palette.primary,
                secondary = palette.secondary,
                onSecondary = palette.secondaryForeground,
                background = palette.background,
                onBackground = palette.foreground,
                surface = palette.card,
                onSurface = palette.foreground,
                inverseSurface = palette.popover,
                inverseOnSurface = palette.foreground,
                surfaceVariant = palette.muted,
                onSurfaceVariant = palette.mutedForeground,
                outline = palette.border,
                error = palette.destructive,
                onError = palette.destructiveForeground,
            )
        }
    }

    val view = LocalView.current
    val deviceClass = remember(context, config.smallestScreenWidthDp, config.screenWidthDp) {
        detectDeviceClass(context, config.smallestScreenWidthDp, config.screenWidthDp)
    }
    val isRu = language.startsWith("ru", ignoreCase = true)
    val localizedResources = remember(context, isRu) {
        localizedContext(context, if (isRu) "ru" else "en").resources
    }

    if (!view.isInEditMode) {
        LaunchedEffect(view, palette.isDark) {
            val window = (context as? Activity)?.window ?: return@LaunchedEffect
            val ctrl = WindowCompat.getInsetsController(window, view)
            ctrl.isAppearanceLightStatusBars = !palette.isDark
            ctrl.isAppearanceLightNavigationBars = !palette.isDark
        }
    }

    CompositionLocalProvider(
        LocalQzyriumColors provides palette,
        LocalDeviceClass provides deviceClass,
        LocalIsRussian provides isRu,
        LocalLocalizedResources provides localizedResources,
    ) {
        MaterialTheme(
            colorScheme = colorScheme,
            typography = QzyriumTypography,
            content = content,
        )
    }
}

@Composable
fun resStr(@StringRes id: Int, vararg args: Any): String {
    val res = LocalLocalizedResources.current
    return if (args.isEmpty()) res.getString(id) else res.getString(id, *args)
}

@Composable
fun resPlural(@PluralsRes id: Int, count: Int, vararg args: Any): String {
    val res = LocalLocalizedResources.current
    return if (args.isEmpty()) res.getQuantityString(id, count) else res.getQuantityString(id, count, *args)
}

enum class VpnStatusStyle {
    DASHBOARD,
    DASHBOARD_COMPACT,
    TV_HERO,
    SIDEBAR,
    TOP_BAR,
}

@Immutable
data class VpnStatusPresentation(
    val label: String,
    val color: Color,
)

@Composable
fun vpnStatusPresentation(
    state: VpnConnectionState,
    style: VpnStatusStyle = VpnStatusStyle.DASHBOARD,
    enableTun: Boolean = true,
    errorMessage: String? = null,
): VpnStatusPresentation {
    val c = LocalQzyriumColors.current
    val isRu = LocalIsRussian.current
    val color = when (state) {
        VpnConnectionState.CONNECTED, VpnConnectionState.CONNECTING -> c.primary
        VpnConnectionState.ERROR -> c.destructive
        VpnConnectionState.DISCONNECTED -> c.mutedForeground
    }
    val label = when (state) {
        VpnConnectionState.CONNECTED -> when (style) {
            VpnStatusStyle.SIDEBAR -> if (enableTun) resStr(R.string.qzyrium_theme_tun_mode) else resStr(R.string.qzyrium_theme_vpn_on)
            VpnStatusStyle.TOP_BAR -> if (enableTun) "TUN" else "VPN"
            VpnStatusStyle.TV_HERO -> resStr(R.string.qzyrium_theme_connected)
            VpnStatusStyle.DASHBOARD, VpnStatusStyle.DASHBOARD_COMPACT -> resStr(R.string.qzyrium_theme_connected_2)
        }
        VpnConnectionState.CONNECTING -> when (style) {
            VpnStatusStyle.SIDEBAR, VpnStatusStyle.TOP_BAR -> resStr(R.string.qzyrium_theme_starting)
            VpnStatusStyle.TV_HERO -> resStr(R.string.qzyrium_theme_connecting)
            VpnStatusStyle.DASHBOARD, VpnStatusStyle.DASHBOARD_COMPACT -> resStr(R.string.qzyrium_theme_please_wait)
        }
        VpnConnectionState.ERROR -> when (style) {
            VpnStatusStyle.DASHBOARD, VpnStatusStyle.TV_HERO ->
                errorMessage?.let { NativeCore.localizeCoreError(it, isRu) }
                    ?: resStr(R.string.qzyrium_theme_connection_error)
            VpnStatusStyle.DASHBOARD_COMPACT, VpnStatusStyle.SIDEBAR, VpnStatusStyle.TOP_BAR ->
                resStr(R.string.common_error)
        }
        VpnConnectionState.DISCONNECTED -> when (style) {
            VpnStatusStyle.TOP_BAR -> resStr(R.string.qzyrium_theme_offline)
            else -> resStr(R.string.qzyrium_theme_disconnected)
        }
    }
    return VpnStatusPresentation(label = label, color = color)
}
