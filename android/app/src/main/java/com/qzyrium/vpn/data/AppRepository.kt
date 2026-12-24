package com.qzyrium.vpn.data

import android.annotation.SuppressLint
import android.content.Context
import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import android.os.Build
import android.provider.Settings
import com.qzyrium.vpn.NativeCore
import com.qzyrium.vpn.SubscriptionMetadataDto
import com.qzyrium.vpn.core.AppConstants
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
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.contentOrNull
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

/**
 * Local storage & subscription importer matching Qzyrium desktop semantics
 * (subscription-userinfo parsing, HWID headers, offline YAML storage, settings JSON).
 */
class AppRepository(private val context: Context) {

    companion object {
        internal const val ANDROID_BACKUP_FORMAT = BackupBundleCodec.ANDROID_BACKUP_FORMAT
        internal const val DESKTOP_BACKUP_FORMAT = BackupBundleCodec.DESKTOP_BACKUP_FORMAT
        internal const val MAX_BACKUP_IMPORT_BYTES = 100L * 1024L * 1024L
        private val SAFE_ID_REGEX = Regex("^[a-zA-Z0-9_-]{1,128}$")
        private val WINDOWS_RESERVED_IDS = setOf(
            "CON", "PRN", "AUX", "NUL",
            "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9",
            "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
        )
        private const val MAX_SUBSCRIPTION_BYTES = 15L * 1024L * 1024L
        private const val MAX_SUBSCRIPTION_REDIRECTS = 5
        private const val MAX_SELECTED_GROUP_PROXIES = 100
        private val REDIRECT_STATUS_CODES = setOf(301, 302, 303, 307, 308)
        private val storageLock = Any()
        private var storageLockDepth = 0

        private val subscriptionBaseClient: OkHttpClient by lazy {
            NetworkClients.sharedHttpClient.newBuilder()
                .connectTimeout(15, TimeUnit.SECONDS)
                .readTimeout(30, TimeUnit.SECONDS)
                .followRedirects(false)
                .followSslRedirects(false)
                .build()
        }

        private val subscriptionDirectClient: OkHttpClient by lazy {
            subscriptionBaseClient.newBuilder()
                .dns(SafeImageLoader.safeDns)
                .build()
        }

        internal fun isSafeId(id: String): Boolean =
            SAFE_ID_REGEX.matches(id) && id.uppercase(Locale.US) !in WINDOWS_RESERVED_IDS

        internal fun sanitizeAsciiHeaderValue(raw: String?, fallback: String, maxLen: Int): String {
            val cleaned = raw.orEmpty()
                .filter { ch -> ch.code in 0x20..0x7E }
                .trim()
                .take(maxLen)
            return cleaned.ifEmpty { fallback }
        }

        internal fun sanitizeUserAgent(raw: String): String =
            sanitizeAsciiHeaderValue(raw, AppConstants.DEFAULT_SUBSCRIPTION_USER_AGENT, 256)

        internal fun sanitizeDelayTestUrl(raw: String): String {
            val trimmed = raw.trim()
            val parsed = trimmed.toHttpUrlOrNull() ?: return AppConstants.DEFAULT_DELAY_TEST_URL
            val schemeOk = parsed.scheme.equals("https", ignoreCase = true) ||
                parsed.scheme.equals("http", ignoreCase = true)
            if (!schemeOk) return AppConstants.DEFAULT_DELAY_TEST_URL
            if (parsed.username.isNotEmpty() || parsed.password.isNotEmpty()) return AppConstants.DEFAULT_DELAY_TEST_URL
            if (SafeImageLoader.isBlockedHostSyntax(parsed.host)) return AppConstants.DEFAULT_DELAY_TEST_URL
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
        ): List<CustomThemePack> = BackupBundleCodec.sanitizeBackupCustomThemes(themes, validator)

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
                autoTestIntervalSec = settings.autoTestIntervalSec.coerceIn(300, 86_400),
                autoTestMaxNodes = settings.autoTestMaxNodes.coerceIn(0, 500),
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

        private fun String.isValidLogoUrl(): Boolean = BackupBundleCodec.isValidProfileLogoUrl(this)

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
                updateInterval = plainHeader("profile-update-interval", "x-profile-update-interval")
                    ?.toIntOrNull()
                    ?.takeIf { it in 1..8760 }
                    ?.let { it * 60 },
                profileLogo = plainHeader("profile-logo", "x-profile-logo", "profile-icon", "x-profile-icon")?.takeIf { it.isValidLogoUrl() },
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
            val updateIntervalHours = meta.updateInterval
                ?.takeIf { it > 0 }
                ?.let { (it + 59) / 60 }
                ?.let { sanitizeUpdateIntervalHours(it) }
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

        internal fun parseBackupBundle(plainJson: String): AndroidBackupBundle =
            BackupBundleCodec.parseBackupBundle(plainJson)
    }

    private sealed class SubscriptionFetchOutcome {
        data class Ok(val bodyBytes: ByteArray, val headersMap: Map<String, String>) : SubscriptionFetchOutcome()
        data class BlockedByPolicy(val reason: String) : SubscriptionFetchOutcome()
        data class NetworkError(val reason: String) : SubscriptionFetchOutcome()
    }

    private val json get() = JsonFormats.Pretty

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
                if (file.length() > AppConstants.MAX_THEME_IMPORT_BYTES.toLong()) return@runCatching null
                parseThemePackJson(file.readText(Charsets.UTF_8))
            }.getOrNull()
        }.sortedBy { it.name.lowercase() }
    }

    fun importCustomThemeJson(rawJson: String): Result<CustomThemePack> = runCatching {
        require(rawJson.toByteArray(Charsets.UTF_8).size <= AppConstants.MAX_THEME_IMPORT_BYTES) { "Theme JSON exceeds 256 KiB" }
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
            BackupBundleCodec.encodeBackupBundle(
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
        require(com.qzyrium.vpn.BackupCryptoFallback.utf8ByteLength(rawJson) <= MAX_BACKUP_IMPORT_BYTES) {
            "Backup file exceeds 100 MiB limit"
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
        for (profile in safeProfiles) {
            val yaml = bundle.profileContents[profile.id]
            require(!yaml.isNullOrBlank()) {
                "Backup is missing YAML content for profile '${profile.name}' (${profile.id})"
            }
        }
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
            val validActive = bundle.activeProfileId?.takeIf { it in validIds }
                ?: safeProfiles.firstOrNull()?.id

            val prevSettingsBytes = settingsFile.takeIf { it.isFile }?.readBytes()
            val prevIndexBytes = indexFile.takeIf { it.isFile }?.readBytes()
            val rollbackDir = File(baseDir, ".backup_rollback_${UUID.randomUUID()}")
            val backedUpThemes = mutableMapOf<File, File>()
            val createdThemes = mutableListOf<File>()
            val backedUpProfiles = mutableMapOf<File, File>()
            val createdProfiles = mutableListOf<File>()

            try {
                for (pack in safeThemes) {
                    val outFile = File(themesDir, "${requireSafeId(pack.id)}.json")
                    if (outFile.isFile) {
                        val backupFile = File(rollbackDir, "theme_${outFile.name}")
                        backupFile.parentFile?.mkdirs()
                        outFile.copyTo(backupFile, overwrite = true)
                        backedUpThemes[outFile] = backupFile
                    } else {
                        createdThemes.add(outFile)
                    }
                    writeAtomic(outFile, json.encodeToString(pack))
                }
                for (profile in safeProfiles) {
                    val yaml = bundle.profileContents[profile.id]
                        ?: error("Backup is missing YAML content for profile '${profile.name}' (${profile.id})")
                    val outFile = profileYamlFile(profile.id)
                    if (outFile.isFile) {
                        val backupFile = File(rollbackDir, "profile_${outFile.name}")
                        backupFile.parentFile?.mkdirs()
                        outFile.copyTo(backupFile, overwrite = true)
                        backedUpProfiles[outFile] = backupFile
                    } else {
                        createdProfiles.add(outFile)
                    }
                    writeAtomic(outFile, yaml)
                }
                // Persist settings.json and profiles_index.json only after all theme/profile files succeed.
                saveSettings(cleanedSettings)
                saveIndexLocked(validActive, safeProfiles)
            } catch (t: Throwable) {
                for (created in createdThemes) {
                    runCatching { created.delete() }
                }
                for ((target, backup) in backedUpThemes) {
                    runCatching {
                        FileIoUtils.writeAtomic(target, allowCopyFallback = true) { out ->
                            backup.inputStream().use { input -> input.copyTo(out) }
                        }
                    }
                }
                for (created in createdProfiles) {
                    runCatching { created.delete() }
                }
                for ((target, backup) in backedUpProfiles) {
                    runCatching {
                        FileIoUtils.writeAtomic(target, allowCopyFallback = true) { out ->
                            backup.inputStream().use { input -> input.copyTo(out) }
                        }
                    }
                }
                runCatching {
                    if (prevSettingsBytes != null) {
                        FileIoUtils.writeAtomic(settingsFile, allowCopyFallback = true) { out ->
                            out.write(prevSettingsBytes)
                        }
                    } else {
                        settingsFile.delete()
                    }
                }
                runCatching {
                    if (prevIndexBytes != null) {
                        FileIoUtils.writeAtomic(indexFile, allowCopyFallback = true) { out ->
                            out.write(prevIndexBytes)
                        }
                    } else {
                        indexFile.delete()
                    }
                }
                throw t
            } finally {
                runCatching { rollbackDir.deleteRecursively() }
            }

            // Remove orphaned YAML files only after the restored settings and index are persisted.
            profilesDir.listFiles { f -> f.isFile && f.extension.equals("yaml", ignoreCase = true) }
                ?.forEach { file ->
                    if (file.nameWithoutExtension !in validIds) {
                        file.delete()
                    }
                }
        }
        safeProfiles.size
    }

    private fun yamlHasUrlTestGroup(yaml: String?): Boolean {
        if (yaml.isNullOrBlank()) return false
        return yaml.lineSequence().any { raw ->
            val t = raw.trim().removePrefix("-").trim()
            t.startsWith("type:") && t.substringAfter(':').trim().trim('"', '\'').equals("url-test", ignoreCase = true)
        }
    }

    suspend fun importLocalYaml(
        name: String,
        rawContent: String,
        includeAutoGroup: Boolean? = null,
    ): Result<ProfileItem> = withContext(Dispatchers.IO) {
        runCatchingCancellable {
            val settings = loadSettings()
            val effectiveIncludeAuto = includeAutoGroup ?: settings.uriImportAutoGroup
            val converted = NativeCore.safeConvertSubscription(
                raw = rawContent.trim(),
                includeAutoGroup = effectiveIncludeAuto,
                autoIntervalSecs = settings.autoTestIntervalSec,
                autoMaxCandidates = settings.autoTestMaxNodes,
            )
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
        includeAutoGroup: Boolean? = null,
        requireExisting: Boolean = false,
        expectedUrl: String? = null,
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
            val effectiveIncludeAuto = includeAutoGroup
                ?: existingId?.let { eid -> yamlHasUrlTestGroup(readProfileYaml(eid)) }
                ?: settings.uriImportAutoGroup
            val ua = sanitizeUserAgent(settings.userAgent)
            val validProxyPort = proxyPort?.takeIf { it in 1024..65535 }

            val nativeFetch = if (NativeCore.isLoaded) {
                NativeCore.safeFetchSubscription(
                    url = cleanUrl,
                    userAgent = ua,
                    hwidSalt = if (sendHwid) computeDeviceHwidSalt() else "",
                    proxyUrl = validProxyPort?.let { "http://127.0.0.1:$it" }.orEmpty(),
                    includeAutoGroup = effectiveIncludeAuto,
                    autoIntervalSecs = settings.autoTestIntervalSec,
                    autoMaxCandidates = settings.autoTestMaxNodes,
                )
            } else {
                null
            }
            if (nativeFetch != null && !nativeFetch.ok) {
                error(
                    nativeFetch.error?.takeIf { it.isNotBlank() }
                        ?: if (nativeFetch.securityPolicy) {
                            "Subscription blocked by security policy"
                        } else {
                            "Failed to fetch subscription"
                        },
                )
            }

            val raw: String
            val converted: String
            val headersMap: Map<String, String>
            val meta: SubscriptionMetadataDto
            if (nativeFetch != null && nativeFetch.ok) {
                val nativeYaml = nativeFetch.yaml?.takeIf { it.isNotBlank() }
                    ?: error("Converted profile is empty")
                raw = nativeYaml
                converted = nativeYaml
                headersMap = emptyMap()
                meta = nativeFetch.metadata
                    ?: NativeCore.safeParseSubscriptionMetadata(headersMap, raw)
                    ?: fallbackSubscriptionMetadata(headersMap)
            } else {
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

                raw = fetched.bodyBytes.toString(Charsets.UTF_8)
                converted = NativeCore.safeConvertSubscription(
                    raw = raw,
                    includeAutoGroup = effectiveIncludeAuto,
                    autoIntervalSecs = settings.autoTestIntervalSec,
                    autoMaxCandidates = settings.autoTestMaxNodes,
                )
                require(converted.isNotBlank()) { "Converted profile is empty" }

                headersMap = fetched.headersMap
                meta = NativeCore.safeParseSubscriptionMetadata(headersMap, raw)
                    ?: fallbackSubscriptionMetadata(headersMap)
            }
            val headerTitle = meta.title?.trim()?.takeIf { it.isNotEmpty() }
            val headerLogo = meta.profileLogo?.trim()?.takeIf { it.isValidLogoUrl() }
                ?: (headersMap["profile-icon"] ?: headersMap["x-profile-icon"])?.trim()?.takeIf { it.isValidLogoUrl() }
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
                if (requireExisting && existing == null) {
                    throw IllegalStateException("Profile no longer exists")
                }
                if (expectedUrl != null && existing != null && existing.url != expectedUrl) {
                    throw IllegalStateException("Profile URL changed during refresh")
                }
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
                    cleanUrl = if (expectedUrl != null && existing != null) existing.url ?: cleanUrl else cleanUrl,
                    sendHwid = if (expectedUrl != null && existing != null) existing.sendHwid else sendHwid,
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
    private fun computeDeviceHwidSalt(): String {
        val androidId = runCatching {
            Settings.Secure.getString(context.contentResolver, Settings.Secure.ANDROID_ID)
        }.getOrNull().orEmpty()
        return "qzyrium-android:$androidId:${Build.BOARD}:${Build.MODEL}"
    }

    private fun computeDeviceHwid(origin: String): String {
        val keySeed = computeDeviceHwidSalt()
        val mac = Mac.getInstance("HmacSHA256")
        mac.init(SecretKeySpec(keySeed.toByteArray(Charsets.UTF_8), "HmacSHA256"))
        val digest = mac.doFinal(origin.toByteArray(Charsets.UTF_8))
        return digest.joinToString("") { "%02x".format(Locale.US, it) }
    }

    private fun writeAtomic(target: File, content: String) {
        FileIoUtils.writeTextAtomic(target, content, syncFd = true)
    }
}
