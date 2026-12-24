package com.qzyrium.vpn.ui.theme

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.compositeOver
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

internal val DEFAULT_DARK_BACKDROP = Color(0xFF14171A)
internal val DEFAULT_LIGHT_BACKDROP = Color(0xFFF6F7F9)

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

