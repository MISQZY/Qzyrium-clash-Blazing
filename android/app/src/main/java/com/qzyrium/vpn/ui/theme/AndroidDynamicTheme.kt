package com.qzyrium.vpn.ui.theme

import android.content.Context
import android.os.Build
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.ui.graphics.Color
import com.qzyrium.vpn.data.CustomThemePack
import java.util.Locale

const val ANDROID_DYNAMIC_THEME_ID = "android-dynamic"

fun isDynamicSystemThemeSupported(): Boolean =
    Build.VERSION.SDK_INT >= Build.VERSION_CODES.S

internal fun Color.toCssHex(): String {
    val r = (red * 255f + 0.5f).toInt().coerceIn(0, 255)
    val g = (green * 255f + 0.5f).toInt().coerceIn(0, 255)
    val b = (blue * 255f + 0.5f).toInt().coerceIn(0, 255)
    val a = (alpha * 255f + 0.5f).toInt().coerceIn(0, 255)
    return if (a >= 255) {
        String.format(Locale.US, "#%02x%02x%02x", r, g, b)
    } else {
        String.format(Locale.US, "#%02x%02x%02x%02x", r, g, b, a)
    }
}

/**
 * Converts a Material 3 Android [ColorScheme] into Qzyrium's [CustomThemePack] CSS-token format.
 * Leaves `--success`, `--warning`, and `--info` unset so Qzyrium's readable status tokens apply.
 */
fun androidColorSchemeToThemePack(scheme: ColorScheme, isDark: Boolean): CustomThemePack {
    val bg: Color
    val card: Color
    val popover: Color
    val sidebar: Color
    val secondary: Color
    val muted: Color
    val accent: Color
    val border: Color
    val input: Color

    if (isDark) {
        bg = scheme.surface
        card = if (scheme.surfaceContainerLow != bg) {
            scheme.surfaceContainerLow
        } else {
            mixColor(Color.White, 0.05f, bg)
        }
        popover = scheme.surfaceContainerHigh
        sidebar = scheme.surfaceContainerLowest
        secondary = scheme.surfaceContainerHigh
        muted = scheme.surfaceContainer
        accent = mixColor(scheme.primaryContainer, 0.72f, card)
        border = scheme.outlineVariant.copy(alpha = 0.45f)
        input = scheme.outline.copy(alpha = 0.35f)
    } else {
        bg = scheme.surfaceContainerLow
        card = scheme.surfaceContainerLowest
        popover = scheme.surfaceContainerLowest
        sidebar = scheme.surfaceContainer
        secondary = scheme.surfaceContainerHigh
        muted = scheme.surfaceContainer
        accent = scheme.primaryContainer
        border = scheme.outlineVariant.copy(alpha = 0.75f)
        input = scheme.outline.copy(alpha = 0.45f)
    }

    val tokens = linkedMapOf(
        "--background" to bg.toCssHex(),
        "--foreground" to scheme.onSurface.toCssHex(),
        "--card" to card.toCssHex(),
        "--popover" to popover.toCssHex(),
        "--primary" to scheme.primary.toCssHex(),
        "--primary-foreground" to scheme.onPrimary.toCssHex(),
        "--secondary" to secondary.toCssHex(),
        "--secondary-foreground" to scheme.onSurface.toCssHex(),
        "--muted" to muted.toCssHex(),
        "--muted-foreground" to scheme.onSurfaceVariant.toCssHex(),
        "--accent" to accent.toCssHex(),
        "--accent-foreground" to scheme.onPrimaryContainer.toCssHex(),
        "--destructive" to scheme.error.toCssHex(),
        "--destructive-foreground" to scheme.onError.toCssHex(),
        "--border" to border.toCssHex(),
        "--input" to input.toCssHex(),
        "--ring" to scheme.primary.toCssHex(),
        "--sidebar" to sidebar.toCssHex(),
        "--sidebar-foreground" to scheme.onSurface.toCssHex(),
        "--sidebar-primary" to scheme.primary.toCssHex(),
        "--sidebar-accent" to scheme.secondaryContainer.toCssHex(),
        "--sidebar-accent-foreground" to scheme.onSecondaryContainer.toCssHex(),
        "--sidebar-border" to border.toCssHex(),
    )

    return CustomThemePack(
        id = ANDROID_DYNAMIC_THEME_ID,
        name = "Android Dynamic",
        mode = if (isDark) "dark" else "light",
        colors = tokens,
        builtIn = true,
    )
}

/**
 * Converts a Material 3 Android [ColorScheme] into a contrast-safe [QzyriumColors] palette.
 */
fun convertAndroidThemeToQzyriumColors(scheme: ColorScheme, isDark: Boolean): QzyriumColors =
    paletteFromPack(androidColorSchemeToThemePack(scheme, isDark))

/**
 * Reads the current Android 12+ Material You dynamic system color scheme and converts it to
 * [QzyriumColors]. Returns `null` on pre-Android 12 devices or if reading the scheme fails.
 */
fun resolveAndroidDynamicTheme(context: Context, isDark: Boolean): QzyriumColors? {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) return null
    return runCatching {
        val scheme = if (isDark) {
            dynamicDarkColorScheme(context)
        } else {
            dynamicLightColorScheme(context)
        }
        convertAndroidThemeToQzyriumColors(scheme, isDark)
    }.getOrNull()
}
