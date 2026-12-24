package com.qzyrium.vpn.core

import android.content.ComponentName
import android.content.Context
import android.content.pm.PackageManager
import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import com.qzyrium.vpn.R

enum class AppIconStyle(
    val id: String,
    val aliasClassName: String,
    @StringRes val labelRes: Int,
    @DrawableRes val previewRes: Int,
) {
    DEFAULT(
        id = "default",
        aliasClassName = "com.qzyrium.vpn.LauncherDefault",
        labelRes = R.string.app_icon_dark,
        previewRes = R.drawable.ic_icon_preview_default,
    ),
    LIGHT(
        id = "light",
        aliasClassName = "com.qzyrium.vpn.LauncherLight",
        labelRes = R.string.app_icon_light,
        previewRes = R.drawable.ic_icon_preview_light,
    ),
    MONO_DARK(
        id = "mono_dark",
        aliasClassName = "com.qzyrium.vpn.LauncherMonoDark",
        labelRes = R.string.app_icon_mono_dark,
        previewRes = R.drawable.ic_icon_preview_mono_dark,
    ),
    MONO_LIGHT(
        id = "mono_light",
        aliasClassName = "com.qzyrium.vpn.LauncherMonoLight",
        labelRes = R.string.app_icon_mono_light,
        previewRes = R.drawable.ic_icon_preview_mono_light,
    ),
    SAPPHIRE(
        id = "sapphire",
        aliasClassName = "com.qzyrium.vpn.LauncherSapphire",
        labelRes = R.string.app_icon_sapphire,
        previewRes = R.drawable.ic_icon_preview_sapphire,
    ),
    AMETHYST(
        id = "amethyst",
        aliasClassName = "com.qzyrium.vpn.LauncherAmethyst",
        labelRes = R.string.app_icon_amethyst,
        previewRes = R.drawable.ic_icon_preview_amethyst,
    ),
    CRIMSON(
        id = "crimson",
        aliasClassName = "com.qzyrium.vpn.LauncherCrimson",
        labelRes = R.string.app_icon_crimson,
        previewRes = R.drawable.ic_icon_preview_crimson,
    );

    companion object {
        fun fromId(id: String?): AppIconStyle =
            entries.firstOrNull { it.id.equals(id, ignoreCase = true) } ?: DEFAULT
    }
}

/**
 * Safely switches Android launcher icons via `<activity-alias>` components.
 * Always enables the target alias BEFORE disabling the others so the app never
 * enters a transient state with zero launcher entries.
 */
object AppIconManager {
    fun currentActiveIconId(context: Context): String {
        val pm = context.packageManager
        val pkg = context.packageName
        for (style in AppIconStyle.entries) {
            val state = runCatching {
                pm.getComponentEnabledSetting(ComponentName(pkg, style.aliasClassName))
            }.getOrDefault(PackageManager.COMPONENT_ENABLED_STATE_DEFAULT)
            if (state == PackageManager.COMPONENT_ENABLED_STATE_ENABLED) {
                return style.id
            }
        }
        return AppIconStyle.DEFAULT.id
    }

    fun applyIcon(context: Context, iconId: String): Boolean {
        val target = AppIconStyle.fromId(iconId)
        val pm = context.packageManager
        val pkg = context.packageName
        return runCatching {
            // 1. Enable target first
            pm.setComponentEnabledSetting(
                ComponentName(pkg, target.aliasClassName),
                PackageManager.COMPONENT_ENABLED_STATE_ENABLED,
                PackageManager.DONT_KILL_APP,
            )
            // 2. Disable all other aliases
            for (style in AppIconStyle.entries) {
                if (style == target) continue
                pm.setComponentEnabledSetting(
                    ComponentName(pkg, style.aliasClassName),
                    PackageManager.COMPONENT_ENABLED_STATE_DISABLED,
                    PackageManager.DONT_KILL_APP,
                )
            }
            true
        }.getOrDefault(false)
    }
}
