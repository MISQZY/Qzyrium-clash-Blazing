package com.qzyrium.vpn.core

import android.content.Context
import android.content.res.Configuration
import java.util.Locale

internal fun localizedContext(context: Context, language: String): Context {
    val lang = language.trim().lowercase(Locale.US)
    if (lang != "ru" && lang != "en") return context
    val config = Configuration(context.resources.configuration).apply {
        setLocale(Locale.forLanguageTag(lang))
    }
    return runCatching { context.createConfigurationContext(config) }.getOrDefault(context)
}
