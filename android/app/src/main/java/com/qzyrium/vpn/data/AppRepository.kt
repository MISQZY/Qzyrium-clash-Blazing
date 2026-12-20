package com.qzyrium.vpn.data

import android.annotation.SuppressLint
import android.content.Context
import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import android.os.Build
import android.provider.Settings
import com.qzyrium.vpn.NativeCore
import com.qzyrium.vpn.SubscriptionMetadataDto
import com.qzyrium.vpn.core.BackgroundImageManager
import com.qzyrium.vpn.core.FileIoUtils
import com.qzyrium.vpn.core.GeoDatabaseKind
import com.qzyrium.vpn.core.GeoDatabaseUpdater
import com.qzyrium.vpn.core.JsonFormats
import com.qzyrium.vpn.core.MAX_BACKGROUND_BLUR
import com.qzyrium.vpn.core.NetworkClients
import com.qzyrium.vpn.core.ProfileLogoCache
import com.qzyrium.vpn.core.SafeImageLoader
import com.qzyrium.vpn.core.SsrfBlockedException
import com.qzyrium.vpn.core.awaitResponse
import com.qzyrium.vpn.core.runCatchingCancellable
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.decodeFromJsonElement
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.longOrNull
import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.OkHttpClient
import okhttp3.Request
import java.io.File
import java.io.RandomAccessFile
import java.net.InetAddress
import java.net.UnknownHostException
import java.nio.channels.FileLock
import java.util.Locale
import java.util.UUID
import java.util.concurrent.TimeUnit
import javax.crypto.Mac
import javax.crypto.spec.SecretKeySpec

@Serializable
private data class ProfileIndexStore(
    val activeId: String? = null,
    val profiles: List<ProfileItem> = emptyList(),
)

@Serializable
internal data class AndroidBackupBundle(
    val format: String = AppRepository.ANDROID_BACKUP_FORMAT,
    val version: Int = 1,
    val exportedAt: Long = System.currentTimeMillis(),
    val settings: AppSettings = AppSettings(),
    val activeProfileId: String? = null,
    val profiles: List<ProfileItem> = emptyList(),
    val profileContents: Map<String, String> = emptyMap(),
    val customThemes: List<CustomThemePack> = emptyList(),
)

/**
 * Local storage & subscription importer matching Qzyrium desktop semantics
 * (subscription-userinfo parsing, HWID headers, offline YAML storage, settings JSON).
 */
class AppRepository(private val context: Context) {

    companion object {
        internal const val ANDROID_BACKUP_FORMAT = "qzyrium-android-backup"
        internal const val DESKTOP_BACKUP_FORMAT = "qzyrium-backup"
        private val SAFE_ID_REGEX = Regex("^[a-zA-Z0-9_-]{1,64}$")
        private const val MAX_SUBSCRIPTION_BYTES = 15L * 1024L * 1024L
        private const val MAX_BACKUP_BYTES = 20 * 1024 * 1024
        private const val MAX_SUBSCRIPTION_REDIRECTS = 5
        private const val MAX_SELECTED_GROUP_PROXIES = 100
        private const val MAX_BACKUP_CUSTOM_THEMES = 50
        private const val DEFAULT_USER_AGENT = "clash.meta/qzyrium"
        private const val DEFAULT_DELAY_TEST_URL = "https://www.gstatic.com/generate_204"
        private val REDIRECT_STATUS_CODES = setOf(301, 302, 303, 307, 308)
        private val storageLock = Any()
        private var storageLockDepth = 0

        internal fun isSafeId(id: String): Boolean = SAFE_ID_REGEX.matches(id)

        internal fun sanitizeAsciiHeaderValue(raw: String?, fallback: String, maxLen: Int): String {
            val cleaned = raw.orEmpty()
                .filter { ch -> ch.code in 0x20..0x7E }
                .trim()
                .take(maxLen)
            return cleaned.ifEmpty { fallback }
        }

        internal fun sanitizeUserAgent(raw: String): String =
            sanitizeAsciiHeaderValue(raw, DEFAULT_USER_AGENT, 256)

        internal fun sanitizeDelayTestUrl(raw: String): String {
            val trimmed = raw.trim()
            val parsed = trimmed.toHttpUrlOrNull() ?: return DEFAULT_DELAY_TEST_URL
            val schemeOk = parsed.scheme.equals("https", ignoreCase = true) ||
                parsed.scheme.equals("http", ignoreCase = true)
            if (!schemeOk) return DEFAULT_DELAY_TEST_URL
            if (parsed.username.isNotEmpty() || parsed.password.isNotEmpty()) return DEFAULT_DELAY_TEST_URL
            if (SafeImageLoader.isBlockedHostSyntax(parsed.host)) return DEFAULT_DELAY_TEST_URL
            return trimmed
        }

        internal fun sanitizeGeoDownloadMirror(raw: String): String {
            val trimmed = raw.trim()
            if (trimmed.isEmpty()) return ""
            return if (GeoDatabaseUpdater.applyGeoMirror(GeoDatabaseKind.GEOIP.defaultUrl, trimmed).isSuccess) {
                trimmed
            } else {
                ""
            }
        }

        internal fun sanitizeUpdateIntervalHours(hours: Int?): Int? =
            hours?.takeIf { it in 1..8760 }

        internal fun sanitizeBackupCustomThemes(
            themes: List<CustomThemePack>,
            validator: (String) -> CustomThemePack = ::fallbackParseThemePackJson,
        ): List<CustomThemePack> {
            val result = ArrayList<CustomThemePack>(minOf(themes.size, MAX_BACKUP_CUSTOM_THEMES))
            val seenIds = HashSet<String>()
            for (pack in themes) {
                if (result.size >= MAX_BACKUP_CUSTOM_THEMES) break
                val rawPackJson = runCatching { JsonFormats.Pretty.encodeToString(pack) }.getOrNull() ?: continue
                if (rawPackJson.toByteArray(Charsets.UTF_8).size > 256 * 1024) continue
                val validated = runCatching { validator(rawPackJson) }.getOrNull() ?: continue
                if (seenIds.add(validated.id)) {
                    result.add(validated.copy(builtIn = false))
                }
            }
            return result
        }

        internal fun sanitizeSettings(
            settings: AppSettings,
            resolveBackgroundPath: (String) -> String? = { null },
        ): AppSettings {
            val mixed = settings.mixedPort.coerceIn(1024, 65535)
            var ctrl = settings.controllerPort.coerceIn(1024, 65535)
            if (ctrl == mixed) {
                ctrl = if (mixed < 65535) mixed + 1 else mixed - 1
            }
            val safeSelected = if (settings.selectedGroupProxies.size > MAX_SELECTED_GROUP_PROXIES) {
                settings.selectedGroupProxies.entries
                    .take(MAX_SELECTED_GROUP_PROXIES)
                    .associate { it.key to it.value }
            } else {
                settings.selectedGroupProxies
            }
            val confinedBgPath = settings.customBackgroundPath
                ?.trim()
                ?.takeIf { it.isNotEmpty() }
                ?.let(resolveBackgroundPath)
            return settings.copy(
                mixedPort = mixed,
                controllerPort = ctrl,
                logLevel = sanitizeLogLevel(settings.logLevel),
                userAgent = sanitizeUserAgent(settings.userAgent),
                delayTestUrl = sanitizeDelayTestUrl(settings.delayTestUrl),
                delayTestTimeoutMs = settings.delayTestTimeoutMs.coerceIn(500, 30_000),
                geoDownloadMirror = sanitizeGeoDownloadMirror(settings.geoDownloadMirror),
                backgroundBlur = settings.backgroundBlur.coerceIn(0, MAX_BACKGROUND_BLUR),
                selectedGroupProxies = safeSelected,
                customBackgroundPath = confinedBgPath,
            )
        }

        internal fun fallbackParseThemePackJson(rawJson: String): CustomThemePack {
            val obj = JsonFormats.Pretty.decodeFromString<JsonObject>(rawJson)
            val id = (obj["id"] as? JsonPrimitive)?.contentOrNull?.trim().orEmpty()
            val name = (obj["name"] as? JsonPrimitive)?.contentOrNull?.trim().orEmpty()
            val mode = ((obj["mode"] ?: obj["base"]) as? JsonPrimitive)
                ?.contentOrNull?.trim()?.lowercase(Locale.US)?.takeIf { it == "light" || it == "dark" } ?: "dark"
            val mapEl = (obj["colors"] ?: obj["tokens"]) as? JsonObject
                ?: error("Theme pack must contain 'colors' or 'tokens' object")

            require(isSafeId(id)) { "Invalid theme id: $id" }
            require(id.lowercase(Locale.US) !in setOf("system", "dark", "light")) { "Theme ID conflicts with built-in theme" }
            require(name.length in 1..80) { "Theme name must be 1-80 characters" }

            val colors = linkedMapOf<String, String>()
            for ((k, v) in mapEl) {
                val str = (v as? JsonPrimitive)?.contentOrNull?.trim() ?: continue
                val validKey = k.startsWith("--") && k.length in 3..64 &&
                    k.drop(2).all { it in 'a'..'z' || it in 'A'..'Z' || it in '0'..'9' || it == '-' }
                require(validKey) { "Invalid theme token key: $k" }
                require(str.isNotEmpty() && str.length <= 256 && str.none { it.isISOControl() }) {
                    "Invalid value for token $k"
                }
                colors[k] = str
            }
            require(colors.size in 1..200) { "Theme pack must contain between 1 and 200 color tokens" }
            return CustomThemePack(id = id, name = name, mode = mode, colors = colors, builtIn = false)
        }

        private fun String.isValidLogoUrl(): Boolean =
            SafeImageLoader.isValidHttpsExternalUrl(this) || startsWith("data:image/", ignoreCase = true)

        internal fun SubscriptionMetadataDto.toSubscriptionUsage(): SubscriptionUsage? {
            val up = (upload ?: 0L).coerceAtLeast(0L)
            val down = (download ?: 0L).coerceAtLeast(0L)
            val tot = (total ?: 0L).coerceAtLeast(0L)
            val exp = expire?.takeIf { it > 0L }?.let { if (it > 10_000_000_000L) it / 1000L else it }
            if (tot <= 0L && up <= 0L && down <= 0L && exp == null) return null
            return SubscriptionUsage(upload = up, download = down, total = tot, expire = exp)
        }

        /** Minimal fallback used only when `libqzyrium_mobile.so` is unavailable or predates `parseSubscriptionMetadata`. */
        internal fun fallbackSubscriptionMetadata(headers: Map<String, String>): SubscriptionMetadataDto {
            var upload: Long? = null
            var download: Long? = null
            var total: Long? = null
            var expire: Long? = null
            headers["subscription-userinfo"]?.split(';')?.forEach { part ->
                val kv = part.trim().split('=', limit = 2)
                if (kv.size == 2) {
                    val value = kv[1].trim().toLongOrNull()?.coerceAtLeast(0L) ?: return@forEach
                    when (kv[0].trim().lowercase(Locale.US)) {
                        "upload" -> upload = value
                        "download" -> download = value
                        "total" -> total = value
                        "expire" -> if (value > 0L) expire = value
                    }
                }
            }
            fun plainHeader(vararg names: String): String? = names
                .firstNotNullOfOrNull { headers[it]?.trim()?.takeIf { v -> v.isNotEmpty() } }
                ?.takeUnless { it.startsWith("base64:", ignoreCase = true) }

            fun parseBoolHeader(vararg names: String): Boolean? {
                val raw = plainHeader(*names)?.lowercase(Locale.US) ?: return null
                return when (raw) {
                    "true", "1", "yes" -> true
                    "false", "0", "no" -> false
                    else -> null
                }
            }

            return SubscriptionMetadataDto(
                title = plainHeader("profile-title", "x-profile-title"),
                upload = upload,
                download = download,
                total = total,
                expire = expire,
                updateInterval = plainHeader("profile-update-interval", "x-profile-update-interval")?.toIntOrNull(),
                profileLogo = plainHeader("profile-logo", "x-profile-logo")?.takeIf { it.isValidLogoUrl() },
                profileBackground = plainHeader("profile-background", "x-profile-background")?.takeIf { it.isValidLogoUrl() },
                announce = plainHeader("announce", "profile-announce", "x-announce"),
                supportUrl = plainHeader("support-url", "x-support-url")?.takeIf { SafeImageLoader.isValidHttpsExternalUrl(it) },
                displayMode = plainHeader("display-mode", "x-display-mode"),
                protocolsHidden = parseBoolHeader("protocols-hidden", "x-protocols-hidden", "hide-protocols"),
                deviceStatus = plainHeader("device-status", "x-device-status"),
            )
        }

        internal fun buildProfileFromMetadata(
            id: String,
            resolvedName: String,
            cleanUrl: String,
            sendHwid: Boolean,
            meta: SubscriptionMetadataDto,
            headerLogo: String?,
            headerBackground: String?,
            existing: ProfileItem?,
            updatedAtMs: Long = System.currentTimeMillis(),
        ): ProfileItem {
            val usage = meta.toSubscriptionUsage()
            val announcement = meta.announce?.trim()?.takeIf { it.isNotEmpty() }
            val updateIntervalHours = sanitizeUpdateIntervalHours(meta.updateInterval)
                ?: existing?.updateIntervalHours
            val supportUrl = meta.supportUrl?.trim()?.takeIf { SafeImageLoader.isValidHttpsExternalUrl(it) }
            val deviceStatus = meta.deviceStatus?.trim()?.takeIf { it.isNotEmpty() }
            val protocolsHidden = meta.protocolsHidden ?: false
            val displayMode = meta.displayMode?.trim()?.takeIf { it.isNotEmpty() }
            return ProfileItem(
                id = id,
                name = resolvedName,
                url = cleanUrl,
                updatedAt = updatedAtMs,
                usage = usage,
                customRules = existing?.customRules ?: emptyList(),
                sendHwid = sendHwid,
                announcement = announcement,
                logo = headerLogo ?: existing?.logo,
                background = headerBackground ?: existing?.background,
                updateIntervalHours = updateIntervalHours,
                supportUrl = supportUrl,
                deviceStatus = deviceStatus,
                protocolsHidden = protocolsHidden,
                displayMode = displayMode,
            )
        }

        internal fun extractYamlCommentLogo(content: String): String? {
            for (line in content.lineSequence().take(16)) {
                val trimmed = line.trim()
                if (!trimmed.startsWith("#")) continue
                val rest = trimmed.removePrefix("#").trim()
                val idx = rest.indexOf(':')
                if (idx <= 0) continue
                val key = rest.substring(0, idx).trim()
                if (key.equals("profile-logo", ignoreCase = true) ||
                    key.equals("profile-icon", ignoreCase = true)
                ) {
                    val candidate = rest.substring(idx + 1).trim()
                    if (candidate.isValidLogoUrl()) return candidate
                }
            }
            return null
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
                val interval = profileObj.intOrNull("updateIntervalHours")
                    ?: profileObj.intOrNull("interval")
                    ?: profileObj.intOrNull("updateInterval")
                val supportUrl = profileObj.strOrNull("supportUrl")
                    ?.trim()
                    ?.takeIf { SafeImageLoader.isValidHttpsExternalUrl(it) }
                val logo = (profileObj.strOrNull("logo") ?: profileObj.strOrNull("profileLogo"))
                    ?.trim()
                    ?.takeIf { it.isValidLogoUrl() }
                val background = (profileObj.strOrNull("background") ?: profileObj.strOrNull("profileBackground"))
                    ?.trim()
                    ?.takeIf { it.isValidLogoUrl() }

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
                        updateIntervalHours = sanitizeUpdateIntervalHours(interval),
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

    private sealed class SubscriptionFetchOutcome {
        data class Ok(val bodyBytes: ByteArray, val headersMap: Map<String, String>) : SubscriptionFetchOutcome()
        data class BlockedByPolicy(val reason: String) : SubscriptionFetchOutcome()
        data class NetworkError(val reason: String) : SubscriptionFetchOutcome()
    }

    private val json get() = JsonFormats.Pretty

    private val subscriptionBaseClient = NetworkClients.sharedHttpClient.newBuilder()
        .connectTimeout(15, TimeUnit.SECONDS)
        .readTimeout(30, TimeUnit.SECONDS)
        .followRedirects(false)
        .followSslRedirects(false)
        .build()

    private val subscriptionDirectClient = subscriptionBaseClient.newBuilder()
        .dns(SafeImageLoader.safeDns)
        .build()

    private val baseDir: File by lazy { File(context.filesDir, "qzyrium").apply { mkdirs() } }
    private val profilesDir: File by lazy { File(baseDir, "profiles").apply { mkdirs() } }
    private val themesDir: File by lazy { File(baseDir, "themes").apply { mkdirs() } }
    val runDir: File by lazy { File(baseDir, "run").apply { mkdirs() } }
    private val settingsFile: File by lazy { File(baseDir, "settings.json") }
    private val indexFile: File by lazy { File(baseDir, "profiles_index.json") }
    private val storageLockFile: File by lazy { File(baseDir, ".storage.lock") }

    private inline fun <T> withStorageLock(block: () -> T): T = synchronized(storageLock) {
        if (storageLockDepth > 0) {
            storageLockDepth++
            try {
                return block()
            } finally {
                storageLockDepth--
            }
        }
        storageLockDepth = 1
        var raf: RandomAccessFile? = null
        var fileLock: FileLock? = null
        try {
            baseDir.mkdirs()
            raf = RandomAccessFile(storageLockFile, "rw")
            fileLock = raf.channel.lock()
            return block()
        } finally {
            runCatching { fileLock?.release() }
            runCatching { raf?.close() }
            storageLockDepth = 0
        }
    }

    private fun requireSafeId(id: String): String {
        require(isSafeId(id)) { "Invalid identifier: $id" }
        return id
    }

    fun loadCustomThemes(): List<CustomThemePack> = withStorageLock {
        val files = themesDir.listFiles { f -> f.isFile && f.extension.equals("json", ignoreCase = true) }
            ?: return emptyList()
        files.mapNotNull { file ->
            runCatching {
                if (file.length() > 256 * 1024L) return@runCatching null
                parseThemePackJson(file.readText(Charsets.UTF_8))
            }.getOrNull()
        }.sortedBy { it.name.lowercase() }
    }

    fun importCustomThemeJson(rawJson: String): Result<CustomThemePack> = runCatching {
        require(rawJson.toByteArray(Charsets.UTF_8).size <= 256 * 1024) { "Theme JSON exceeds 256 KiB" }
        val pack = parseThemePackJson(rawJson)
        withStorageLock {
            val outFile = File(themesDir, "${requireSafeId(pack.id)}.json")
            writeAtomic(outFile, json.encodeToString(pack))
        }
        pack
    }

    fun deleteCustomTheme(id: String) = withStorageLock {
        if (isSafeId(id)) {
            File(themesDir, "$id.json").delete()
        }
    }

    fun sampleThemeTemplateJson(): String {
        NativeCore.safeSampleThemeTemplate()?.let { return it }
        return json.encodeToString(
            CustomThemePack(
                id = "arctic-ocean",
                name = "Arctic Ocean (Example)",
                mode = "dark",
                colors = linkedMapOf(
                    "--background" to "#0c1118",
                    "--foreground" to "#edf2f7",
                    "--primary" to "#38bdf8",
                ),
            ),
        )
    }

    private fun parseThemePackJson(rawJson: String): CustomThemePack {
        NativeCore.safeValidateCustomTheme(rawJson)?.let { return it.getOrThrow() }
        // Minimal structural fallback used only when libqzyrium_mobile.so is unavailable or predates validateCustomTheme.
        return fallbackParseThemePackJson(rawJson)
    }

    fun loadSettings(): AppSettings = withStorageLock {
        if (!settingsFile.exists()) return AppSettings()
        runCatching {
            sanitizeSettings(json.decodeFromString<AppSettings>(settingsFile.readText()))
        }.getOrElse { AppSettings() }
    }

    fun saveSettings(settings: AppSettings) = withStorageLock {
        writeAtomic(settingsFile, json.encodeToString(sanitizeSettings(settings)))
    }

    private fun sanitizeSettings(settings: AppSettings): AppSettings =
        Companion.sanitizeSettings(settings) { path ->
            BackgroundImageManager.resolveConfinedBackgroundFile(context.applicationContext, path)?.absolutePath
        }

    fun loadProfiles(): Pair<String?, List<ProfileItem>> = withStorageLock {
        if (!indexFile.exists()) return null to emptyList()
        val store = runCatching {
            json.decodeFromString<ProfileIndexStore>(indexFile.readText())
        }.getOrElse { ProfileIndexStore() }
        val safeProfiles = store.profiles.filter { isSafeId(it.id) }
        val active = store.activeId?.takeIf { id -> safeProfiles.any { it.id == id } }
        active to safeProfiles
    }

    private fun saveIndexLocked(activeId: String?, profiles: List<ProfileItem>) {
        writeAtomic(indexFile, json.encodeToString(ProfileIndexStore(activeId, profiles)))
    }

    fun profileYamlFile(id: String): File = File(profilesDir, "${requireSafeId(id)}.yaml")

    fun readProfileYaml(id: String): String? = withStorageLock {
        if (!isSafeId(id)) return null
        profileYamlFile(id).takeIf { it.exists() }?.readText(Charsets.UTF_8)
    }

    fun saveProfileYaml(id: String, yaml: String): Result<Unit> = runCatching {
        requireSafeId(id)
        require(yaml.isNotBlank()) { "YAML content cannot be empty" }
        withStorageLock {
            writeAtomic(profileYamlFile(id), yaml)
            val (activeId, profiles) = loadProfiles()
            val updated = profiles.map {
                if (it.id == id) it.copy(updatedAt = System.currentTimeMillis()) else it
            }
            saveIndexLocked(activeId, updated)
        }
    }

    fun getActiveProfileWithYaml(): Pair<ProfileItem, String>? = withStorageLock {
        val (activeId, profiles) = loadProfiles()
        val active = profiles.firstOrNull { it.id == activeId } ?: profiles.firstOrNull() ?: return null
        val yaml = readProfileYaml(active.id) ?: return null
        active to yaml
    }

    fun setActiveProfile(id: String): Pair<String?, List<ProfileItem>> = withStorageLock {
        val (_, profiles) = loadProfiles()
        val valid = profiles.firstOrNull { it.id == id }?.id
        saveIndexLocked(valid, profiles)
        valid to profiles
    }

    fun deleteProfile(id: String): Pair<String?, List<ProfileItem>> = withStorageLock {
        val (activeId, profiles) = loadProfiles()
        val remaining = profiles.filterNot { it.id == id }
        if (isSafeId(id)) {
            profileYamlFile(id).delete()
        }
        val nextActive = if (activeId == id) remaining.firstOrNull()?.id else activeId
        saveIndexLocked(nextActive, remaining)
        nextActive to remaining
    }

    fun saveCustomRules(profileId: String, rules: List<CustomRuleItem>): Pair<String?, List<ProfileItem>> =
        withStorageLock {
            val (activeId, profiles) = loadProfiles()
            val updated = profiles.map { if (it.id == profileId) it.copy(customRules = rules) else it }
            saveIndexLocked(activeId, updated)
            activeId to updated
        }

    fun updateProfile(
        profileId: String,
        name: String,
        url: String?,
        updateIntervalHours: Int?,
        sendHwid: Boolean,
    ): Result<ProfileItem> = runCatching {
        requireSafeId(profileId)
        val cleanName = name.trim()
        require(cleanName.isNotEmpty()) { "Profile name cannot be empty" }
        withStorageLock {
            val (activeId, profiles) = loadProfiles()
            val existing = profiles.firstOrNull { it.id == profileId }
                ?: throw IllegalArgumentException("Profile not found")
            val isRemote = !existing.url.isNullOrBlank()
            val resolvedUrl = if (isRemote) {
                val cleanUrl = url?.trim().orEmpty()
                val parsed = cleanUrl.toHttpUrlOrNull()
                    ?: throw IllegalArgumentException("Invalid subscription URL")
                require(parsed.scheme.equals("https", ignoreCase = true)) {
                    "Subscription URL must start with https://"
                }
                require(parsed.username.isEmpty() && parsed.password.isEmpty()) {
                    "Subscription URL must not contain embedded credentials"
                }
                require(!SafeImageLoader.isBlockedHostSyntax(parsed.host)) {
                    "Blocked subscription host: ${parsed.host}"
                }
                cleanUrl
            } else {
                null
            }
            val cleanInterval = if (isRemote) sanitizeUpdateIntervalHours(updateIntervalHours) else null
            val updatedItem = existing.copy(
                name = cleanName,
                url = resolvedUrl,
                updateIntervalHours = cleanInterval,
                sendHwid = if (isRemote) sendHwid else false,
            )
            val updatedList = profiles.map { if (it.id == profileId) updatedItem else it }
            saveIndexLocked(activeId, updatedList)
            updatedItem
        }
    }

    fun exportBackupJson(password: String? = null): String {
        val plain = withStorageLock {
            val settings = loadSettings()
            val (activeId, profiles) = loadProfiles()
            val customThemes = loadCustomThemes()
            val contents = buildMap {
                for (p in profiles) {
                    readProfileYaml(p.id)?.let { put(p.id, it) }
                }
            }
            json.encodeToString(
                AndroidBackupBundle(
                    settings = settings,
                    activeProfileId = activeId,
                    profiles = profiles,
                    profileContents = contents,
                    customThemes = customThemes,
                ),
            )
        }
        val pw = password?.takeIf { it.isNotEmpty() } ?: return plain
        return NativeCore.safeEncryptBackupJson(plain, pw).getOrThrow()
    }

    fun importBackupJson(rawJson: String, password: String? = null): Result<Int> = runCatching {
        require(rawJson.toByteArray(Charsets.UTF_8).size <= MAX_BACKUP_BYTES) {
            "Backup file exceeds 20 MiB limit"
        }
        val plainJson = if (NativeCore.isEncryptedBackupJson(rawJson)) {
            val pw = password?.takeIf { it.isNotEmpty() }
                ?: error("Encrypted backup requires a password")
            NativeCore.safeDecryptBackupJson(rawJson, pw).getOrThrow()
        } else {
            rawJson
        }
        val bundle = parseBackupBundle(plainJson)
        val safeProfiles = bundle.profiles
            .filter { isSafeId(it.id) }
            .distinctBy { it.id }
        val validIds = safeProfiles.map { it.id }.toSet()
        val safeThemes = sanitizeBackupCustomThemes(bundle.customThemes, ::parseThemePackJson)

        withStorageLock {
            val cleanedSettings = bundle.settings.let { s ->
                val bgPath = s.customBackgroundPath?.trim()?.takeIf { it.isNotEmpty() }
                val confined = bgPath?.let {
                    BackgroundImageManager.resolveConfinedBackgroundFile(context.applicationContext, it)?.absolutePath
                }
                s.copy(customBackgroundPath = confined)
            }
            saveSettings(cleanedSettings)
            for (pack in safeThemes) {
                val outFile = File(themesDir, "${requireSafeId(pack.id)}.json")
                writeAtomic(outFile, json.encodeToString(pack))
            }
            for ((id, yaml) in bundle.profileContents) {
                if (id in validIds && yaml.isNotBlank()) {
                    writeAtomic(profileYamlFile(id), yaml)
                }
            }
            // Remove orphaned YAML files from profiles no longer in the restored index.
            profilesDir.listFiles { f -> f.isFile && f.extension.equals("yaml", ignoreCase = true) }
                ?.forEach { file ->
                    if (file.nameWithoutExtension !in validIds) {
                        file.delete()
                    }
                }
            val validActive = bundle.activeProfileId?.takeIf { it in validIds }
                ?: safeProfiles.firstOrNull()?.id
            saveIndexLocked(validActive, safeProfiles)
        }
        safeProfiles.size
    }

    suspend fun importLocalYaml(
        name: String,
        rawContent: String,
    ): Result<ProfileItem> = withContext(Dispatchers.IO) {
        runCatchingCancellable {
            val converted = NativeCore.safeConvertSubscription(rawContent.trim())
            require(converted.isNotBlank()) { "Configuration content is empty" }
            val id = UUID.randomUUID().toString()
            val item = ProfileItem(
                id = id,
                name = name.trim().ifBlank { "Local Profile" },
                url = null,
                updatedAt = System.currentTimeMillis(),
            )
            withStorageLock {
                writeAtomic(profileYamlFile(id), converted)
                val (activeId, profiles) = loadProfiles()
                saveIndexLocked(activeId ?: item.id, profiles + item)
            }
            item
        }
    }

    suspend fun importRemoteSubscription(
        url: String,
        customName: String?,
        sendHwid: Boolean = false,
        existingId: String? = null,
        proxyPort: Int? = null,
    ): Result<ProfileItem> = withContext(Dispatchers.IO) {
        runCatchingCancellable {
            val cleanUrl = url.trim()
            val initialHttpUrl = cleanUrl.toHttpUrlOrNull()
                ?: throw IllegalArgumentException("Invalid subscription URL")
            require(initialHttpUrl.scheme.equals("https", ignoreCase = true)) {
                "Subscription URL must start with https://"
            }
            require(initialHttpUrl.username.isEmpty() && initialHttpUrl.password.isEmpty()) {
                "Subscription URL must not contain embedded credentials"
            }
            require(!SafeImageLoader.isBlockedHostSyntax(initialHttpUrl.host)) {
                "Blocked subscription host: ${initialHttpUrl.host}"
            }

            val settings = loadSettings()
            val ua = sanitizeUserAgent(settings.userAgent)
            val validProxyPort = proxyPort?.takeIf { it in 1024..65535 }

            val fetched = if (validProxyPort != null) {
                val proxiedClient = NetworkClients.withLocalProxy(subscriptionBaseClient, validProxyPort)
                when (
                    val viaProxy = fetchSubscriptionSafe(
                        client = proxiedClient,
                        initialHttpUrl = initialHttpUrl,
                        userAgent = ua,
                        sendHwid = sendHwid,
                        checkDnsLocally = false,
                    )
                ) {
                    is SubscriptionFetchOutcome.Ok -> viaProxy
                    is SubscriptionFetchOutcome.BlockedByPolicy -> error(viaProxy.reason)
                    is SubscriptionFetchOutcome.NetworkError -> {
                        when (
                            val direct = fetchSubscriptionSafe(
                                client = subscriptionDirectClient,
                                initialHttpUrl = initialHttpUrl,
                                userAgent = ua,
                                sendHwid = sendHwid,
                                checkDnsLocally = true,
                            )
                        ) {
                            is SubscriptionFetchOutcome.Ok -> direct
                            is SubscriptionFetchOutcome.BlockedByPolicy -> error(direct.reason)
                            is SubscriptionFetchOutcome.NetworkError -> error(direct.reason)
                        }
                    }
                }
            } else {
                when (
                    val direct = fetchSubscriptionSafe(
                        client = subscriptionDirectClient,
                        initialHttpUrl = initialHttpUrl,
                        userAgent = ua,
                        sendHwid = sendHwid,
                        checkDnsLocally = true,
                    )
                ) {
                    is SubscriptionFetchOutcome.Ok -> direct
                    is SubscriptionFetchOutcome.BlockedByPolicy -> error(direct.reason)
                    is SubscriptionFetchOutcome.NetworkError -> error(direct.reason)
                }
            }

            val raw = fetched.bodyBytes.toString(Charsets.UTF_8)
            val converted = NativeCore.safeConvertSubscription(raw)
            require(converted.isNotBlank()) { "Converted profile is empty" }

            val headersMap = fetched.headersMap
            val meta = NativeCore.safeParseSubscriptionMetadata(headersMap, raw)
                ?: fallbackSubscriptionMetadata(headersMap)
            val headerTitle = meta.title?.trim()?.takeIf { it.isNotEmpty() }
            val headerLogo = meta.profileLogo?.trim()?.takeIf { it.isValidLogoUrl() }
                ?: (headersMap["profile-icon"] ?: headersMap["x-profile-icon"])?.takeIf { it.isValidLogoUrl() }
                ?: extractYamlCommentLogo(raw)
            val headerBackground = meta.profileBackground?.trim()?.takeIf { it.isValidLogoUrl() }

            // Pre-fetch and cache the provider logo on disk (non-fatal if unavailable).
            if (headerLogo != null) {
                runCatchingCancellable {
                    ProfileLogoCache.loadOrFetch(
                        context = context,
                        logoSource = headerLogo,
                        forceRefresh = existingId != null,
                        proxyPort = proxyPort,
                    )
                }
            }

            withStorageLock {
                val (activeId, profiles) = loadProfiles()
                val existing = existingId?.let { eid -> profiles.firstOrNull { it.id == eid } }
                val id = existing?.id ?: UUID.randomUUID().toString()
                val resolvedName = customName?.trim()?.takeIf { it.isNotBlank() }
                    ?: existing?.name
                    ?: headerTitle
                    ?: initialHttpUrl.host.takeIf { it.isNotBlank() }
                    ?: "Subscription"

                writeAtomic(profileYamlFile(id), converted)

                val item = buildProfileFromMetadata(
                    id = id,
                    resolvedName = resolvedName,
                    cleanUrl = cleanUrl,
                    sendHwid = sendHwid,
                    meta = meta,
                    headerLogo = headerLogo,
                    headerBackground = headerBackground,
                    existing = existing,
                )

                val updatedList = if (existing != null) {
                    profiles.map { if (it.id == id) item else it }
                } else {
                    profiles + item
                }
                saveIndexLocked(activeId ?: item.id, updatedList)
                item
            }
        }
    }

    private suspend fun fetchSubscriptionSafe(
        client: OkHttpClient,
        initialHttpUrl: HttpUrl,
        userAgent: String,
        sendHwid: Boolean,
        checkDnsLocally: Boolean,
    ): SubscriptionFetchOutcome {
        val initialOrigin = httpOrigin(initialHttpUrl)
        val hwid = if (sendHwid) computeDeviceHwid(initialOrigin) else null
        val verOs = if (sendHwid) sanitizeAsciiHeaderValue(Build.VERSION.RELEASE, "14", 32) else null
        val deviceModel = if (sendHwid) {
            sanitizeAsciiHeaderValue("${Build.MANUFACTURER} ${Build.MODEL}", "Android", 128)
        } else {
            null
        }

        var currentUrl = initialHttpUrl
        for (hop in 0..MAX_SUBSCRIPTION_REDIRECTS) {
            currentCoroutineContext().ensureActive()
            if (!currentUrl.scheme.equals("https", ignoreCase = true)) {
                return SubscriptionFetchOutcome.BlockedByPolicy("Subscription URL must use https://")
            }
            if (currentUrl.username.isNotEmpty() || currentUrl.password.isNotEmpty()) {
                return SubscriptionFetchOutcome.BlockedByPolicy("Subscription URL must not contain embedded credentials")
            }
            val host = currentUrl.host
            if (SafeImageLoader.isBlockedHostSyntax(host)) {
                return SubscriptionFetchOutcome.BlockedByPolicy("Blocked subscription host: $host")
            }

            // Always run local DNS SSRF check on direct hops, and best-effort local DNS check on
            // proxied hops (blocking resolved private/loopback IPs while tolerating UnknownHostException).
            val cleanedHost = SafeImageLoader.normalizeHost(host).removePrefix("[").removeSuffix("]")
            val addrs = try {
                InetAddress.getAllByName(cleanedHost)
            } catch (e: SsrfBlockedException) {
                return SubscriptionFetchOutcome.BlockedByPolicy(e.message ?: "Blocked resolved address for $host")
            } catch (e: UnknownHostException) {
                if (checkDnsLocally) {
                    return SubscriptionFetchOutcome.NetworkError(e.message ?: "DNS lookup failed")
                }
                null
            } catch (e: CancellationException) {
                throw e
            } catch (e: Throwable) {
                if (checkDnsLocally) {
                    return SubscriptionFetchOutcome.NetworkError(e.message ?: "DNS lookup failed")
                }
                null
            }
            if (addrs != null) {
                if (addrs.isEmpty() && checkDnsLocally) {
                    return SubscriptionFetchOutcome.NetworkError("Empty DNS response for $host")
                }
                if (addrs.any { SafeImageLoader.isBlockedAddress(it) }) {
                    return SubscriptionFetchOutcome.BlockedByPolicy("Blocked resolved address for $host")
                }
            }

            val reqBuilder = Request.Builder()
                .url(currentUrl)
                .header("User-Agent", userAgent)
                .header("Accept", "*/*")

            // Send HWID & device metadata headers ONLY to the initial origin (strip on cross-origin redirect).
            if (sendHwid && hwid != null && httpOrigin(currentUrl) == initialOrigin) {
                reqBuilder.header("x-hwid", hwid)
                reqBuilder.header("x-device-os", "Android")
                if (verOs != null) reqBuilder.header("x-ver-os", verOs)
                if (deviceModel != null) reqBuilder.header("x-device-model", deviceModel)
            }

            val response = try {
                client.newCall(reqBuilder.build()).awaitResponse()
            } catch (e: SsrfBlockedException) {
                return SubscriptionFetchOutcome.BlockedByPolicy(e.message ?: "Blocked by DNS SSRF policy")
            } catch (e: CancellationException) {
                throw e
            } catch (e: Throwable) {
                return SubscriptionFetchOutcome.NetworkError(e.message ?: "Network error")
            }

            var nextRedirect: HttpUrl? = null
            val outcome: SubscriptionFetchOutcome? = response.use { resp ->
                if (resp.code in REDIRECT_STATUS_CODES) {
                    if (hop == MAX_SUBSCRIPTION_REDIRECTS) {
                        return@use SubscriptionFetchOutcome.NetworkError("Too many redirects")
                    }
                    val location = resp.header("Location")?.trim()?.takeIf { it.isNotEmpty() }
                        ?: return@use SubscriptionFetchOutcome.NetworkError("Missing redirect location")
                    val resolved = currentUrl.resolve(location)
                        ?: return@use SubscriptionFetchOutcome.BlockedByPolicy("Invalid redirect URL")
                    if (!resolved.scheme.equals("https", ignoreCase = true)) {
                        return@use SubscriptionFetchOutcome.BlockedByPolicy("Blocked HTTPS to HTTP redirect downgrade")
                    }
                    nextRedirect = resolved
                    return@use null
                }
                if (!resp.isSuccessful) {
                    return@use SubscriptionFetchOutcome.NetworkError("HTTP ${resp.code} while downloading subscription")
                }
                val body = resp.body
                    ?: return@use SubscriptionFetchOutcome.NetworkError("Empty response body")
                if (body.contentLength() > MAX_SUBSCRIPTION_BYTES) {
                    return@use SubscriptionFetchOutcome.BlockedByPolicy("Subscription exceeds 15 MiB limit")
                }
                val bodyBytes = try {
                    body.byteStream().use { input ->
                        FileIoUtils.readBytesBounded(
                            input = input,
                            maxBytes = MAX_SUBSCRIPTION_BYTES,
                            limitErrorMessage = { "Subscription exceeds 15 MiB limit" },
                        )
                    }
                } catch (e: IllegalArgumentException) {
                    return@use SubscriptionFetchOutcome.BlockedByPolicy(e.message ?: "Subscription exceeds 15 MiB limit")
                } catch (e: CancellationException) {
                    throw e
                } catch (e: Throwable) {
                    return@use SubscriptionFetchOutcome.NetworkError(e.message ?: "Failed reading subscription body")
                }
                val headersMap = buildMap {
                    for (i in 0 until resp.headers.size) {
                        val name = resp.headers.name(i).lowercase(Locale.US)
                        val value = resp.headers.value(i).trim()
                        if (value.isNotEmpty() && name !in this) {
                            put(name, value)
                        }
                    }
                }
                SubscriptionFetchOutcome.Ok(bodyBytes, headersMap)
            }
            if (outcome != null) return outcome
            currentUrl = nextRedirect ?: return SubscriptionFetchOutcome.NetworkError("Missing redirect target")
        }
        return SubscriptionFetchOutcome.NetworkError("Too many redirects")
    }

    private fun httpOrigin(url: HttpUrl): String {
        val scheme = url.scheme.lowercase(Locale.US)
        val host = url.host.lowercase(Locale.US)
        val defaultPort = HttpUrl.defaultPort(scheme)
        return if (url.port != defaultPort) {
            "$scheme://$host:${url.port}"
        } else {
            "$scheme://$host"
        }
    }

    suspend fun loadInstalledApps(): List<InstalledAppItem> = withContext(Dispatchers.IO) {
        val pm = context.packageManager
        val apps = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            pm.getInstalledApplications(PackageManager.ApplicationInfoFlags.of(0))
        } else {
            @Suppress("DEPRECATION")
            pm.getInstalledApplications(0)
        }
        apps.filter { it.packageName != context.packageName }
            .map { info ->
                InstalledAppItem(
                    packageName = info.packageName,
                    label = pm.getApplicationLabel(info)?.toString()?.ifBlank { info.packageName }
                        ?: info.packageName,
                    isSystem = (info.flags and ApplicationInfo.FLAG_SYSTEM) != 0,
                )
            }
            .sortedWith(compareBy<InstalledAppItem> { it.isSystem }.thenBy { it.label.lowercase() })
    }

    @SuppressLint("HardwareIds")
    private fun computeDeviceHwid(origin: String): String {
        val androidId = runCatching {
            Settings.Secure.getString(context.contentResolver, Settings.Secure.ANDROID_ID)
        }.getOrNull().orEmpty()
        val keySeed = "qzyrium-android:$androidId:${Build.BOARD}:${Build.MODEL}"
        val mac = Mac.getInstance("HmacSHA256")
        mac.init(SecretKeySpec(keySeed.toByteArray(Charsets.UTF_8), "HmacSHA256"))
        val digest = mac.doFinal(origin.toByteArray(Charsets.UTF_8))
        return digest.joinToString("") { "%02x".format(Locale.US, it) }
    }

    private fun writeAtomic(target: File, content: String) {
        FileIoUtils.writeTextAtomic(target, content, syncFd = true)
    }
}
