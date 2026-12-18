package com.qzyrium.vpn.data

import android.annotation.SuppressLint
import android.content.Context
import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import android.os.Build
import android.provider.Settings
import com.qzyrium.vpn.NativeCore
import com.qzyrium.vpn.core.NetworkClients
import com.qzyrium.vpn.core.ProfileLogoCache
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.contentOrNull
import okhttp3.Request
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.io.InputStream
import java.io.RandomAccessFile
import java.net.URI
import java.net.URLDecoder
import java.nio.channels.FileLock
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import java.security.MessageDigest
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
        private val CONTENT_DISPOSITION_FILENAME_REGEX =
            Regex("""filename\*?=([^;]+)""", RegexOption.IGNORE_CASE)
        private const val MAX_SUBSCRIPTION_BYTES = 15L * 1024L * 1024L
        private const val MAX_GEODATA_BYTES = 60L * 1024L * 1024L
        private const val MAX_BACKUP_BYTES = 20 * 1024 * 1024
        private val storageLock = Any()
        private var storageLockDepth = 0
    }

    private val json = Json {
        prettyPrint = true
        ignoreUnknownKeys = true
        encodeDefaults = true
    }

    private val httpClient = NetworkClients.sharedHttpClient.newBuilder()
        .connectTimeout(15, TimeUnit.SECONDS)
        .readTimeout(30, TimeUnit.SECONDS)
        .followRedirects(true)
        .build()

    private fun executeWithOptionalProxy(req: Request, proxyPort: Int?): okhttp3.Response {
        if (proxyPort != null && proxyPort in 1024..65535) {
            val proxied = runCatching {
                val proxyClient = httpClient.newBuilder()
                    .proxy(java.net.Proxy(java.net.Proxy.Type.HTTP, java.net.InetSocketAddress("127.0.0.1", proxyPort)))
                    .build()
                proxyClient.newCall(req).execute()
            }.getOrNull()
            if (proxied != null) return proxied
        }
        return httpClient.newCall(req).execute()
    }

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
        val sample = CustomThemePack(
            id = "arctic-ocean-custom",
            name = "Arctic Ocean (Custom)",
            mode = "dark",
            colors = linkedMapOf(
                "--background" to "#0c1118",
                "--foreground" to "#edf2f7",
                "--card" to "#131b26",
                "--primary" to "#38bdf8",
                "--primary-foreground" to "#08121c",
                "--secondary" to "#1b2636",
                "--muted" to "#16202e",
                "--muted-foreground" to "#94a3b8",
                "--border" to "#253447",
                "--sidebar" to "#0a0f16",
                "--success" to "#22c55e",
                "--warning" to "#f59e0b",
                "--destructive" to "#ef4444",
            ),
        )
        return json.encodeToString(sample)
    }

    private fun parseThemePackJson(rawJson: String): CustomThemePack {
        val obj = json.decodeFromString<JsonObject>(rawJson)
        val id = (obj["id"] as? JsonPrimitive)?.contentOrNull?.trim().orEmpty()
        val name = (obj["name"] as? JsonPrimitive)?.contentOrNull?.trim().orEmpty()
        val mode = ((obj["mode"] ?: obj["base"]) as? JsonPrimitive)
            ?.contentOrNull?.trim()?.lowercase()?.takeIf { it == "light" || it == "dark" } ?: "dark"
        val mapEl = (obj["colors"] ?: obj["tokens"]) as? JsonObject
            ?: error("Theme pack must contain 'colors' or 'tokens' object")

        require(isSafeId(id)) { "Invalid theme id: $id" }
        require(id.lowercase() !in setOf("system", "dark", "light")) { "Theme ID conflicts with built-in theme" }
        require(name.length in 1..80) { "Theme name must be 1-80 characters" }

        val colors = linkedMapOf<String, String>()
        for ((k, v) in mapEl) {
            val str = (v as? JsonPrimitive)?.contentOrNull?.trim() ?: continue
            if (k.startsWith("--") && k.length <= 64 && str.isNotBlank() && str.length <= 128) {
                colors[k] = str
            }
        }
        require(colors.isNotEmpty()) { "Theme pack has no valid CSS color tokens" }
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
            saveSettings(bundle.settings)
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
            executeWithOptionalProxy(req, proxyPort).use { resp ->
                require(resp.isSuccessful) { "HTTP ${resp.code} downloading $fileName" }
                val body = resp.body ?: error("Empty response")
                val declaredLen = body.contentLength()
                if (declaredLen > MAX_GEODATA_BYTES) {
                    error("File exceeds 60 MiB limit")
                }
                val dest = File(runDir, fileName)
                val tmp = File.createTempFile("$fileName-", ".tmp", runDir)
                try {
                    val written = copyStreamBounded(body.byteStream(), tmp, MAX_GEODATA_BYTES)
                    require(written >= 1024L) { "Downloaded file is unexpectedly small ($written bytes)" }
                    if (!tmp.renameTo(dest)) {
                        tmp.copyTo(dest, overwrite = true)
                        tmp.delete()
                    }
                    if (target == "geoip") {
                        // Mirror to `Country.mmdb` (capital C) because Mihomo opens `Country.mmdb` on Android.
                        val mmdbCapital = File(runDir, "Country.mmdb")
                        val mirrorTmp = File.createTempFile("Country.mmdb-", ".tmp", runDir)
                        try {
                            dest.copyTo(mirrorTmp, overwrite = true)
                            if (!mirrorTmp.renameTo(mmdbCapital)) {
                                mirrorTmp.copyTo(mmdbCapital, overwrite = true)
                                mirrorTmp.delete()
                            }
                        } catch (e: Exception) {
                            mirrorTmp.delete()
                            throw e
                        }
                    }
                    written
                } catch (e: Exception) {
                    tmp.delete()
                    throw e
                }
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
            require(cleanUrl.startsWith("http://", ignoreCase = true) || cleanUrl.startsWith("https://", ignoreCase = true)) {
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

            executeWithOptionalProxy(reqBuilder.build(), proxyPort).use { resp ->
                require(resp.isSuccessful) { "HTTP ${resp.code} while downloading subscription" }
                val body = resp.body ?: error("Empty response body")
                if (body.contentLength() > MAX_SUBSCRIPTION_BYTES) {
                    error("Subscription exceeds 15 MiB limit")
                }
                val bodyBytes = readBytesBounded(body.byteStream(), MAX_SUBSCRIPTION_BYTES)
                val raw = bodyBytes.toString(Charsets.UTF_8)
                val converted = NativeCore.safeConvertSubscription(raw)
                require(converted.isNotBlank()) { "Converted profile is empty" }

                val usage = parseSubscriptionUserInfo(resp.header("subscription-userinfo"))
                val headerTitle = decodeHeaderTitle(
                    resp.header("profile-title") ?: resp.header("x-profile-title"),
                    resp.header("content-disposition"),
                )
                val announcement = decodeHeaderBase64(
                    resp.header("announce")
                        ?: resp.header("profile-announce")
                        ?: resp.header("x-announce"),
                )
                val headerLogo = parseHeaderLogo(
                    resp.header("profile-logo")
                        ?: resp.header("x-profile-logo")
                        ?: resp.header("profile-icon")
                        ?: resp.header("x-profile-icon"),
                ) ?: extractYamlCommentLogo(raw)

                // Pre-fetch and cache the provider logo on disk (non-fatal if unavailable).
                if (headerLogo != null) {
                    runCatching { ProfileLogoCache.loadOrFetch(context, headerLogo, forceRefresh = existingId != null) }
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

    private fun parseSubscriptionUserInfo(header: String?): SubscriptionUsage? {
        if (header.isNullOrBlank()) return null
        var upload = 0L
        var download = 0L
        var total = 0L
        var expire: Long? = null
        header.split(";").forEach { part ->
            val kv = part.trim().split("=", limit = 2)
            if (kv.size == 2) {
                val rawVal = kv[1].trim()
                val value = rawVal.toLongOrNull() ?: rawVal.toDoubleOrNull()?.toLong() ?: return@forEach
                val clamped = value.coerceAtLeast(0L)
                when (kv[0].trim().lowercase()) {
                    "upload" -> upload = clamped
                    "download" -> download = clamped
                    "total" -> total = clamped
                    "expire" -> if (clamped > 0L) {
                        expire = if (clamped > 10_000_000_000L) clamped / 1000L else clamped
                    }
                }
            }
        }
        if (total <= 0L && upload <= 0L && download <= 0L && expire == null) return null
        return SubscriptionUsage(upload = upload, download = download, total = total, expire = expire)
    }

    private fun decodeHeaderBase64(raw: String?): String? {
        val cleaned = raw?.trim()?.takeIf { it.isNotBlank() } ?: return null
        if (cleaned.startsWith("base64:", ignoreCase = true)) {
            return runCatching {
                val b64 = cleaned.substringAfter(":")
                String(android.util.Base64.decode(b64, android.util.Base64.DEFAULT), Charsets.UTF_8)
                    .trim()
                    .takeIf { it.isNotBlank() }
            }.getOrNull()
        }
        return cleaned
    }

    private fun parseHeaderLogo(raw: String?): String? {
        val decoded = decodeHeaderBase64(raw) ?: return null
        val trimmed = decoded.trim()
        return if (
            trimmed.startsWith("https://", ignoreCase = true) ||
            trimmed.startsWith("http://", ignoreCase = true) ||
            trimmed.startsWith("data:image/", ignoreCase = true)
        ) {
            trimmed
        } else {
            null
        }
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
                parseHeaderLogo(rest.substring(idx + 1))?.let { return it }
            }
        }
        return null
    }

    private fun decodeHeaderTitle(profileTitle: String?, contentDisposition: String?): String? {
        decodeHeaderBase64(profileTitle)?.let { return it }
        if (!contentDisposition.isNullOrBlank()) {
            val match = CONTENT_DISPOSITION_FILENAME_REGEX.find(contentDisposition)
            val raw = match?.groupValues?.getOrNull(1)?.trim()?.trim('"') ?: return null
            val stripped = raw.removePrefix("UTF-8''").removePrefix("utf-8''")
            val decoded = runCatching { URLDecoder.decode(stripped, "UTF-8") }.getOrDefault(stripped)
            return decoded.trim().takeIf { it.isNotBlank() }
        }
        return null
    }

    private fun copyStreamBounded(input: InputStream, dest: File, maxBytes: Long): Long {
        var total = 0L
        val buf = ByteArray(16 * 1024)
        dest.outputStream().use { out ->
            while (true) {
                val n = input.read(buf)
                if (n <= 0) break
                total += n
                if (total > maxBytes) {
                    error("Response exceeds ${maxBytes / (1024 * 1024)} MiB limit")
                }
                out.write(buf, 0, n)
            }
        }
        return total
    }

    private fun readBytesBounded(input: InputStream, maxBytes: Long): ByteArray {
        var total = 0L
        val buf = ByteArray(16 * 1024)
        val out = ByteArrayOutputStream()
        while (true) {
            val n = input.read(buf)
            if (n <= 0) break
            total += n
            if (total > maxBytes) {
                error("Response exceeds ${maxBytes / (1024 * 1024)} MiB limit")
            }
            out.write(buf, 0, n)
        }
        return out.toByteArray()
    }

    private fun writeAtomic(target: File, content: String) {
        val parent = target.parentFile ?: error("Missing parent dir for ${target.path}")
        parent.mkdirs()
        val tmp = File.createTempFile("${target.name}-", ".tmp", parent)
        try {
            FileOutputStream(tmp).use { fos ->
                fos.write(content.toByteArray(Charsets.UTF_8))
                fos.flush()
                runCatching { fos.fd.sync() }
            }
            if (tmp.renameTo(target)) return
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                val moved = runCatching {
                    Files.move(
                        tmp.toPath(),
                        target.toPath(),
                        StandardCopyOption.REPLACE_EXISTING,
                        StandardCopyOption.ATOMIC_MOVE,
                    )
                    true
                }.getOrDefault(false)
                if (moved) return
            }
            if (!tmp.renameTo(target)) {
                throw IOException("Failed to atomically replace ${target.name}")
            }
        } catch (e: Exception) {
            tmp.delete()
            throw e
        }
    }
}
