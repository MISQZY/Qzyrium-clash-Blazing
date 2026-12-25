package com.qzyrium.vpn.data

import com.qzyrium.vpn.NativeCore
import com.qzyrium.vpn.core.AppConstants
import com.qzyrium.vpn.core.JsonFormats
import com.qzyrium.vpn.core.SafeImageLoader
import kotlinx.serialization.Serializable
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.decodeFromJsonElement
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.longOrNull
import java.util.Locale

@Serializable
internal data class AndroidBackupBundle(
    val format: String = BackupBundleCodec.ANDROID_BACKUP_FORMAT,
    val version: Int = 1,
    val exportedAt: Long = System.currentTimeMillis(),
    val settings: AppSettings = AppSettings(),
    val activeProfileId: String? = null,
    val profiles: List<ProfileItem> = emptyList(),
    val profileContents: Map<String, String> = emptyMap(),
    val customThemes: List<CustomThemePack> = emptyList(),
)

/**
 * Codec & cross-platform adapter for Qzyrium backup JSON bundles:
 * - Android backups (`qzyrium-android-backup`, `version == 1`)
 * - Legacy Android backups (`version == 1` with `settings` or `profiles`)
 * - Desktop backups (`qzyrium-backup`, `version == 1`)
 */
internal object BackupBundleCodec {
    internal const val ANDROID_BACKUP_FORMAT = "qzyrium-android-backup"
    internal const val DESKTOP_BACKUP_FORMAT = "qzyrium-backup"
    private const val MAX_BACKUP_CUSTOM_THEMES = 50

    internal fun isValidProfileLogoUrl(raw: String): Boolean =
        SafeImageLoader.isValidHttpsExternalUrl(raw) || raw.startsWith("data:image/", ignoreCase = true)

    internal fun encodeBackupBundle(bundle: AndroidBackupBundle): String =
        JsonFormats.Pretty.encodeToString(bundle)

    internal fun sanitizeBackupCustomThemes(
        themes: List<CustomThemePack>,
        validator: (String) -> CustomThemePack = AppRepository::fallbackParseThemePackJson,
    ): List<CustomThemePack> {
        val result = ArrayList<CustomThemePack>(minOf(themes.size, MAX_BACKUP_CUSTOM_THEMES))
        val seenIds = HashSet<String>()
        for (pack in themes) {
            if (result.size >= MAX_BACKUP_CUSTOM_THEMES) break
            val rawPackJson = runCatching { JsonFormats.Pretty.encodeToString(pack) }.getOrNull() ?: continue
            if (rawPackJson.toByteArray(Charsets.UTF_8).size > AppConstants.MAX_THEME_IMPORT_BYTES) continue
            val validated = runCatching { validator(rawPackJson) }.getOrNull() ?: continue
            if (seenIds.add(validated.id)) {
                result.add(validated.copy(builtIn = false))
            }
        }
        return result
    }

    private fun JsonObject.strOrNull(key: String): String? =
        (this[key] as? JsonPrimitive)?.takeIf { it.isString }?.content

    private fun JsonObject.boolOrNull(key: String): Boolean? =
        (this[key] as? JsonPrimitive)?.takeIf { !it.isString }?.booleanOrNull

    private fun JsonObject.intOrNull(key: String): Int? =
        (this[key] as? JsonPrimitive)?.takeIf { !it.isString }?.intOrNull

    private fun JsonObject.longOrNull(key: String): Long? =
        (this[key] as? JsonPrimitive)?.takeIf { !it.isString }?.longOrNull

    private fun parseDesktopUsage(obj: JsonObject?): SubscriptionUsage? {
        if (obj == null) return null
        val upload = (obj.longOrNull("upload") ?: 0L).coerceAtLeast(0L)
        val download = (obj.longOrNull("download") ?: 0L).coerceAtLeast(0L)
        val total = (obj.longOrNull("total") ?: 0L).coerceAtLeast(0L)
        val expire = obj.longOrNull("expire")?.takeIf { it > 0L }?.let {
            if (it > 10_000_000_000L) it / 1000L else it
        }
        if (total <= 0L && upload <= 0L && download <= 0L && expire == null) return null
        return SubscriptionUsage(upload = upload, download = download, total = total, expire = expire)
    }

    private fun parseDesktopThemes(arr: JsonArray?): List<CustomThemePack> {
        if (arr == null) return emptyList()
        val out = mutableListOf<CustomThemePack>()
        for (el in arr) {
            val obj = el as? JsonObject ?: continue
            val id = obj.strOrNull("id")?.trim().orEmpty()
            val name = obj.strOrNull("name")?.trim().orEmpty()
            if (id.isEmpty() || name.isEmpty()) continue
            val mode = (obj.strOrNull("mode") ?: obj.strOrNull("base"))
                ?.trim()?.lowercase(Locale.US)?.takeIf { it == "light" || it == "dark" }
                ?: "dark"
            val colorsObj = (obj["colors"] ?: obj["tokens"]) as? JsonObject ?: continue
            val colors = linkedMapOf<String, String>()
            for ((k, v) in colorsObj) {
                val str = (v as? JsonPrimitive)?.takeIf { it.isString }?.content?.trim() ?: continue
                colors[k] = str
            }
            out.add(CustomThemePack(id = id, name = name, mode = mode, colors = colors, builtIn = false))
        }
        return out
    }

    private fun parseDesktopSettings(
        settingsObj: JsonObject?,
        themes: List<CustomThemePack>,
    ): Pair<AppSettings, String?> {
        val defaults = AppSettings()
        if (settingsObj == null) return defaults to null
        val general = settingsObj["general"] as? JsonObject
        val kernel = settingsObj["kernel"] as? JsonObject
        val tun = kernel?.get("tun") as? JsonObject

        val language = general?.strOrNull("language")
            ?.trim()?.lowercase(Locale.US)
            ?.takeIf { it == "ru" || it == "en" }
            ?: defaults.language
        val rawThemeId = general?.strOrNull("theme")?.trim()?.takeIf { it.isNotEmpty() }
            ?: defaults.activeThemeId
        val customPack = themes.firstOrNull { it.id == rawThemeId }
        val themePref = when {
            rawThemeId.equals("light", ignoreCase = true) -> ThemePreference.LIGHT
            rawThemeId.equals("system", ignoreCase = true) -> ThemePreference.SYSTEM
            customPack?.mode.equals("light", ignoreCase = true) -> ThemePreference.LIGHT
            else -> ThemePreference.DARK
        }
        val dnsObj = kernel?.get("dns") as? JsonObject
        val snifferObj = kernel?.get("sniffer") as? JsonObject
        val selectedProxies = (settingsObj["selectedGroupProxies"] as? JsonObject)
            ?.entries
            ?.mapNotNull { (k, v) ->
                val node = (v as? JsonPrimitive)?.takeIf { it.isString }?.content
                if (node != null) k to node else null
            }
            ?.toMap()
            ?: emptyMap()
        val activeId = settingsObj.strOrNull("activeProfileId")?.trim()?.takeIf { it.isNotEmpty() }

        val mapped = defaults.copy(
            language = language,
            theme = themePref,
            activeThemeId = rawThemeId,
            mode = RoutingMode.fromWire(kernel?.strOrNull("mode")),
            mixedPort = kernel?.intOrNull("mixedPort") ?: defaults.mixedPort,
            controllerPort = kernel?.intOrNull("controllerPort") ?: defaults.controllerPort,
            allowLan = kernel?.boolOrNull("allowLan") ?: defaults.allowLan,
            ipv6 = kernel?.boolOrNull("ipv6") ?: tun?.boolOrNull("ipv6") ?: defaults.ipv6,
            logLevel = kernel?.strOrNull("logLevel") ?: defaults.logLevel,
            enableTun = tun?.boolOrNull("enable") ?: defaults.enableTun,
            autoUpdateProfiles = general?.boolOrNull("autoUpdateProfiles") ?: defaults.autoUpdateProfiles,
            userAgent = general?.strOrNull("userAgent") ?: defaults.userAgent,
            delayTestUrl = general?.strOrNull("delayTestUrl") ?: defaults.delayTestUrl,
            delayTestTimeoutMs = general?.intOrNull("delayTestTimeout")
                ?: general?.intOrNull("delayTestTimeoutMs")
                ?: defaults.delayTestTimeoutMs,
            dnsOverrideEnabled = dnsObj != null,
            dnsFakeIp = dnsObj?.strOrNull("enhanced-mode")
                ?.let { !it.equals("redir-host", ignoreCase = true) }
                ?: defaults.dnsFakeIp,
            snifferOverrideEnabled = snifferObj != null,
            snifferEnabled = snifferObj?.boolOrNull("enable") ?: defaults.snifferEnabled,
            selectedGroupProxies = selectedProxies,
            backgroundEnabled = general?.boolOrNull("backgroundEnabled") ?: defaults.backgroundEnabled,
            backgroundBlur = general?.intOrNull("backgroundBlur") ?: defaults.backgroundBlur,
            globeTwinkle = general?.boolOrNull("globeTwinkle") ?: defaults.globeTwinkle,
            seasonalThemes = general?.boolOrNull("seasonalThemes") ?: defaults.seasonalThemes,
        )
        return mapped to activeId
    }

    private fun parseDesktopProfiles(
        profilesArr: JsonArray?,
    ): Pair<List<ProfileItem>, MutableMap<String, String>> {
        val profiles = mutableListOf<ProfileItem>()
        val embeddedContents = linkedMapOf<String, String>()
        if (profilesArr == null) return profiles to embeddedContents
        for (el in profilesArr) {
            val entry = el as? JsonObject
                ?: throw IllegalArgumentException("Invalid Qzyrium backup format")
            val profileObj = (entry["profile"] as? JsonObject) ?: entry
            val id = profileObj.strOrNull("id")?.trim().orEmpty()
            val name = profileObj.strOrNull("name")?.trim().orEmpty()
            if (id.isEmpty() || name.isEmpty()) {
                throw IllegalArgumentException("Invalid Qzyrium backup format")
            }
            if (entry["profile"] is JsonObject) {
                entry.strOrNull("content")?.takeIf { it.isNotBlank() }?.let {
                    embeddedContents[id] = it
                }
            }
            val usageObj = (profileObj["usage"] ?: profileObj["userInfo"] ?: profileObj["extra"]) as? JsonObject
            val rulesArr = profileObj["customRules"] as? JsonArray
            val customRules = rulesArr?.mapNotNull { ruleEl ->
                runCatching { JsonFormats.Pretty.decodeFromJsonElement<CustomRuleItem>(ruleEl) }.getOrNull()
            } ?: emptyList()
            val explicitHours = profileObj.intOrNull("updateIntervalHours")
            val desktopMinutes = profileObj.intOrNull("interval")
                ?: profileObj.intOrNull("updateInterval")
            val intervalHours = explicitHours
                ?: desktopMinutes?.takeIf { it > 0 }?.let { ((it + 59) / 60).coerceIn(1, 168) }
            val supportUrl = profileObj.strOrNull("supportUrl")
                ?.trim()
                ?.takeIf { SafeImageLoader.isValidHttpsExternalUrl(it) }
            val logo = (profileObj.strOrNull("logo") ?: profileObj.strOrNull("profileLogo"))
                ?.trim()
                ?.takeIf { isValidProfileLogoUrl(it) }
            val background = (profileObj.strOrNull("background") ?: profileObj.strOrNull("profileBackground"))
                ?.trim()
                ?.takeIf { isValidProfileLogoUrl(it) }

            profiles.add(
                ProfileItem(
                    id = id,
                    name = name,
                    url = profileObj.strOrNull("url")?.trim()?.takeIf { it.isNotEmpty() },
                    updatedAt = profileObj.longOrNull("updatedAt") ?: System.currentTimeMillis(),
                    usage = parseDesktopUsage(usageObj),
                    customRules = customRules,
                    sendHwid = profileObj.boolOrNull("sendHwid") ?: false,
                    announcement = (profileObj.strOrNull("announcement") ?: profileObj.strOrNull("announce"))
                        ?.trim()?.takeIf { it.isNotEmpty() },
                    logo = logo,
                    background = background,
                    updateIntervalHours = AppRepository.sanitizeUpdateIntervalHours(intervalHours),
                    supportUrl = supportUrl,
                    deviceStatus = profileObj.strOrNull("deviceStatus")?.trim()?.takeIf { it.isNotEmpty() },
                    protocolsHidden = profileObj.boolOrNull("protocolsHidden") ?: false,
                    displayMode = profileObj.strOrNull("displayMode")?.trim()?.takeIf { it.isNotEmpty() },
                ),
            )
        }
        return profiles to embeddedContents
    }

    /**
     * Validates and parses a plain Qzyrium backup JSON payload before any storage mutation.
     * Accepts Android backups (`qzyrium-android-backup`), legacy Android backups (`version == 1`
     * with `settings` or `profiles`), and Desktop backups (`qzyrium-backup`, `version == 1`).
     */
    internal fun parseBackupBundle(plainJson: String): AndroidBackupBundle {
        NativeCore.safeNormalizeMobileBackupJson(plainJson)?.let { nativeResult ->
            val normalizedJson = nativeResult.getOrElse { err ->
                throw IllegalArgumentException(
                    err.message?.takeIf { it.isNotBlank() } ?: "Invalid Qzyrium backup format",
                    err,
                )
            }
            return runCatching {
                JsonFormats.Pretty.decodeFromString<AndroidBackupBundle>(normalizedJson)
            }.getOrElse { err ->
                throw IllegalArgumentException("Invalid Qzyrium backup format", err)
            }
        }

        val root = runCatching { JsonFormats.Pretty.parseToJsonElement(plainJson) as? JsonObject }
            .getOrNull()
            ?: throw IllegalArgumentException("Invalid Qzyrium backup format")

        val version = root.intOrNull("version")
        if (version != 1) {
            throw IllegalArgumentException("Invalid Qzyrium backup format")
        }

        val formatEl = root["format"]
        val format: String? = when {
            formatEl == null || formatEl is JsonNull -> null
            formatEl is JsonPrimitive && formatEl.isString -> formatEl.content
            else -> throw IllegalArgumentException("Invalid Qzyrium backup format")
        }

        val settingsEl = root["settings"]
        val profilesEl = root["profiles"]
        val contentsEl = root["profileContents"]
        val hasValidSettings = settingsEl is JsonObject
        val hasValidProfiles = profilesEl is JsonArray

        if (settingsEl != null && settingsEl !is JsonNull && settingsEl !is JsonObject) {
            throw IllegalArgumentException("Invalid Qzyrium backup format")
        }
        if (profilesEl != null && profilesEl !is JsonNull && profilesEl !is JsonArray) {
            throw IllegalArgumentException("Invalid Qzyrium backup format")
        }
        if (contentsEl != null && contentsEl !is JsonNull && contentsEl !is JsonObject) {
            throw IllegalArgumentException("Invalid Qzyrium backup format")
        }
        if (!hasValidSettings && !hasValidProfiles) {
            throw IllegalArgumentException("Invalid Qzyrium backup format")
        }

        return when (format) {
            DESKTOP_BACKUP_FORMAT -> {
                val themesEl = root["themes"] ?: root["customThemes"]
                if (themesEl != null && themesEl !is JsonNull && themesEl !is JsonArray) {
                    throw IllegalArgumentException("Invalid Qzyrium backup format")
                }
                val themes = parseDesktopThemes(themesEl as? JsonArray)
                val (mappedSettings, desktopActiveId) = parseDesktopSettings(settingsEl as? JsonObject, themes)
                val (mappedProfiles, profileContents) = parseDesktopProfiles(profilesEl as? JsonArray)
                (contentsEl as? JsonObject)?.forEach { (id, yamlEl) ->
                    val yaml = (yamlEl as? JsonPrimitive)?.takeIf { it.isString }?.content
                    if (yaml != null) {
                        profileContents[id] = yaml
                    }
                }
                val activeId = root.strOrNull("activeProfileId")?.trim()?.takeIf { it.isNotEmpty() }
                    ?: desktopActiveId
                AndroidBackupBundle(
                    format = ANDROID_BACKUP_FORMAT,
                    version = 1,
                    settings = mappedSettings,
                    activeProfileId = activeId,
                    profiles = mappedProfiles,
                    profileContents = profileContents,
                    customThemes = themes,
                )
            }
            ANDROID_BACKUP_FORMAT, null -> {
                val customThemesEl = root["customThemes"]
                if (customThemesEl != null && customThemesEl !is JsonNull && customThemesEl !is JsonArray) {
                    throw IllegalArgumentException("Invalid Qzyrium backup format")
                }
                runCatching {
                    JsonFormats.Pretty.decodeFromJsonElement<AndroidBackupBundle>(root)
                }.getOrElse { err ->
                    throw IllegalArgumentException("Invalid Qzyrium backup format", err)
                }
            }
            else -> throw IllegalArgumentException("Invalid Qzyrium backup format")
        }
    }
}
