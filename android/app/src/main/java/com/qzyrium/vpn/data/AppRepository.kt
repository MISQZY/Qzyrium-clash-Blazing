package com.qzyrium.vpn.data

import android.annotation.SuppressLint
import android.content.Context
import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import android.os.Build
import android.provider.Settings
import com.qzyrium.vpn.NativeCore
import com.qzyrium.vpn.SubscriptionMetadataDto
import com.qzyrium.vpn.core.FileIoUtils
import com.qzyrium.vpn.core.JsonFormats
import com.qzyrium.vpn.core.NetworkClients
import com.qzyrium.vpn.core.ProfileLogoCache
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.contentOrNull
import okhttp3.Request
import java.io.File
import java.io.RandomAccessFile
import java.net.URI
import java.nio.channels.FileLock
import java.security.MessageDigest
import java.util.Locale
import java.util.UUID
import java.util.concurrent.TimeUnit

@Serializable
private data class ProfileIndexStore(
    val activeId: String? = null,
    val profiles: List<ProfileItem> = emptyList(),
)

@Serializable
private data class AndroidBackupBundle(
    val version: Int = 1,
    val exportedAt: Long = System.currentTimeMillis(),
    val settings: AppSettings = AppSettings(),
    val activeProfileId: String? = null,
    val profiles: List<ProfileItem> = emptyList(),
    val profileContents: Map<String, String> = emptyMap(),
)

/**
 * Local storage & subscription importer matching Qzyrium desktop semantics
 * (subscription-userinfo parsing, HWID headers, offline YAML storage, settings JSON).
 */
class AppRepository(private val context: Context) {

    companion object {
        private val SAFE_ID_REGEX = Regex("^[a-zA-Z0-9_-]{1,64}$")
        private const val MAX_SUBSCRIPTION_BYTES = 15L * 1024L * 1024L
        private const val MAX_GEODATA_BYTES = 60L * 1024L * 1024L
        private const val MAX_BACKUP_BYTES = 20 * 1024 * 1024
        private val storageLock = Any()
        private var storageLockDepth = 0
    }

    private val json get() = JsonFormats.Pretty

    private val httpClient = NetworkClients.sharedHttpClient.newBuilder()
        .connectTimeout(15, TimeUnit.SECONDS)
        .readTimeout(30, TimeUnit.SECONDS)
        .followRedirects(true)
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

    private fun isSafeId(id: String): Boolean = SAFE_ID_REGEX.matches(id)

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

    private fun fallbackParseThemePackJson(rawJson: String): CustomThemePack {
        val obj = json.decodeFromString<JsonObject>(rawJson)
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

    fun loadSettings(): AppSettings = withStorageLock {
        if (!settingsFile.exists()) return AppSettings()
        runCatching {
            sanitizeSettings(json.decodeFromString<AppSettings>(settingsFile.readText()))
        }.getOrElse { AppSettings() }
    }

    fun saveSettings(settings: AppSettings) = withStorageLock {
        writeAtomic(settingsFile, json.encodeToString(sanitizeSettings(settings)))
    }

    private fun sanitizeSettings(settings: AppSettings): AppSettings {
        val mixed = settings.mixedPort.coerceIn(1024, 65535)
        var ctrl = settings.controllerPort.coerceIn(1024, 65535)
        if (ctrl == mixed) {
            ctrl = if (mixed < 65535) mixed + 1 else mixed - 1
        }
        return settings.copy(
            mixedPort = mixed,
            controllerPort = ctrl,
            logLevel = sanitizeLogLevel(settings.logLevel),
            delayTestTimeoutMs = settings.delayTestTimeoutMs.coerceIn(500, 30_000),
        )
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

    fun exportBackupJson(): String = withStorageLock {
        val settings = loadSettings()
        val (activeId, profiles) = loadProfiles()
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
            ),
        )
    }

    fun importBackupJson(rawJson: String): Result<Int> = runCatching {
        require(rawJson.toByteArray(Charsets.UTF_8).size <= MAX_BACKUP_BYTES) {
            "Backup file exceeds 20 MiB limit"
        }
        val bundle = json.decodeFromString<AndroidBackupBundle>(rawJson)
        val safeProfiles = bundle.profiles
            .filter { isSafeId(it.id) }
            .distinctBy { it.id }
        val validIds = safeProfiles.map { it.id }.toSet()

        withStorageLock {
            val cleanedSettings = bundle.settings.let { s ->
                val bgPath = s.customBackgroundPath?.trim()?.takeIf { it.isNotEmpty() }
                if (bgPath != null && !File(bgPath).isFile) {
                    s.copy(customBackgroundPath = null)
                } else {
                    s
                }
            }
            saveSettings(cleanedSettings)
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

    suspend fun downloadGeodataFile(target: String, proxyPort: Int? = null): Result<Long> = withContext(Dispatchers.IO) {
        runCatching {
            val (fileName, url) = when (target) {
                "geoip" -> "country.mmdb" to "https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest/country.mmdb"
                "geoip-dat" -> "geoip.dat" to "https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest/geoip.dat"
                else -> "geosite.dat" to "https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest/geosite.dat"
            }
            val req = Request.Builder().url(url).header("User-Agent", "QzyriumClash/Android").build()
            NetworkClients.executeWithOptionalProxy(httpClient, req, proxyPort).use { resp ->
                require(resp.isSuccessful) { "HTTP ${resp.code} downloading $fileName" }
                val body = resp.body ?: error("Empty response")
                val declaredLen = body.contentLength()
                if (declaredLen > MAX_GEODATA_BYTES) {
                    error("File exceeds 60 MiB limit")
                }
                val dest = File(runDir, fileName)
                var written = 0L
                FileIoUtils.writeAtomic(dest, allowCopyFallback = true) { out ->
                    written = FileIoUtils.copyBounded(body.byteStream(), out, MAX_GEODATA_BYTES)
                    require(written >= 1024L) { "Downloaded file is unexpectedly small ($written bytes)" }
                }
                if (target == "geoip") {
                    // Mirror to `Country.mmdb` (capital C) because Mihomo opens `Country.mmdb` on Android.
                    val mmdbCapital = File(runDir, "Country.mmdb")
                    FileIoUtils.writeAtomic(mmdbCapital, allowCopyFallback = true) { out ->
                        dest.inputStream().use { input -> input.copyTo(out) }
                    }
                }
                written
            }
        }
    }

    suspend fun importLocalYaml(
        name: String,
        rawContent: String,
    ): Result<ProfileItem> = withContext(Dispatchers.IO) {
        runCatching {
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
        runCatching {
            val cleanUrl = url.trim()
            require(cleanUrl.isHttpUrl()) {
                "Subscription URL must start with http:// or https://"
            }
            val settings = loadSettings()
            val reqBuilder = Request.Builder()
                .url(cleanUrl)
                .header("User-Agent", settings.userAgent.ifBlank { "clash.meta/qzyrium" })
                .header("Accept", "*/*")

            if (sendHwid) {
                reqBuilder.header("x-hwid", computeDeviceHwid())
                reqBuilder.header("x-device-os", "Android")
                reqBuilder.header("x-ver-os", Build.VERSION.RELEASE ?: "14")
                reqBuilder.header("x-device-model", "${Build.MANUFACTURER} ${Build.MODEL}".trim())
            }

            NetworkClients.executeWithOptionalProxy(httpClient, reqBuilder.build(), proxyPort).use { resp ->
                require(resp.isSuccessful) { "HTTP ${resp.code} while downloading subscription" }
                val body = resp.body ?: error("Empty response body")
                if (body.contentLength() > MAX_SUBSCRIPTION_BYTES) {
                    error("Subscription exceeds 15 MiB limit")
                }
                val bodyBytes = FileIoUtils.readBytesBounded(body.byteStream(), MAX_SUBSCRIPTION_BYTES)
                val raw = bodyBytes.toString(Charsets.UTF_8)
                val converted = NativeCore.safeConvertSubscription(raw)
                require(converted.isNotBlank()) { "Converted profile is empty" }

                val headersMap = buildMap {
                    for (i in 0 until resp.headers.size) {
                        val name = resp.headers.name(i).lowercase(Locale.US)
                        val value = resp.headers.value(i).trim()
                        if (value.isNotEmpty() && name !in this) {
                            put(name, value)
                        }
                    }
                }
                val meta = NativeCore.safeParseSubscriptionMetadata(headersMap, raw)
                    ?: fallbackSubscriptionMetadata(headersMap)
                val usage = meta.toSubscriptionUsage()
                val headerTitle = meta.title?.trim()?.takeIf { it.isNotEmpty() }
                val announcement = meta.announce?.trim()?.takeIf { it.isNotEmpty() }
                val headerLogo = meta.profileLogo?.trim()?.takeIf { it.isValidLogoUrl() }
                    ?: (headersMap["profile-icon"] ?: headersMap["x-profile-icon"])?.takeIf { it.isValidLogoUrl() }
                    ?: extractYamlCommentLogo(raw)
                val headerBackground = meta.profileBackground?.trim()?.takeIf { it.isValidLogoUrl() }

                // Pre-fetch and cache the provider logo on disk (non-fatal if unavailable).
                if (headerLogo != null) {
                    runCatching {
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
                        ?: runCatching { URI(cleanUrl).host }.getOrNull()
                        ?: "Subscription"

                    writeAtomic(profileYamlFile(id), converted)

                    val item = ProfileItem(
                        id = id,
                        name = resolvedName,
                        url = cleanUrl,
                        updatedAt = System.currentTimeMillis(),
                        usage = usage,
                        customRules = existing?.customRules ?: emptyList(),
                        sendHwid = sendHwid,
                        announcement = announcement,
                        logo = headerLogo ?: existing?.logo,
                        background = headerBackground ?: existing?.background,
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
    private fun computeDeviceHwid(): String {
        val androidId = runCatching {
            Settings.Secure.getString(context.contentResolver, Settings.Secure.ANDROID_ID)
        }.getOrNull().orEmpty()
        val seed = "qzyrium-android:$androidId:${Build.BOARD}:${Build.MODEL}"
        val digest = MessageDigest.getInstance("SHA-256").digest(seed.toByteArray())
        return digest.take(16).joinToString("") { "%02x".format(it) }
    }

    private fun String.isValidLogoUrl(): Boolean =
        isHttpUrl() || startsWith("data:image/", ignoreCase = true)

    private fun SubscriptionMetadataDto.toSubscriptionUsage(): SubscriptionUsage? {
        val up = (upload ?: 0L).coerceAtLeast(0L)
        val down = (download ?: 0L).coerceAtLeast(0L)
        val tot = (total ?: 0L).coerceAtLeast(0L)
        val exp = expire?.takeIf { it > 0L }?.let { if (it > 10_000_000_000L) it / 1000L else it }
        if (tot <= 0L && up <= 0L && down <= 0L && exp == null) return null
        return SubscriptionUsage(upload = up, download = down, total = tot, expire = exp)
    }

    /** Minimal fallback used only when `libqzyrium_mobile.so` is unavailable or predates `parseSubscriptionMetadata`. */
    private fun fallbackSubscriptionMetadata(headers: Map<String, String>): SubscriptionMetadataDto {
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

        return SubscriptionMetadataDto(
            title = plainHeader("profile-title", "x-profile-title"),
            upload = upload,
            download = download,
            total = total,
            expire = expire,
            profileLogo = plainHeader("profile-logo", "x-profile-logo")?.takeIf { it.isValidLogoUrl() },
            profileBackground = plainHeader("profile-background", "x-profile-background")?.takeIf { it.isValidLogoUrl() },
            announce = plainHeader("announce", "profile-announce", "x-announce"),
        )
    }

    private fun extractYamlCommentLogo(content: String): String? {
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

    private fun writeAtomic(target: File, content: String) {
        FileIoUtils.writeTextAtomic(target, content, syncFd = true)
    }
}
