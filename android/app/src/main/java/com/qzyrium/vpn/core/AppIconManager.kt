package com.qzyrium.vpn.core

import android.content.ComponentName
import android.content.Context
import android.content.pm.PackageManager
import androidx.annotation.DrawableRes
import com.qzyrium.vpn.R

enum class AppIconStyle(
    val id: String,
    val aliasClassName: String,
    val labelRu: String,
    val labelEn: String,
    @DrawableRes val previewRes: Int,
) {
    DEFAULT(
        id = "default",
        aliasClassName = "com.qzyrium.vpn.LauncherDefault",
        labelRu = "Тёмная",
        labelEn = "Dark",
        previewRes = R.drawable.ic_icon_preview_default,
    ),
    LIGHT(
        id = "light",
        aliasClassName = "com.qzyrium.vpn.LauncherLight",
        labelRu = "Светлая",
        labelEn = "Light",
        previewRes = R.drawable.ic_icon_preview_light,
    ),
    MONO_DARK(
        id = "mono_dark",
        aliasClassName = "com.qzyrium.vpn.LauncherMonoDark",
        labelRu = "Моно тёмная",
        labelEn = "Mono Dark",
        previewRes = R.drawable.ic_icon_preview_mono_dark,
    ),
    MONO_LIGHT(
        id = "mono_light",
        aliasClassName = "com.qzyrium.vpn.LauncherMonoLight",
        labelRu = "Моно светлая",
        labelEn = "Mono Light",
        previewRes = R.drawable.ic_icon_preview_mono_light,
    ),
    SAPPHIRE(
        id = "sapphire",
        aliasClassName = "com.qzyrium.vpn.LauncherSapphire",
        labelRu = "Сапфир",
        labelEn = "Sapphire",
        previewRes = R.drawable.ic_icon_preview_sapphire,
    ),
    AMETHYST(
        id = "amethyst",
        aliasClassName = "com.qzyrium.vpn.LauncherAmethyst",
        labelRu = "Аметист",
        labelEn = "Amethyst",
        previewRes = R.drawable.ic_icon_preview_amethyst,
    ),
    CRIMSON(
        id = "crimson",
        aliasClassName = "com.qzyrium.vpn.LauncherCrimson",
        labelRu = "Рубин",
        labelEn = "Crimson",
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
