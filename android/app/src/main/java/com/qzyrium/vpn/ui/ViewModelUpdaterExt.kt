package com.qzyrium.vpn.ui

import android.app.Application
import android.content.Context
import android.os.Build
import androidx.lifecycle.viewModelScope
import com.qzyrium.vpn.BuildConfig
import com.qzyrium.vpn.core.NetworkClients
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.contentOrNull
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.Request
import java.io.IOException
import java.util.concurrent.TimeUnit

private const val GITHUB_RELEASES_URL = "https://github.com/MISQZY/Qzyrium-clash-Blazing/releases"
private val SHA256_HEX_REGEX = Regex("^[0-9a-f]{64}$")
private const val KEY_LAST_UPDATE_CHECK_MS = "last_update_check_ms"
private const val KEY_CACHED_UPDATE_VER = "cached_update_version"
private const val KEY_CACHED_UPDATE_URL = "cached_update_url"
private const val KEY_CACHED_UPDATE_SHA = "cached_update_sha256"
private const val KEY_CACHED_UPDATE_NOTES = "cached_update_notes"
private const val SILENT_UPDATE_MIN_INTERVAL_MS = 6L * 60L * 60L * 1000L
private val ALLOWED_UPDATE_HOSTS = setOf(
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
)

private data class AndroidReleaseInfo(
    val version: String,
    val downloadUrl: String?,
    val sha256: String?,
    val notes: String?,
)

private data class ReleaseAssetInfo(
    val name: String,
    val url: String,
    val sha256: String? = null,
)

internal fun QzyriumViewModel.executeUpdateRequest(req: Request): okhttp3.Response {
    val proxyPort = activeVpnMixedPort()
    if (proxyPort != null && proxyPort in 1024..65535) {
        val proxied = runCatching {
            updateHttpClient.newBuilder()
                .proxy(java.net.Proxy(java.net.Proxy.Type.HTTP, java.net.InetSocketAddress("127.0.0.1", proxyPort)))
                .build()
                .newCall(req)
                .execute()
        }.getOrNull()
        if (proxied != null) return proxied
    }
    return updateHttpClient.newCall(req).execute()
}

internal fun QzyriumViewModel.performCheckAppUpdate(silent: Boolean) {
    if (_uiState.value.checkingAppUpdate) return
    if (silent) {
        val prefs = getApplication<Application>()
            .getSharedPreferences(QzyriumViewModel.PREFS_CACHE_NAME, Context.MODE_PRIVATE)
        val lastCheck = prefs.getLong(KEY_LAST_UPDATE_CHECK_MS, 0L)
        if (lastCheck > 0L && System.currentTimeMillis() - lastCheck < SILENT_UPDATE_MIN_INTERVAL_MS) {
            initialUpdateCheckSucceeded = true
            val cachedVer = prefs.getString(KEY_CACHED_UPDATE_VER, null)?.trim().orEmpty()
            val current = BuildConfig.VERSION_NAME.trim().trimStart('v', 'V')
            if (cachedVer.isNotBlank() && compareSemver(cachedVer, current) > 0) {
                _uiState.update {
                    it.copy(
                        appUpdateVersion = cachedVer,
                        appUpdateUrl = prefs.getString(KEY_CACHED_UPDATE_URL, null),
                        appUpdateSha256 = prefs.getString(KEY_CACHED_UPDATE_SHA, null),
                        appUpdateNotes = prefs.getString(KEY_CACHED_UPDATE_NOTES, null)?.takeIf { n -> n.isNotBlank() },
                    )
                }
            }
            return
        }
    }
    viewModelScope.launch(Dispatchers.IO) {
        _uiState.update { it.copy(checkingAppUpdate = true) }
        try {
            val result = runCatching {
                fetchLatestAndroidReleaseViaApi()
                    .recoverCatching { fetchLatestAndroidReleaseViaAtom() }
                    .getOrThrow()
            }
            result.onSuccess { info ->
                initialUpdateCheckSucceeded = true
                val current = BuildConfig.VERSION_NAME.trim().trimStart('v', 'V')
                val hasNewer = info.version.isNotBlank() && compareSemver(info.version, current) > 0
                runCatching {
                    val editor = getApplication<Application>()
                        .getSharedPreferences(QzyriumViewModel.PREFS_CACHE_NAME, Context.MODE_PRIVATE)
                        .edit()
                        .putLong(KEY_LAST_UPDATE_CHECK_MS, System.currentTimeMillis())
                    if (hasNewer) {
                        editor
                            .putString(KEY_CACHED_UPDATE_VER, info.version)
                            .putString(KEY_CACHED_UPDATE_URL, info.downloadUrl)
                            .putString(KEY_CACHED_UPDATE_SHA, info.sha256)
                            .putString(KEY_CACHED_UPDATE_NOTES, info.notes)
                    } else {
                        editor
                            .remove(KEY_CACHED_UPDATE_VER)
                            .remove(KEY_CACHED_UPDATE_URL)
                            .remove(KEY_CACHED_UPDATE_SHA)
                            .remove(KEY_CACHED_UPDATE_NOTES)
                    }
                    editor.apply()
                }
                val isNewNotice = _uiState.value.appUpdateVersion != info.version
                _uiState.update {
                    it.copy(
                        appUpdateVersion = if (hasNewer) info.version else null,
                        appUpdateUrl = if (hasNewer) info.downloadUrl else null,
                        appUpdateSha256 = if (hasNewer) info.sha256 else null,
                        appUpdateNotes = if (hasNewer) info.notes?.takeIf { n -> n.isNotBlank() } else null,
                        toastMessage = when {
                            hasNewer && (!silent || isNewNotice) ->
                                msg("Доступно обновление v${info.version}", "Update v${info.version} available")
                            !hasNewer && !silent ->
                                msg("Установлена последняя версия (v$current)", "You are on the latest version (v$current)")
                            else -> it.toastMessage
                        },
                    )
                }
            }.onFailure { err ->
                android.util.Log.w("QzyriumUpdater", "Android app update check failed: ${err.message}")
                if (!silent) {
                    showToast(msg("Не удалось проверить обновления: ${err.message}", "Update check failed: ${err.message}"))
                }
            }
        } finally {
            _uiState.update { it.copy(checkingAppUpdate = false) }
        }
    }
}

internal fun QzyriumViewModel.performDownloadAndInstallAppUpdate(
    onReadyToInstall: (java.io.File) -> Unit,
    onFallbackOpenUrl: (String) -> Unit,
) {
    val state = _uiState.value
    if (state.downloadingAppUpdate) return
    val downloadUrl = state.appUpdateUrl?.trim().orEmpty()
    if (downloadUrl.isBlank()) return
    if (!downloadUrl.lowercase().endsWith(".apk")) {
        onFallbackOpenUrl(downloadUrl)
        return
    }
    val expectedSha = state.appUpdateSha256?.trim()?.lowercase()
        ?.takeIf { SHA256_HEX_REGEX.matches(it) }
    if (expectedSha == null) {
        showToast(
            msg(
                "Контрольная сумма SHA-256 отсутствует — скачайте обновление со страницы релизов GitHub",
                "SHA-256 checksum is missing — please download the update from GitHub Releases",
            ),
        )
        onFallbackOpenUrl(GITHUB_RELEASES_URL)
        return
    }
    viewModelScope.launch(Dispatchers.IO) {
        _uiState.update {
            it.copy(
                downloadingAppUpdate = true,
                appUpdateDownloadProgress = 0,
            )
        }
        try {
            val apkFile = downloadVerifiedApk(downloadUrl, expectedSha)
            withContext(Dispatchers.Main) {
                onReadyToInstall(apkFile)
            }
        } catch (err: Throwable) {
            android.util.Log.w("QzyriumUpdater", "APK download failed: ${err.message}", err)
            showToast(
                msg(
                    "Ошибка загрузки обновления: ${err.message}",
                    "Update download failed: ${err.message}",
                ),
            )
        } finally {
            _uiState.update {
                it.copy(
                    downloadingAppUpdate = false,
                    appUpdateDownloadProgress = null,
                )
            }
        }
    }
}

private fun isAllowedUpdateUrl(url: String): Boolean {
    val parsed = url.toHttpUrlOrNull() ?: return false
    return parsed.scheme.equals("https", ignoreCase = true) &&
        parsed.host.lowercase() in ALLOWED_UPDATE_HOSTS
}

private fun QzyriumViewModel.downloadVerifiedApk(downloadUrl: String, expectedSha256: String): java.io.File {
    require(SHA256_HEX_REGEX.matches(expectedSha256)) { "Missing or invalid SHA-256 checksum" }
    require(isAllowedUpdateUrl(downloadUrl)) { "Untrusted installer download host" }
    val rawName = downloadUrl.substringAfterLast('/').substringBefore('?').ifBlank { "qzyrium-update.apk" }
    val safeName = rawName.replace(Regex("[^A-Za-z0-9._-]"), "_")
        .let { if (it.lowercase().endsWith(".apk")) it else "$it.apk" }

    val updatesDir = java.io.File(getApplication<Application>().cacheDir, "updates").apply { mkdirs() }
    updatesDir.listFiles()?.forEach { old ->
        if (old.isFile && (old.name.endsWith(".apk") || old.name.endsWith(".part"))) {
            old.delete()
        }
    }
    val partFile = java.io.File(updatesDir, "$safeName.part")
    val finalFile = java.io.File(updatesDir, safeName)

    val dlClientBuilder = NetworkClients.sharedHttpClient.newBuilder()
        .connectTimeout(15, TimeUnit.SECONDS)
        .readTimeout(180, TimeUnit.SECONDS)
        .callTimeout(240, TimeUnit.SECONDS)
        .addNetworkInterceptor { chain ->
            val reqUrl = chain.request().url
            if (!reqUrl.scheme.equals("https", ignoreCase = true) ||
                reqUrl.host.lowercase() !in ALLOWED_UPDATE_HOSTS
            ) {
                throw IOException("Blocked update redirect to untrusted host: ${reqUrl.host}")
            }
            chain.proceed(chain.request())
        }
    val proxyPort = activeVpnMixedPort()
    val dlClient = if (proxyPort != null && proxyPort in 1024..65535) {
        dlClientBuilder
            .proxy(java.net.Proxy(java.net.Proxy.Type.HTTP, java.net.InetSocketAddress("127.0.0.1", proxyPort)))
            .build()
    } else {
        dlClientBuilder.build()
    }
    val req = Request.Builder()
        .url(downloadUrl)
        .header("User-Agent", "Qzyrium-clash-android/${BuildConfig.VERSION_NAME}")
        .build()

    val maxBytes = 250L * 1024L * 1024L
    val digest = java.security.MessageDigest.getInstance("SHA-256")
    try {
        dlClient.newCall(req).execute().use { resp ->
            require(resp.isSuccessful) { "HTTP ${resp.code}" }
            val body = resp.body ?: error("Empty installer body")
            val total = body.contentLength()
            if (total > maxBytes) error("APK exceeds 250 MiB size limit")
            var downloaded = 0L
            var lastPct = -1
            body.byteStream().use { input ->
                java.io.FileOutputStream(partFile).use { output ->
                    val buf = ByteArray(32 * 1024)
                    while (true) {
                        val n = input.read(buf)
                        if (n < 0) break
                        downloaded += n
                        if (downloaded > maxBytes) error("APK exceeds 250 MiB size limit")
                        digest.update(buf, 0, n)
                        output.write(buf, 0, n)
                        if (total > 0L) {
                            val pct = ((downloaded * 100L) / total).toInt().coerceIn(0, 100)
                            if (pct != lastPct && (pct - lastPct >= 2 || pct == 100)) {
                                lastPct = pct
                                _uiState.update { it.copy(appUpdateDownloadProgress = pct) }
                            }
                        }
                    }
                    output.flush()
                }
            }
        }
        val actual = digest.digest().joinToString("") { "%02x".format(java.util.Locale.US, it) }
        if (!actual.equals(expectedSha256, ignoreCase = true)) {
            error("SHA-256 mismatch")
        }
        if (finalFile.exists()) finalFile.delete()
        if (!partFile.renameTo(finalFile)) {
            partFile.copyTo(finalFile, overwrite = true)
            partFile.delete()
        }
        return finalFile
    } catch (t: Throwable) {
        partFile.delete()
        finalFile.delete()
        throw t
    }
}

private fun pickAndroidApkAsset(assets: List<ReleaseAssetInfo>): ReleaseAssetInfo? {
    val apks = assets.filter { it.name.lowercase().endsWith(".apk") }
    if (apks.isEmpty()) return null
    val preferredAbi = Build.SUPPORTED_ABIS.firstOrNull { abi ->
        apks.any { it.name.lowercase().contains(abi.lowercase()) }
    }
    return preferredAbi?.let { abi ->
        apks.firstOrNull { it.name.lowercase().contains(abi.lowercase()) }
    }
        ?: apks.firstOrNull { it.name.lowercase().contains("universal") }
}

private fun QzyriumViewModel.fetchSha256FromSumsAsset(assets: List<ReleaseAssetInfo>, assetName: String): String? {
    val sumsAsset = assets.firstOrNull { a ->
        val lower = a.name.lowercase()
        lower.startsWith("sha256sums") && (lower.contains("android") || lower == "sha256sums")
    } ?: return null
    if (!isAllowedUpdateUrl(sumsAsset.url)) return null
    return runCatching {
        val req = Request.Builder()
            .url(sumsAsset.url)
            .header("User-Agent", "Qzyrium-clash-android/${BuildConfig.VERSION_NAME}")
            .build()
        executeUpdateRequest(req).use { resp ->
            if (!resp.isSuccessful) return@use null
            val text = resp.body?.string().orEmpty()
            text.lineSequence().firstNotNullOfOrNull { line ->
                val parts = line.trim().split(Regex("\\s+"))
                if (parts.size >= 2) {
                    val hash = parts[0].lowercase()
                    val file = parts[1].trimStart('*').removePrefix("./")
                    if (file.equals(assetName, ignoreCase = true) && hash.length == 64 && hash.all { it in '0'..'9' || it in 'a'..'f' }) {
                        hash
                    } else {
                        null
                    }
                } else {
                    null
                }
            }
        }
    }.getOrNull()
}

private fun QzyriumViewModel.fetchLatestAndroidReleaseViaApi(): Result<AndroidReleaseInfo> = runCatching {
    val matching = mutableListOf<JsonObject>()
    for (page in 1..5) {
        val req = Request.Builder()
            .url("https://api.github.com/repos/MISQZY/Qzyrium-clash-Blazing/releases?per_page=100&page=$page")
            .header("Accept", "application/vnd.github+json")
            .header("User-Agent", "Qzyrium-clash-android/${BuildConfig.VERSION_NAME}")
            .build()
        val batch = executeUpdateRequest(req).use { resp ->
            require(resp.isSuccessful) { "HTTP ${resp.code}" }
            val body = resp.body?.string() ?: error("Empty response")
            json.decodeFromString<JsonArray>(body).mapNotNull { it as? JsonObject }
        }
        matching += batch.filter { rel ->
            val isDraft = (rel["draft"] as? JsonPrimitive)?.booleanOrNull == true
            val isPre = (rel["prerelease"] as? JsonPrimitive)?.booleanOrNull == true
            val tagName = (rel["tag_name"] as? JsonPrimitive)?.contentOrNull.orEmpty()
            !isDraft && !isPre && parseAndroidReleaseVersion(tagName) != null
        }
        if (batch.size < 100 || matching.isNotEmpty()) break
    }
    val latest = matching.maxWithOrNull(Comparator { a, b ->
        val va = parseAndroidReleaseVersion((a["tag_name"] as? JsonPrimitive)?.contentOrNull.orEmpty()).orEmpty()
        val vb = parseAndroidReleaseVersion((b["tag_name"] as? JsonPrimitive)?.contentOrNull.orEmpty()).orEmpty()
        compareSemver(va, vb)
    }) ?: return@runCatching AndroidReleaseInfo("", null, null, null)

    val ver = parseAndroidReleaseVersion((latest["tag_name"] as? JsonPrimitive)?.contentOrNull.orEmpty()).orEmpty()
    val htmlUrl = (latest["html_url"] as? JsonPrimitive)?.contentOrNull
    val notes = (latest["body"] as? JsonPrimitive)?.contentOrNull
    val assets = (latest["assets"] as? JsonArray)
        ?.mapNotNull { it as? JsonObject }
        ?.mapNotNull { a ->
            val name = (a["name"] as? JsonPrimitive)?.contentOrNull ?: return@mapNotNull null
            val url = (a["browser_download_url"] as? JsonPrimitive)?.contentOrNull ?: return@mapNotNull null
            val digest = (a["digest"] as? JsonPrimitive)?.contentOrNull
                ?.removePrefix("sha256:")
                ?.lowercase()
                ?.takeIf { it.length == 64 }
            ReleaseAssetInfo(name, url, digest)
        }
        .orEmpty()
    val picked = pickAndroidApkAsset(assets)
    val sha = picked?.sha256 ?: picked?.let { fetchSha256FromSumsAsset(assets, it.name) }
    AndroidReleaseInfo(ver, picked?.url ?: htmlUrl, sha, notes)
}

private fun QzyriumViewModel.fetchLatestAndroidReleaseViaAtom(): AndroidReleaseInfo {
    val repo = "MISQZY/Qzyrium-clash-Blazing"
    val atomReq = Request.Builder()
        .url("https://github.com/$repo/releases.atom")
        .header("Accept", "application/atom+xml, application/xml, text/xml")
        .header("User-Agent", "Qzyrium-clash-android/${BuildConfig.VERSION_NAME}")
        .build()
    val xml = executeUpdateRequest(atomReq).use { resp ->
        require(resp.isSuccessful) { "Atom HTTP ${resp.code}" }
        resp.body?.string() ?: error("Empty Atom feed")
    }
    val tagRegex = Regex("""href="https://github\.com/[^"/]+/[^"/]+/releases/tag/([^"/?#]+)"""")
    val tags = tagRegex.findAll(xml)
        .map { java.net.URLDecoder.decode(it.groupValues[1].trim(), "UTF-8") }
        .distinct()
        .mapNotNull { tag -> parseAndroidReleaseVersion(tag)?.let { ver -> tag to ver } }
        .toList()
    val (bestTag, bestVer) = tags.maxWithOrNull(Comparator { a, b -> compareSemver(a.second, b.second) })
        ?: return AndroidReleaseInfo("", null, null, null)

    val htmlUrl = "https://github.com/$repo/releases/tag/$bestTag"
    var apkUrl: String? = null
    var apkSha: String? = null
    runCatching {
        val encodedTag = java.net.URLEncoder.encode(bestTag, "UTF-8")
        val expReq = Request.Builder()
            .url("https://github.com/$repo/releases/expanded_assets/$encodedTag")
            .header("User-Agent", "Qzyrium-clash-android/${BuildConfig.VERSION_NAME}")
            .build()
        val html = executeUpdateRequest(expReq).use { resp ->
            if (!resp.isSuccessful) return@use ""
            resp.body?.string().orEmpty()
        }
        val assetRegex = Regex("""href="(/[^"]+/releases/download/[^"]+)"""")
        val expectedPrefix = "/$repo/releases/download/$bestTag/".lowercase()
        val assets = assetRegex.findAll(html)
            .map { it.groupValues[1] }
            .filter { it.lowercase().startsWith(expectedPrefix) }
            .mapNotNull { path ->
                val rawName = path.substringAfterLast('/')
                if (rawName.isBlank()) return@mapNotNull null
                val decodedName = java.net.URLDecoder.decode(rawName, "UTF-8")
                ReleaseAssetInfo(decodedName, "https://github.com$path")
            }
            .toList()
        val picked = pickAndroidApkAsset(assets)
        apkUrl = picked?.url
        apkSha = picked?.let { fetchSha256FromSumsAsset(assets, it.name) }
    }
    return AndroidReleaseInfo(bestVer, apkUrl ?: htmlUrl, apkSha, null)
}

private fun parseAndroidReleaseVersion(tagName: String): String? {
    val trimmed = tagName.trim()
    if (!trimmed.startsWith("android-v", ignoreCase = true)) return null
    val version = trimmed.substring("android-v".length)
    val parts = version.split('.')
    if (parts.size != 3 || parts.any { it.isEmpty() || it.toIntOrNull() == null }) {
        return null
    }
    return version
}

private fun compareSemver(a: String, b: String): Int {
    val pa = a.substringBefore('-').split('.').map { it.toIntOrNull() ?: 0 }
    val pb = b.substringBefore('-').split('.').map { it.toIntOrNull() ?: 0 }
    val len = maxOf(pa.size, pb.size)
    for (i in 0 until len) {
        val va = pa.getOrElse(i) { 0 }
        val vb = pb.getOrElse(i) { 0 }
        if (va != vb) return va.compareTo(vb)
    }
    return 0
}
