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
import androidx.compose.ui.graphics.compositeOver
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
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.atan2
import kotlin.math.cbrt
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow
import kotlin.math.sin
import kotlin.math.sqrt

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
 * Exact OKLCH -> sRGB conversion ported 1-to-1 from `crates/qzyrium-gpui/src/theme.rs`.
 */
fun oklchColor(l: Float, c: Float, hDeg: Float, alpha: Float = 1f): Color {
    val hRad = hDeg * (PI / 180.0)
    val a = c * cos(hRad).toFloat()
    val b = c * sin(hRad).toFloat()

    val l_ = l + 0.39633778f * a + 0.21580376f * b
    val m_ = l - 0.105561346f * a - 0.06385417f * b
    val s_ = l - 0.08948418f * a - 1.2914855f * b

    val l3 = l_ * l_ * l_
    val m3 = m_ * m_ * m_
    val s3 = s_ * s_ * s_

    val linR = 4.0767417f * l3 - 3.3077116f * m3 + 0.23096994f * s3
    val linG = -1.268438f * l3 + 2.6097574f * m3 - 0.34131938f * s3
    val linB = -0.0041960863f * l3 - 0.7034186f * m3 + 1.7076147f * s3

    fun toSrgb(v: Float): Float {
        val x = v.coerceIn(0f, 1f)
        return if (x <= 0.0031308f) {
            12.92f * x
        } else {
            (1.055f * x.toDouble().pow(1.0 / 2.4).toFloat() - 0.055f).coerceIn(0f, 1f)
        }
    }

    return Color(
        red = toSrgb(linR),
        green = toSrgb(linG),
        blue = toSrgb(linB),
        alpha = alpha.coerceIn(0f, 1f),
    )
}

internal val GLOBE_ROUTE_BASE_HUES: FloatArray = floatArrayOf(
    149f, 210f, 38f, 285f, 345f, 180f, 82f, 250f, 15f, 315f, 120f, 200f,
)

private val DARK_BASE_GLOBE_ROUTE_COLORS: List<Color> by lazy {
    GLOBE_ROUTE_BASE_HUES.map { hue -> oklchColor(0.76f, 0.17f, hue, 1f) }
}

private val LIGHT_BASE_GLOBE_ROUTE_COLORS: List<Color> by lazy {
    GLOBE_ROUTE_BASE_HUES.map { hue -> oklchColor(0.56f, 0.17f, hue, 1f) }
}

fun baseGlobeRouteColors(isDark: Boolean): List<Color> =
    if (isDark) DARK_BASE_GLOBE_ROUTE_COLORS else LIGHT_BASE_GLOBE_ROUTE_COLORS

/**
 * Convert sRGB [Color] to OKLab (L, a, b), matching `crates/qzyrium-core/src/themes/palette.rs`.
 */
fun colorToOklab(color: Color): Triple<Float, Float, Float> {
    fun toLin(c: Float): Float {
        val x = c.coerceIn(0f, 1f)
        return if (x <= 0.04045f) {
            x / 12.92f
        } else {
            ((x + 0.055f) / 1.055f).toDouble().pow(2.4).toFloat()
        }
    }
    val r = toLin(color.red)
    val g = toLin(color.green)
    val b = toLin(color.blue)

    val l = cbrt(0.41222146f * r + 0.53633255f * g + 0.051445995f * b)
    val m = cbrt(0.2119035f * r + 0.6806995f * g + 0.10739696f * b)
    val s = cbrt(0.08830246f * r + 0.28171885f * g + 0.6299787f * b)

    val bigL = 0.21045426f * l + 0.7936178f * m - 0.004072047f * s
    val labA = 1.9779985f * l - 2.4285922f * m + 0.4505937f * s
    val labB = 0.025904037f * l + 0.78277177f * m - 0.80867577f * s
    return Triple(bigL, labA, labB)
}

/**
 * Convert sRGB [Color] to OKLCH (L, C, H_deg) with H_deg in [0, 360).
 */
fun colorToOklch(color: Color): Triple<Float, Float, Float> {
    val (l, a, b) = colorToOklab(color)
    val c = hypot(a, b)
    val deg = atan2(b, a) * (180.0 / PI).toFloat()
    val h = ((deg % 360f) + 360f) % 360f
    return Triple(l, c, h)
}

fun oklabDistance(a: Color, b: Color): Float {
    val (l1, a1, b1) = colorToOklab(a)
    val (l2, a2, b2) = colorToOklab(b)
    val dl = l1 - l2
    val da = a1 - a2
    val db = b1 - b2
    return sqrt(dl * dl + da * da + db * db)
}

internal fun hueDistanceDeg(h1: Float, h2: Float): Float {
    val d = ((h1 - h2) % 360f + 360f) % 360f
    return min(d, 360f - d)
}

/**
 * Filter out candidate globe tunnel colors that could blend into the theme's globe colors
 * (`globeActive`, active land dots, and effective `globeSurface`).
 * Mirrors `qzyrium_core::themes::palette::normalize_globe_route_colors`.
 */
fun normalizeGlobeRouteColors(
    candidates: List<Color>,
    globeActive: Color,
    globeSurface: Color,
    isDark: Boolean,
): List<Color> {
    val minChromaticC = 0.04f
    val minActiveHueDiffDeg = 36f
    val minActiveOklabDist = 0.13f
    val minSurfaceOklabDist = 0.20f
    val minSurfaceContrast = 2.0f
    val minSurfaceChromaticC = 0.05f
    val minSurfaceHueDiffDeg = 32f
    val minTintedSurfaceContrast = 3.5f

    val effectiveSurface = if (isDark) mixColor(globeSurface, 0.92f, Color.Black) else globeSurface
    val activeDot = mixColor(globeActive, if (isDark) 0.84f else 0.71f, effectiveSurface)

    val (_, actC, actH) = colorToOklch(globeActive)
    val (_, dotC, dotH) = colorToOklch(activeDot)
    val (_, surfC, surfH) = colorToOklch(effectiveSurface)

    val filtered = ArrayList<Color>(candidates.size)
    for (cand in candidates) {
        val (_, candC, candH) = colorToOklch(cand)
        val hueClashesActive = candC >= minChromaticC && (
            (actC >= minChromaticC && hueDistanceDeg(candH, actH) < minActiveHueDiffDeg) ||
                (dotC >= minChromaticC && hueDistanceDeg(candH, dotH) < minActiveHueDiffDeg)
            )
        val tooCloseActive = oklabDistance(cand, globeActive) < minActiveOklabDist ||
            oklabDistance(cand, activeDot) < minActiveOklabDist
        val surfContrast = contrastRatio(cand, effectiveSurface)
        val tooCloseSurface = oklabDistance(cand, effectiveSurface) < minSurfaceOklabDist ||
            surfContrast < minSurfaceContrast ||
            (
                candC >= minChromaticC &&
                    surfC >= minSurfaceChromaticC &&
                    hueDistanceDeg(candH, surfH) < minSurfaceHueDiffDeg &&
                    surfContrast < minTintedSurfaceContrast
                )
        if (!hueClashesActive && !tooCloseActive && !tooCloseSurface) {
            filtered.add(cand)
        }
    }

    if (filtered.isEmpty() && candidates.isNotEmpty()) {
        return candidates
            .map { cand ->
                val (_, candC, candH) = colorToOklch(cand)
                val minDist = min(
                    min(oklabDistance(cand, globeActive), oklabDistance(cand, activeDot)),
                    oklabDistance(cand, effectiveSurface),
                )
                val hueBonus = if (actC >= minChromaticC && candC >= minChromaticC) {
                    0.25f * (hueDistanceDeg(candH, actH) / 180f)
                } else {
                    0f
                }
                Pair(minDist + hueBonus, cand)
            }
            .sortedByDescending { it.first }
            .take(4)
            .map { (_, c) ->
                if (contrastRatio(c, effectiveSurface) < minSurfaceContrast) {
                    ensureReadableContrast(c, effectiveSurface, 2.5f)
                } else {
                    c
                }
            }
    }

    return filtered
}

fun mixColor(c1: Color, weight1: Float, c2: Color): Color {
    val w1 = weight1.coerceIn(0f, 1f)
    val w2 = 1f - w1
    return Color(
        red = c1.red * w1 + c2.red * w2,
        green = c1.green * w1 + c2.green * w2,
        blue = c1.blue * w1 + c2.blue * w2,
        alpha = c1.alpha * w1 + c2.alpha * w2,
    )
}

/**
 * Subtle hairline border for cards/dialogs that never crushes already-translucent dark borders
 * (mirrors `crates/qzyrium-gpui/src/components/mod.rs::card_border_color`).
 */
fun cardBorderColor(c: QzyriumColors): Color =
    if (c.border.alpha < 0.5f) {
        c.border
    } else {
        c.border.copy(alpha = if (c.isDark) 0.55f else 0.72f)
    }

/**
 * Quiet hairline divider between rows and sections with consistent visibility across dark and light themes.
 */
fun dividerColor(c: QzyriumColors): Color =
    c.foreground.copy(alpha = if (c.isDark) 0.09f else 0.08f)

/**
 * Interactive tonal surface fill (select triggers, action pills, secondary buttons, switches)
 * guaranteed to separate clearly from `c.card` on dark, OLED, and light themes.
 */
fun tonalControlBg(c: QzyriumColors): Color {
    val base = mixColor(c.secondary, 0.70f, c.card)
    return mixColor(c.foreground, if (c.isDark) 0.075f else 0.055f, base)
}

/**
 * Soft nested surface well inside cards/dialogs (details sections, service check rows, info banners).
 */
fun tonalWellBg(c: QzyriumColors): Color =
    mixColor(c.foreground, if (c.isDark) 0.055f else 0.050f, c.card)

/**
 * Recessed track background for segmented controls that stays distinct on both `c.background` and `c.card`.
 */
fun tonalTrackBg(c: QzyriumColors): Color =
    mixColor(c.foreground, if (c.isDark) 0.025f else 0.095f, c.card)

/**
 * Elevated active pill background inside segmented controls.
 */
fun tonalThumbBg(c: QzyriumColors): Color =
    if (c.isDark) mixColor(c.foreground, 0.11f, c.card) else c.card

/**
 * Harmonized phone bottom navigation bar surface blending `card` and `sidebar`
 * so the bottom chrome transitions smoothly across all themes (including Material You dark).
 */
fun phoneBottomBarBg(c: QzyriumColors): Color =
    if (c.isDark) mixColor(c.card, 0.45f, c.sidebar) else mixColor(c.card, 0.70f, c.sidebar)

private fun relativeLuminance(c: Color): Float {
    fun lin(ch: Float): Float =
        if (ch <= 0.03928f) ch / 12.92f else ((ch + 0.055f) / 1.055f).toDouble().pow(2.4).toFloat()
    return 0.2126f * lin(c.red) + 0.7152f * lin(c.green) + 0.0722f * lin(c.blue)
}

private val DEFAULT_DARK_BACKDROP = Color(0xFF14171A)
private val DEFAULT_LIGHT_BACKDROP = Color(0xFFF6F7F9)

internal fun contrastRatio(
    fg: Color,
    bg: Color,
    backdrop: Color = DEFAULT_DARK_BACKDROP,
): Float {
    val opaqueBg = if (bg.alpha < 0.999f) {
        bg.compositeOver(backdrop)
    } else {
        bg
    }
    val opaqueFg = if (fg.alpha < 0.999f) fg.compositeOver(opaqueBg) else fg
    val la = relativeLuminance(opaqueFg)
    val lb = relativeLuminance(opaqueBg)
    val hi = max(la, lb)
    val lo = min(la, lb)
    return (hi + 0.05f) / (lo + 0.05f)
}

fun ensureReadableContrast(
    fg: Color,
    bg: Color,
    minRatio: Float,
    backdrop: Color = DEFAULT_DARK_BACKDROP,
): Color {
    if (contrastRatio(fg, bg, backdrop) >= minRatio) return fg
    val lightTarget = Color(0.97f, 0.98f, 0.98f, 1f)
    val darkTarget = Color(0.07f, 0.09f, 0.08f, 1f)
    // Pick whichever extreme actually gives higher WCAG contrast against `bg`
    // (true luminance crossover is ~0.179, not 0.5).
    val target = if (contrastRatio(lightTarget, bg, backdrop) >= contrastRatio(darkTarget, bg, backdrop)) {
        lightTarget
    } else {
        darkTarget
    }
    for (step in 1..20) {
        val candidate = mixColor(target, step * 0.05f, fg)
        if (contrastRatio(candidate, bg, backdrop) >= minRatio) return candidate
    }
    return target
}

/**
 * Adjust `fg` just enough so it satisfies `minRatio` WCAG contrast on BOTH `bg1` and `bg2`.
 */
fun ensureReadableOnSurfaces(
    fg: Color,
    bg1: Color,
    bg2: Color,
    minRatio: Float,
    backdrop: Color = DEFAULT_DARK_BACKDROP,
): Color {
    if (contrastRatio(fg, bg1, backdrop) >= minRatio && contrastRatio(fg, bg2, backdrop) >= minRatio) return fg
    val lightTarget = Color(0.97f, 0.98f, 0.98f, 1f)
    val darkTarget = Color(0.07f, 0.09f, 0.08f, 1f)
    val lightMin = min(contrastRatio(lightTarget, bg1, backdrop), contrastRatio(lightTarget, bg2, backdrop))
    val darkMin = min(contrastRatio(darkTarget, bg1, backdrop), contrastRatio(darkTarget, bg2, backdrop))
    val target = if (lightMin >= darkMin) lightTarget else darkTarget
    for (step in 1..20) {
        val candidate = mixColor(target, step * 0.05f, fg)
        if (contrastRatio(candidate, bg1, backdrop) >= minRatio && contrastRatio(candidate, bg2, backdrop) >= minRatio) {
            return candidate
        }
    }
    return target
}

/**
 * Full CSS color parser ported 1-to-1 from `crates/qzyrium-gpui/src/theme.rs`:
 * supports `#rgb`, `#rrggbb`, `#rrggbbaa`, `oklch(...)`, `rgb(...)`, `rgba(...)`, `hsl(...)`, `hsla(...)`.
 */
private val WHITESPACE_REGEX = Regex("\\s+")
private val COMMA_OR_SPACE_REGEX = Regex("[,\\s]+")

private fun parseCssAlpha(token: String?): Float {
    if (token.isNullOrBlank()) return 1f
    val raw = if (token.endsWith("%")) {
        token.dropLast(1).toFloatOrNull()?.div(100f)
    } else {
        token.toFloatOrNull()
    }
    return (raw ?: 1f).coerceIn(0f, 1f)
}

fun parseCssColor(raw: String, fallback: Color): Color {
    val s = raw.trim()
    if (s.startsWith("#")) {
        val hex = s.removePrefix("#")
        return runCatching {
            when (hex.length) {
                3 -> Color(
                    red = hex.substring(0, 1).toInt(16) / 15f,
                    green = hex.substring(1, 2).toInt(16) / 15f,
                    blue = hex.substring(2, 3).toInt(16) / 15f,
                    alpha = 1f,
                )
                6 -> Color(
                    red = hex.substring(0, 2).toInt(16) / 255f,
                    green = hex.substring(2, 4).toInt(16) / 255f,
                    blue = hex.substring(4, 6).toInt(16) / 255f,
                    alpha = 1f,
                )
                8 -> Color(
                    red = hex.substring(0, 2).toInt(16) / 255f,
                    green = hex.substring(2, 4).toInt(16) / 255f,
                    blue = hex.substring(4, 6).toInt(16) / 255f,
                    alpha = hex.substring(6, 8).toInt(16) / 255f,
                )
                else -> fallback
            }
        }.getOrDefault(fallback)
    }
    if (s.startsWith("oklch(", ignoreCase = true) && s.endsWith(")")) {
        val inner = s.substring(6, s.length - 1)
        val parts = inner.split("/", limit = 2)
        val nums = parts[0].trim().split(WHITESPACE_REGEX).mapNotNull { t ->
            when {
                t.endsWith("%") -> t.dropLast(1).toFloatOrNull()?.div(100f)
                t.endsWith("deg", ignoreCase = true) -> t.dropLast(3).toFloatOrNull()
                else -> t.toFloatOrNull()
            }
        }
        if (nums.size >= 3) {
            val alpha = parseCssAlpha(parts.getOrNull(1)?.trim())
            return oklchColor(nums[0], nums[1], nums[2], alpha)
        }
    }
    if ((s.startsWith("rgba(", ignoreCase = true) || s.startsWith("rgb(", ignoreCase = true)) && s.endsWith(")")) {
        val inner = s.substringAfter("(").dropLast(1)
        val tokens = inner.replace("/", ",").split(COMMA_OR_SPACE_REGEX).filter { it.isNotBlank() }
        if (tokens.size >= 3) {
            fun parseChannel(t: String): Float? = if (t.endsWith("%")) {
                t.dropLast(1).toFloatOrNull()?.div(100f)
            } else {
                t.toFloatOrNull()?.div(255f)
            }
            val r = parseChannel(tokens[0])
            val g = parseChannel(tokens[1])
            val b = parseChannel(tokens[2])
            if (r != null && g != null && b != null) {
                return Color(
                    red = r.coerceIn(0f, 1f),
                    green = g.coerceIn(0f, 1f),
                    blue = b.coerceIn(0f, 1f),
                    alpha = parseCssAlpha(tokens.getOrNull(3)),
                )
            }
        }
    }
    if ((s.startsWith("hsla(", ignoreCase = true) || s.startsWith("hsl(", ignoreCase = true)) && s.endsWith(")")) {
        val inner = s.substringAfter("(").dropLast(1)
        val tokens = inner.replace("/", ",").split(COMMA_OR_SPACE_REGEX).filter { it.isNotBlank() }
        if (tokens.size >= 3) {
            val hRaw = tokens[0].removeSuffix("deg").toFloatOrNull()
            val sRaw = tokens[1].removeSuffix("%").toFloatOrNull()
            val lRaw = tokens[2].removeSuffix("%").toFloatOrNull()
            if (hRaw != null && sRaw != null && lRaw != null) {
                val h = ((hRaw % 360f) + 360f) % 360f
                val sat = (sRaw / 100f).coerceIn(0f, 1f)
                val l = (lRaw / 100f).coerceIn(0f, 1f)
                val a = parseCssAlpha(tokens.getOrNull(3))
                val c = (1f - abs(2f * l - 1f)) * sat
                val x = c * (1f - abs((h / 60f) % 2f - 1f))
                val m = l - c / 2f
                val (r1, g1, b1) = when {
                    h < 60f -> Triple(c, x, 0f)
                    h < 120f -> Triple(x, c, 0f)
                    h < 180f -> Triple(0f, c, x)
                    h < 240f -> Triple(0f, x, c)
                    h < 300f -> Triple(x, 0f, c)
                    else -> Triple(c, 0f, x)
                }
                return Color(
                    red = (r1 + m).coerceIn(0f, 1f),
                    green = (g1 + m).coerceIn(0f, 1f),
                    blue = (b1 + m).coerceIn(0f, 1f),
                    alpha = a,
                )
            }
        }
    }
    return fallback
}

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
    )
}

fun resolveQzyriumPalette(
    activeThemeId: String,
    fallbackPreference: ThemePreference,
    systemDark: Boolean,
    customThemes: List<CustomThemePack>,
    useDynamicTheme: Boolean = false,
    dynamicSystemPalette: QzyriumColors? = null,
): QzyriumColors {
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
            val pack = customThemes.firstOrNull { it.id == id }
            if (pack != null) paletteFromPack(pack) else QzyriumDarkColors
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
    content: @Composable () -> Unit,
) {
    val context = LocalContext.current
    val config = LocalConfiguration.current
    val systemDark = isSystemInDarkTheme()
    val dynamicPalette = remember(useDynamicTheme, systemDark, context, config) {
        if (useDynamicTheme) resolveAndroidDynamicTheme(context, systemDark) else null
    }
    val palette = remember(activeThemeId, preference, systemDark, customThemes, useDynamicTheme, dynamicPalette) {
        resolveQzyriumPalette(
            activeThemeId = activeThemeId,
            fallbackPreference = preference,
            systemDark = systemDark,
            customThemes = customThemes,
            useDynamicTheme = useDynamicTheme,
            dynamicSystemPalette = dynamicPalette,
        )
    }
    val colorScheme = remember(palette) {
        if (palette.isDark) {
            darkColorScheme(
                primary = palette.primary,
                onPrimary = palette.primaryForeground,
                secondary = palette.secondary,
                onSecondary = palette.secondaryForeground,
                background = palette.background,
                onBackground = palette.foreground,
                surface = palette.card,
                onSurface = palette.foreground,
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
                secondary = palette.secondary,
                onSecondary = palette.secondaryForeground,
                background = palette.background,
                onBackground = palette.foreground,
                surface = palette.card,
                onSurface = palette.foreground,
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

@Composable
fun tr(ru: String, en: String): String = if (LocalIsRussian.current) ru else en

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
