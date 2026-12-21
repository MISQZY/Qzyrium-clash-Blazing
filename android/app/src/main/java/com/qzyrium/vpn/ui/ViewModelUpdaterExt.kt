package com.qzyrium.vpn.ui

import android.app.Application
import android.os.Build
import android.util.Log
import androidx.lifecycle.viewModelScope
import com.qzyrium.vpn.BuildConfig
import com.qzyrium.vpn.NativeCore
import com.qzyrium.vpn.core.FileIoUtils
import com.qzyrium.vpn.core.NetworkClients
import com.qzyrium.vpn.core.awaitResponse
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.Request
import okhttp3.Response
import java.io.File
import java.io.FileOutputStream
import java.security.MessageDigest
import java.util.Locale
import java.util.concurrent.TimeUnit

private const val TAG = "QzyriumUpdater"
private const val GITHUB_RELEASES_URL = "https://github.com/MISQZY/Qzyrium-clash-Blazing/releases"
private val SHA256_HEX_REGEX = Regex("^[0-9a-f]{64}$")
private const val KEY_LAST_UPDATE_CHECK_MS = "last_update_check_ms"
private const val KEY_CACHED_UPDATE_FOR_VER = "cached_update_for_version"
private const val KEY_CACHED_UPDATE_VER = "cached_update_version"
private const val KEY_CACHED_UPDATE_URL = "cached_update_url"
private const val KEY_CACHED_UPDATE_SHA = "cached_update_sha256"
private const val KEY_CACHED_UPDATE_NOTES = "cached_update_notes"
private const val SILENT_UPDATE_MIN_INTERVAL_MS = 6L * 60L * 60L * 1000L
private const val MAX_UPDATE_REDIRECTS = 5
private val REDIRECT_STATUS_CODES = setOf(301, 302, 303, 307, 308)
private val ALLOWED_UPDATE_HOSTS = setOf(
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
    "github-releases.githubusercontent.com",
)

internal fun QzyriumViewModel.performCheckAppUpdate(silent: Boolean) {
    if (_uiState.value.checkingAppUpdate) return
    val currentVersion = BuildConfig.VERSION_NAME.trim().trimStart('v', 'V')
    if (silent) {
        val prefs = cachePrefs
        val lastCheck = prefs.getLong(KEY_LAST_UPDATE_CHECK_MS, 0L)
        if (lastCheck > 0L && System.currentTimeMillis() - lastCheck < SILENT_UPDATE_MIN_INTERVAL_MS) {
            val cachedVer = prefs.getString(KEY_CACHED_UPDATE_VER, null)?.trim().orEmpty()
            val cachedForVer = prefs.getString(KEY_CACHED_UPDATE_FOR_VER, null)?.trim().orEmpty()
            if (cachedVer.isBlank()) {
                initialUpdateCheckSucceeded = true
                return
            }
            if (cachedForVer == currentVersion && cachedVer != currentVersion) {
                initialUpdateCheckSucceeded = true
                _uiState.update {
                    it.copy(
                        appUpdateVersion = cachedVer,
                        appUpdateUrl = prefs.getString(KEY_CACHED_UPDATE_URL, null),
                        appUpdateSha256 = prefs.getString(KEY_CACHED_UPDATE_SHA, null),
                        appUpdateNotes = prefs.getString(KEY_CACHED_UPDATE_NOTES, null)?.takeIf { n -> n.isNotBlank() },
                    )
                }
                return
            }
        }
    }
    if (!NativeCore.isLoaded) {
        Log.w(TAG, "Skipping Android app update check: NativeCore is not loaded")
        if (!silent) {
            showToast(
                msg(
                    "Проверка обновлений недоступна: нативный модуль не загружен",
                    "Update check unavailable: native core is not loaded",
                ),
            )
        }
        return
    }
    var acquired = false
    _uiState.update { cur ->
        if (cur.checkingAppUpdate) {
            acquired = false
            cur
        } else {
            acquired = true
            cur.copy(checkingAppUpdate = true)
        }
    }
    if (!acquired) return
    viewModelScope.launch(Dispatchers.IO) {
        try {
            val localProxyUrl = activeVpnMixedPort()
                ?.takeIf { it in 1024..65535 }
                ?.let { "http://127.0.0.1:$it" }
            val result = NativeCore.safeCheckAppUpdate(
                target = "android",
                currentVersion = currentVersion,
                preferredAbis = Build.SUPPORTED_ABIS.toList(),
                fallbackProxy = localProxyUrl,
            )
            result.onSuccess { status ->
                initialUpdateCheckSucceeded = true
                val latestVersion = status.latestVersion.trim()
                val hasNewer = status.updateAvailable && latestVersion.isNotBlank()
                val downloadUrl = status.installerUrl?.takeIf { it.isNotBlank() }
                    ?: status.releaseUrl?.takeIf { it.isNotBlank() }
                val sha256 = status.installerSha256?.takeIf { it.isNotBlank() }
                val notes = status.notes.takeIf { it.isNotBlank() }
                runCatching {
                    val editor = cachePrefs.edit()
                        .putLong(KEY_LAST_UPDATE_CHECK_MS, System.currentTimeMillis())
                        .putString(KEY_CACHED_UPDATE_FOR_VER, currentVersion)
                    if (hasNewer) {
                        editor
                            .putString(KEY_CACHED_UPDATE_VER, latestVersion)
                            .putString(KEY_CACHED_UPDATE_URL, downloadUrl)
                            .putString(KEY_CACHED_UPDATE_SHA, sha256)
                            .putString(KEY_CACHED_UPDATE_NOTES, notes)
                    } else {
                        editor
                            .remove(KEY_CACHED_UPDATE_VER)
                            .remove(KEY_CACHED_UPDATE_URL)
                            .remove(KEY_CACHED_UPDATE_SHA)
                            .remove(KEY_CACHED_UPDATE_NOTES)
                    }
                    editor.apply()
                }
                val isNewNotice = _uiState.value.appUpdateVersion != latestVersion
                _uiState.update {
                    it.copy(
                        appUpdateVersion = if (hasNewer) latestVersion else null,
                        appUpdateUrl = if (hasNewer) downloadUrl else null,
                        appUpdateSha256 = if (hasNewer) sha256 else null,
                        appUpdateNotes = if (hasNewer) notes else null,
                        toastMessage = when {
                            hasNewer && (!silent || isNewNotice) ->
                                msg("Доступно обновление v$latestVersion", "Update v$latestVersion available")
                            !hasNewer && !silent ->
                                msg("Установлена последняя версия (v$currentVersion)", "You are on the latest version (v$currentVersion)")
                            else -> it.toastMessage
                        },
                    )
                }
            }.onFailure { err ->
                Log.w(TAG, "Android app update check failed: ${err.message}")
                if (!silent) {
                    val localizedErr = NativeCore.localizeCoreError(err.message.orEmpty(), isRu())
                        .ifBlank { msg("неизвестная ошибка", "unknown error") }
                    showToast(msg("Не удалось проверить обновления: $localizedErr", "Update check failed: $localizedErr"))
                }
            }
        } finally {
            _uiState.update { it.copy(checkingAppUpdate = false) }
        }
    }
}

internal fun QzyriumViewModel.performDownloadAndInstallAppUpdate(
    onReadyToInstall: (File) -> Unit,
    onFallbackOpenUrl: (String) -> Unit,
) {
    val state = _uiState.value
    if (state.downloadingAppUpdate) return
    val downloadUrl = state.appUpdateUrl?.trim().orEmpty()
    if (downloadUrl.isBlank()) return
    if (!downloadUrl.lowercase(Locale.US).endsWith(".apk")) {
        onFallbackOpenUrl(downloadUrl)
        return
    }
    val expectedSha = state.appUpdateSha256?.trim()?.lowercase(Locale.US)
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
    var acquired = false
    _uiState.update { cur ->
        if (cur.downloadingAppUpdate) {
            acquired = false
            cur
        } else {
            acquired = true
            cur.copy(
                downloadingAppUpdate = true,
                appUpdateDownloadProgress = 0,
            )
        }
    }
    if (!acquired) return
    viewModelScope.launch(Dispatchers.IO) {
        try {
            val apkFile = downloadVerifiedApk(downloadUrl, expectedSha)
            withContext(Dispatchers.Main) {
                onReadyToInstall(apkFile)
            }
        } catch (e: CancellationException) {
            throw e
        } catch (err: Throwable) {
            Log.w(TAG, "APK download failed: ${err.message}", err)
            val localizedErr = NativeCore.localizeCoreError(err.message.orEmpty(), isRu())
                .ifBlank { msg("неизвестная ошибка", "unknown error") }
            showToast(
                msg(
                    "Ошибка загрузки обновления: $localizedErr",
                    "Update download failed: $localizedErr",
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
        parsed.username.isEmpty() &&
        parsed.password.isEmpty() &&
        parsed.host.trimEnd('.').lowercase(Locale.US) in ALLOWED_UPDATE_HOSTS
}

private suspend fun QzyriumViewModel.downloadVerifiedApk(downloadUrl: String, expectedSha256: String): File {
    require(SHA256_HEX_REGEX.matches(expectedSha256)) { "Missing or invalid SHA-256 checksum" }
    require(isAllowedUpdateUrl(downloadUrl)) { "Untrusted installer download host" }
    val rawName = downloadUrl.substringAfterLast('/').substringBefore('?').ifBlank { "qzyrium-update.apk" }
    val safeName = rawName.replace(Regex("[^A-Za-z0-9._-]"), "_")
        .let { if (it.lowercase(Locale.US).endsWith(".apk")) it else "$it.apk" }

    val updatesDir = File(getApplication<Application>().cacheDir, "updates").apply { mkdirs() }
    updatesDir.listFiles()?.forEach { old ->
        if (old.isFile && (old.name.endsWith(".apk") || old.name.endsWith(".part"))) {
            old.delete()
        }
    }
    val partFile = File(updatesDir, "$safeName.part")
    val finalFile = File(updatesDir, safeName)

    val dlBaseClient = NetworkClients.sharedHttpClient.newBuilder()
        .connectTimeout(15, TimeUnit.SECONDS)
        .readTimeout(180, TimeUnit.SECONDS)
        .callTimeout(240, TimeUnit.SECONDS)
        .followRedirects(false)
        .followSslRedirects(false)
        .build()
    val proxyPort = activeVpnMixedPort()?.takeIf { it in 1024..65535 }
    val dlClient = if (proxyPort != null) {
        NetworkClients.withLocalProxy(dlBaseClient, proxyPort)
    } else {
        dlBaseClient
    }

    val maxBytes = 250L * 1024L * 1024L
    val digest = MessageDigest.getInstance("SHA-256")
    try {
        var currentUrl = downloadUrl.toHttpUrlOrNull() ?: error("Invalid installer download URL")
        var finalResponse: Response? = null
        for (hop in 0..MAX_UPDATE_REDIRECTS) {
            currentCoroutineContext().ensureActive()
            if (!isAllowedUpdateUrl(currentUrl.toString())) {
                error("Blocked update redirect to untrusted host: ${currentUrl.host}")
            }
            val req = Request.Builder()
                .url(currentUrl)
                .header("User-Agent", "Qzyrium-clash-android/${BuildConfig.VERSION_NAME}")
                .build()
            val resp = dlClient.newCall(req).awaitResponse()
            if (resp.code in REDIRECT_STATUS_CODES) {
                val location = resp.use { r ->
                    r.header("Location")?.trim()?.takeIf { it.isNotEmpty() }
                }
                if (hop == MAX_UPDATE_REDIRECTS) {
                    error("Too many update redirects")
                }
                if (location == null) {
                    error("Missing update redirect location")
                }
                val nextUrl = currentUrl.resolve(location)
                    ?: error("Invalid update redirect URL")
                if (!isAllowedUpdateUrl(nextUrl.toString())) {
                    error("Blocked update redirect to untrusted host: ${nextUrl.host}")
                }
                currentUrl = nextUrl
                continue
            }
            finalResponse = resp
            break
        }
        val response = finalResponse ?: error("Too many update redirects")
        response.use { resp ->
            require(resp.isSuccessful) { "HTTP ${resp.code}" }
            val body = resp.body ?: error("Empty installer body")
            val total = body.contentLength()
            if (total > maxBytes) error("APK exceeds 250 MiB size limit")
            var downloaded = 0L
            var lastPct = -1
            body.byteStream().use { input ->
                FileOutputStream(partFile).use { output ->
                    val buf = ByteArray(32 * 1024)
                    while (true) {
                        currentCoroutineContext().ensureActive()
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
        val actual = digest.digest().joinToString("") { "%02x".format(Locale.US, it) }
        if (!actual.equals(expectedSha256, ignoreCase = true)) {
            error("SHA-256 mismatch")
        }
        FileIoUtils.replaceAtomically(partFile, finalFile, allowCopyFallback = true)
        return finalFile
    } catch (t: Throwable) {
        partFile.delete()
        finalFile.delete()
        throw t
    }
}
