package com.qzyrium.vpn

import android.util.Log
import com.qzyrium.vpn.core.JsonFormats
import com.qzyrium.vpn.core.MihomoProcessManager
import com.qzyrium.vpn.core.NetworkClients
import com.qzyrium.vpn.core.SafeImageLoader
import com.qzyrium.vpn.data.AppSettings
import com.qzyrium.vpn.data.CustomRuleItem
import com.qzyrium.vpn.data.CustomThemePack
import com.qzyrium.vpn.data.DEFAULT_LOG_LEVEL
import com.qzyrium.vpn.data.GlobeLocations
import com.qzyrium.vpn.data.GlobePoint
import com.qzyrium.vpn.data.ProxyGroup
import com.qzyrium.vpn.data.ProxyNodeInfo
import com.qzyrium.vpn.data.RoutingMode
import com.qzyrium.vpn.data.VisualRuleItem
import com.qzyrium.vpn.data.sanitizeLogLevel
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonPrimitive
import java.net.URI
import java.net.URLDecoder
import java.util.Locale

/**
 * JNI bridge to `crates/qzyrium-mobile` (`libqzyrium_mobile.so`).
 * All native symbols map 1-to-1 to `Java_com_qzyrium_vpn_NativeCore_*`.
 */
class NativeCore {
    companion object {
        private const val TAG = "NativeCore"
        private val json get() = JsonFormats.Default

        private val ALLOWED_DEEP_LINK_SCHEMES = setOf(
            "clash",
            "clash-meta",
            "clashmeta",
            "qzyrium",
            "mihomo",
        )

        private val TOP_LEVEL_OVERRIDE_KEYS = setOf(
            "mixed-port",
            "port",
            "socks-port",
            "redir-port",
            "tproxy-port",
            "allow-lan",
            "bind-address",
            "mode",
            "log-level",
            "external-controller",
            "external-controller-tls",
            "external-controller-unix",
            "external-controller-pipe",
            "external-controller-cors",
            "external-ui",
            "external-ui-name",
            "external-ui-url",
            "secret",
            "authentication",
            "ipv6",
            "tun",
            "listeners",
            "tunnels",
            "find-process-mode",
            "geodata-loader",
            "geo-auto-update",
            "tcp-concurrent",
            "disable-keep-alive",
            "geosite-matcher",
            "profile",
            "keep-alive-idle",
            "keep-alive-interval",
        )

        @Volatile
        var isLoaded: Boolean = false
            private set

        init {
            isLoaded = try {
                System.loadLibrary("qzyrium_mobile")
                true
            } catch (t: LinkageError) {
                Log.w(TAG, "libqzyrium_mobile.so not loaded; using Kotlin fallback: ${t.message}")
                false
            } catch (t: SecurityException) {
                Log.w(TAG, "libqzyrium_mobile.so blocked; using Kotlin fallback: ${t.message}")
                false
            }
        }

        @JvmStatic
        external fun convertSubscription(content: String): String?

        @JvmStatic
        external fun convertSubscriptionWithOptions(
            content: String,
            includeAutoGroup: Boolean,
            autoIntervalSecs: Int,
            autoMaxCandidates: Int,
        ): String?

        @JvmStatic
        external fun buildConfigWithSettings(
            profileYaml: String,
            settingsJson: String,
            customRulesJson: String,
        ): String?

        @JvmStatic
        external fun buildConfigWithSettingsResult(
            profileYaml: String,
            settingsJson: String,
            customRulesJson: String,
        ): String?

        @JvmStatic
        external fun parseOfflineProxies(
            profileYaml: String,
            runDir: String,
            selectedJson: String,
        ): String?

        @JvmStatic
        external fun parseClashDeepLink(uri: String): String?

        @JvmStatic
        external fun parseSubscriptionMetadata(headersJson: String, yamlContent: String): String?

        @JvmStatic
        external fun serviceCheckPresets(): String?

        @JvmStatic
        external fun classifyServiceCheck(
            targetJson: String,
            statusCode: Int,
            body: String,
            finalUrl: String,
            regionHint: String,
        ): String?

        @JvmStatic
        external fun validateRule(ruleType: String, payload: String): String?

        @JvmStatic
        external fun resolveEffectiveRules(baseRulesJson: String, customRulesJson: String): String?

        @JvmStatic
        external fun resolveEffectiveRulesChecked(baseRulesJson: String, customRulesJson: String): String?

        @JvmStatic
        external fun parseBaseRulesFromYaml(profileYaml: String): String?

        @JvmStatic
        external fun mergeRuleOverrides(baseRulesJson: String, customRulesJson: String): String?

        @JvmStatic
        external fun toCustomRules(visualRulesJson: String): String?

        @JvmStatic
        external fun serializeRulesToYaml(visualRulesJson: String): String?

        @JvmStatic
        external fun parseYamlToVisualRules(yamlText: String, baseRulesJson: String): String?

        @JvmStatic
        external fun collectProxyGroupsFromYaml(profileYaml: String): String?

        @JvmStatic
        external fun validateCustomTheme(rawJson: String): String?

        @JvmStatic
        external fun sampleThemeTemplate(): String?

        @JvmStatic
        external fun coreVersion(): String?

        @JvmStatic
        external fun parseMihomoLogLine(line: String): String?

        @JvmStatic
        external fun checkAppUpdate(target: String, currentVersion: String): String?

        @JvmStatic
        external fun checkAppUpdateEx(
            target: String,
            currentVersion: String,
            preferredAbisCsv: String,
            fallbackProxy: String,
        ): String?

        @JvmStatic
        external fun encryptBackupJson(plaintextJson: String, password: String): String?

        @JvmStatic
        external fun decryptBackupJson(rawJson: String, password: String): String?

        @JvmStatic
        external fun resolveGlobeLocations(
            profileYaml: String,
            runDir: String,
            groupsJson: String,
            nodesJson: String,
            connectionsJson: String,
            originJson: String,
            fallbackCountry: String,
            mode: String,
            coreRunning: Boolean,
        ): String?

        @JvmStatic
        external fun validateExternalUrl(url: String, allowHttp: Boolean): String?

        @JvmStatic
        external fun isBlockedIp(ip: String): Boolean

        @JvmStatic
        external fun downloadGeoFile(
            fileName: String,
            destDir: String,
            mirrorPrefix: String,
            fallbackProxy: String,
        ): String?

        @JvmStatic
        external fun normalizeMobileBackupJson(rawJson: String): String?

        @JvmStatic
        external fun runServiceChecks(
            mixedPort: Int,
            nodeName: String,
            targetsJson: String,
        ): String?

        @JvmStatic
        external fun localizeCoreError(raw: String, locale: String): String?

        @JvmStatic
        external fun resolveThemePalette(
            preference: String,
            isSystemDark: Boolean,
            customPackJson: String,
        ): String?

        @JvmStatic
        external fun fetchDirectOrigin(): String?

        @JvmStatic
        external fun fetchSubscription(
            url: String,
            userAgent: String,
            hwidSalt: String,
            proxyUrl: String,
        ): String?

        @JvmStatic
        external fun fetchSubscriptionWithOptions(
            url: String,
            userAgent: String,
            hwidSalt: String,
            proxyUrl: String,
            includeAutoGroup: Boolean,
            autoIntervalSecs: Int,
            autoMaxCandidates: Int,
        ): String?

        @JvmStatic
        external fun fetchProfileLogo(url: String, cacheDir: String): String?

        @JvmStatic
        external fun downloadAndSanitizeBackground(
            url: String,
            cacheDir: String,
            fallbackProxy: String,
        ): String?

        @JvmStatic
        external fun sanitizeSettingsJson(rawJson: String): String?

        @JvmStatic
        external fun spawnProcessWithInheritedFd(
            binaryPath: String,
            argsJson: String,
            envJson: String,
            sourceFd: Int,
            targetFd: Int,
        ): String?

        @JvmStatic
        external fun waitProcessExit(pid: Int): Int

        @JvmStatic
        external fun signalProcess(pid: Int, sig: Int): Boolean

        data class NativeSpawnResult(val pid: Int, val stdoutFd: Int)

        fun safeSpawnProcessWithInheritedFd(
            binaryPath: String,
            args: List<String>,
            env: Map<String, String>,
            sourceFd: Int,
            targetFd: Int,
        ): Result<NativeSpawnResult> {
            if (!isLoaded) {
                return Result.failure(IllegalStateException("Native core library not loaded"))
            }
            val raw = try {
                spawnProcessWithInheritedFd(
                    binaryPath = binaryPath,
                    argsJson = json.encodeToString(args),
                    envJson = json.encodeToString(env),
                    sourceFd = sourceFd,
                    targetFd = targetFd,
                )
            } catch (_: UnsatisfiedLinkError) {
                return Result.failure(IllegalStateException("Native FD spawner not available in libqzyrium_mobile.so"))
            } catch (t: Throwable) {
                return Result.failure(t)
            }
            if (raw.isNullOrBlank()) {
                return Result.failure(IllegalStateException("Empty response from native FD spawner"))
            }
            val obj = runCatching { json.parseToJsonElement(raw) as? JsonObject }.getOrNull()
                ?: return Result.failure(IllegalStateException("Malformed response from native FD spawner"))
            return if (obj["ok"]?.jsonPrimitive?.booleanOrNull == true) {
                val pid = obj["pid"]?.jsonPrimitive?.contentOrNull?.toIntOrNull()
                val stdoutFd = obj["stdoutFd"]?.jsonPrimitive?.contentOrNull?.toIntOrNull()
                if (pid != null && pid > 1 && stdoutFd != null && stdoutFd >= 0) {
                    Result.success(NativeSpawnResult(pid = pid, stdoutFd = stdoutFd))
                } else {
                    Result.failure(IllegalStateException("Invalid pid/stdoutFd from native FD spawner"))
                }
            } else {
                val err = obj["error"]?.jsonPrimitive?.contentOrNull ?: "Native FD spawn failed"
                Result.failure(IllegalStateException(err))
            }
        }

        fun safeWaitProcessExit(pid: Int): Int {
            if (!isLoaded || pid <= 1) return -1
            return try {
                waitProcessExit(pid)
            } catch (_: UnsatisfiedLinkError) {
                -1
            } catch (t: Throwable) {
                Log.w(TAG, "waitProcessExit failed: ${t.message}")
                -1
            }
        }

        fun safeSignalProcess(pid: Int, sig: Int): Boolean {
            if (!isLoaded || pid <= 1 || sig < 0) return false
            return try {
                signalProcess(pid, sig)
            } catch (_: UnsatisfiedLinkError) {
                false
            } catch (t: Throwable) {
                Log.w(TAG, "signalProcess failed: ${t.message}")
                false
            }
        }

        private fun <T> callNativeOrNull(name: String, block: () -> T): T? {
            if (!isLoaded) return null
            return try {
                block()
            } catch (_: UnsatisfiedLinkError) {
                null
            } catch (t: Throwable) {
                Log.w(TAG, "$name failed: ${t.message}")
                null
            }
        }

        private fun callNativeRaw(name: String, block: () -> String?): String? =
            callNativeOrNull(name, block)?.takeIf { it.isNotBlank() }

        private inline fun <reified T> callNativeJson(
            name: String,
            logDecodeError: Boolean = false,
            noinline block: () -> String?,
        ): T? {
            val raw = callNativeRaw(name, block) ?: return null
            return runCatching {
                json.decodeFromString<T>(raw)
            }.onFailure { err ->
                if (logDecodeError) {
                    Log.w(TAG, "$name decode failed: ${err.message}")
                }
            }.getOrNull()
        }

        private fun callNativeOkPayload(
            name: String,
            payloadKey: String,
            defaultError: String,
            block: () -> String?,
        ): Result<String>? {
            val raw = callNativeRaw(name, block) ?: return null
            val obj = runCatching { json.parseToJsonElement(raw) as? JsonObject }.getOrNull() ?: return null
            return if (obj["ok"]?.jsonPrimitive?.booleanOrNull == true) {
                val value = obj[payloadKey]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() }
                    ?: return null
                Result.success(value)
            } else {
                val err = obj["error"]?.jsonPrimitive?.contentOrNull ?: defaultError
                Result.failure(IllegalArgumentException(err))
            }
        }

        fun safeValidateExternalUrl(url: String, allowHttp: Boolean = false): Result<String>? =
            callNativeOkPayload(
                name = "validateExternalUrl",
                payloadKey = "url",
                defaultError = "URL failed external security policy validation",
            ) {
                validateExternalUrl(url, allowHttp)
            }

        fun safeIsBlockedIp(ip: String): Boolean? =
            callNativeOrNull("isBlockedIp") { isBlockedIp(ip) }

        fun safeDownloadGeoFile(
            fileName: String,
            destDir: String,
            mirrorPrefix: String = "",
            fallbackProxy: String = "",
        ): GeoDownloadResultDto? =
            callNativeJson("downloadGeoFile", logDecodeError = true) {
                downloadGeoFile(fileName, destDir, mirrorPrefix, fallbackProxy)
            }

        fun safeNormalizeMobileBackupJson(rawJson: String): Result<String>? =
            callNativeOkPayload(
                name = "normalizeMobileBackupJson",
                payloadKey = "payload",
                defaultError = "Invalid Qzyrium backup format",
            ) {
                normalizeMobileBackupJson(rawJson)
            }

        fun safeRunServiceChecks(
            mixedPort: Int,
            nodeName: String = "",
            targets: List<ServiceCheckTargetDto>,
        ): ServiceChecksRunDto? =
            callNativeJson("runServiceChecks", logDecodeError = true) {
                runServiceChecks(mixedPort, nodeName, json.encodeToString(targets))
            }

        fun safeLocalizeCoreError(raw: String, locale: String): String? =
            callNativeRaw("localizeCoreError") {
                localizeCoreError(raw, locale)
            }

        fun safeResolveThemePalette(
            preference: String,
            isSystemDark: Boolean,
            customPackJson: String = "",
        ): ResolvedPaletteArgbDto? {
            val parsed = callNativeJson<ThemePaletteResultDto>(
                "resolveThemePalette",
                logDecodeError = true,
            ) {
                resolveThemePalette(preference, isSystemDark, customPackJson)
            } ?: return null
            if (!parsed.ok) {
                Log.w(TAG, "resolveThemePalette error: ${parsed.error}")
                return null
            }
            return parsed.palette
        }

        fun safeFetchDirectOrigin(): GlobePoint? {
            val parsed = callNativeJson<DirectOriginResultDto>(
                "fetchDirectOrigin",
                logDecodeError = true,
            ) {
                fetchDirectOrigin()
            } ?: return null
            if (!parsed.ok) {
                return null
            }
            return parsed.origin
        }

        fun safeFetchSubscription(
            url: String,
            userAgent: String = "",
            hwidSalt: String = "",
            proxyUrl: String = "",
            includeAutoGroup: Boolean = false,
            autoIntervalSecs: Int = 600,
            autoMaxCandidates: Int = 0,
        ): SubscriptionFetchResultDto? =
            callNativeJson("fetchSubscription", logDecodeError = true) {
                try {
                    fetchSubscriptionWithOptions(
                        url,
                        userAgent,
                        hwidSalt,
                        proxyUrl,
                        includeAutoGroup,
                        autoIntervalSecs,
                        autoMaxCandidates,
                    )
                } catch (_: UnsatisfiedLinkError) {
                    fetchSubscription(url, userAgent, hwidSalt, proxyUrl)
                }
            }

        fun safeFetchProfileLogo(url: String, cacheDir: String): String? =
            callNativeOkPayload(
                name = "fetchProfileLogo",
                payloadKey = "path",
                defaultError = "Failed to fetch profile logo",
            ) {
                fetchProfileLogo(url, cacheDir)
            }?.getOrNull()

        fun safeDownloadAndSanitizeBackground(
            url: String,
            cacheDir: String,
            fallbackProxy: String = "",
        ): String? =
            callNativeOkPayload(
                name = "downloadAndSanitizeBackground",
                payloadKey = "path",
                defaultError = "Failed to download background image",
            ) {
                downloadAndSanitizeBackground(url, cacheDir, fallbackProxy)
            }?.getOrNull()

        fun safeSanitizeSettingsJson(rawJson: String): JsonObject? {
            val parsed = callNativeJson<SettingsSanitizeResultDto>(
                "sanitizeSettingsJson",
                logDecodeError = true,
            ) {
                sanitizeSettingsJson(rawJson)
            } ?: return null
            if (!parsed.ok) {
                Log.w(TAG, "sanitizeSettingsJson error: ${parsed.error}")
                return null
            }
            return parsed.settings
        }

        fun isEncryptedBackupJson(rawJson: String): Boolean {
            val trimmed = rawJson.trimStart()
            if (!trimmed.startsWith("{")) return false
            return runCatching {
                val obj = json.parseToJsonElement(trimmed) as? JsonObject
                obj?.get("format")?.jsonPrimitive?.contentOrNull == BackupCryptoFallback.BACKUP_ENC_FORMAT
            }.getOrDefault(false)
        }

        fun safeEncryptBackupJson(plaintextJson: String, password: String): Result<String> = runCatching {
            require(password.isNotEmpty()) { "Backup encryption password must not be empty" }
            if (BackupCryptoFallback.utf8ByteLength(plaintextJson) >
                BackupCryptoFallback.maxEncryptedPlaintextBytes(BackupCryptoFallback.MAX_BACKUP_BYTES).toLong()
            ) {
                error("Backup JSON exceeds 100 MiB size limit")
            }
            if (isLoaded) {
                val raw = try {
                    encryptBackupJson(plaintextJson, password)
                } catch (_: UnsatisfiedLinkError) {
                    null
                }
                if (!raw.isNullOrBlank()) {
                    val obj = json.parseToJsonElement(raw) as? JsonObject
                    if (obj?.get("ok")?.jsonPrimitive?.booleanOrNull == true) {
                        val payload = obj["payload"]?.jsonPrimitive?.contentOrNull
                        if (!payload.isNullOrEmpty()) return@runCatching payload
                    } else {
                        val err = obj?.get("error")?.jsonPrimitive?.contentOrNull
                            ?: "Failed to encrypt backup payload"
                        error(err)
                    }
                }
            }
            BackupCryptoFallback.encryptBackupJson(plaintextJson, password)
        }

        fun safeDecryptBackupJson(rawJson: String, password: String): Result<String> = runCatching {
            if (BackupCryptoFallback.utf8ByteLength(rawJson) > BackupCryptoFallback.MAX_BACKUP_BYTES.toLong()) {
                error("Backup JSON exceeds 100 MiB size limit")
            }
            if (password.isEmpty()) error("Encrypted backup requires a password")
            if (isLoaded) {
                val raw = try {
                    decryptBackupJson(rawJson, password)
                } catch (_: UnsatisfiedLinkError) {
                    null
                }
                if (!raw.isNullOrBlank()) {
                    val obj = json.parseToJsonElement(raw) as? JsonObject
                    if (obj?.get("ok")?.jsonPrimitive?.booleanOrNull == true) {
                        val payload = obj["payload"]?.jsonPrimitive?.contentOrNull
                        if (payload != null) return@runCatching payload
                    } else {
                        val err = obj?.get("error")?.jsonPrimitive?.contentOrNull
                            ?: "Incorrect backup password or corrupted encrypted backup"
                        error(err)
                    }
                }
            }
            BackupCryptoFallback.decryptBackupJson(rawJson, password)
        }

        internal fun pbkdf2HmacSha256(
            passwordBytes: ByteArray,
            salt: ByteArray,
            iterations: Int,
            keyLenBytes: Int = 32,
        ): ByteArray = BackupCryptoFallback.pbkdf2HmacSha256(passwordBytes, salt, iterations, keyLenBytes)

        fun safeConvertSubscription(
            raw: String,
            includeAutoGroup: Boolean = false,
            autoIntervalSecs: Int = 600,
            autoMaxCandidates: Int = 0,
        ): String {
            if (isLoaded) {
                val withOpts = try {
                    convertSubscriptionWithOptions(raw, includeAutoGroup, autoIntervalSecs, autoMaxCandidates)
                } catch (_: UnsatisfiedLinkError) {
                    null
                } catch (_: Throwable) {
                    null
                }
                if (!withOpts.isNullOrBlank()) return withOpts
                runCatching { convertSubscription(raw) }
                    .getOrNull()
                    ?.takeIf { it.isNotBlank() }
                    ?.let { return it }
            }
            return raw
        }

        fun safeBuildActiveConfig(
            profileYaml: String,
            settings: AppSettings,
            customRules: List<CustomRuleItem>,
        ): Result<String> = runCatching {
            val settingsJson = MihomoProcessManager.buildCoreSettingsJson(settings)
            val rulesJson = json.encodeToString(customRules)
            safeBuildConfig(
                profileYaml = profileYaml,
                mixedPort = settings.mixedPort,
                controllerPort = settings.controllerPort,
                settingsJson = settingsJson,
                customRulesJson = rulesJson,
                logLevel = sanitizeLogLevel(settings.logLevel),
                autoTestIntervalSec = settings.autoTestIntervalSec,
            )
        }

        fun safeBuildConfig(
            profileYaml: String,
            mixedPort: Int,
            controllerPort: Int,
            settingsJson: String = "",
            customRulesJson: String = "[]",
            logLevel: String = DEFAULT_LOG_LEVEL,
            autoTestIntervalSec: Int = 600,
        ): String {
            if (isLoaded) {
                // Prefer structured result API so exact YAML/settings/rules errors surface to UI/logs.
                val structured = try {
                    buildConfigWithSettingsResult(profileYaml, settingsJson, customRulesJson)
                } catch (_: UnsatisfiedLinkError) {
                    null
                }
                if (!structured.isNullOrBlank()) {
                    val parsed = runCatching {
                        json.decodeFromString<ConfigBuildResultDto>(structured)
                    }.getOrNull()
                    if (parsed != null) {
                        if (parsed.ok && !parsed.yaml.isNullOrBlank()) {
                            return parsed.yaml
                        }
                        val errMsg = parsed.error?.takeIf { it.isNotBlank() }
                            ?: "Failed to build VPN configuration from profile YAML."
                        Log.e(TAG, "buildConfigWithSettingsResult failed: $errMsg")
                        throw IllegalStateException(errMsg)
                    }
                }

                // Fallback for older prebuilt libqzyrium_mobile.so without *Result symbol.
                val result = runCatching {
                    buildConfigWithSettings(profileYaml, settingsJson, customRulesJson)
                }
                val rendered = result.getOrNull()?.takeIf { it.isNotBlank() }
                if (rendered != null) {
                    return rendered
                }
                val cause = result.exceptionOrNull()
                Log.e(TAG, "buildConfigWithSettings failed; failing closed", cause)
                throw IllegalStateException(
                    "Failed to build VPN configuration from profile YAML. Check profile syntax and custom rules.",
                    cause,
                )
            }
            return buildFallbackConfig(
                profileYaml,
                mixedPort,
                controllerPort,
                sanitizeLogLevel(logLevel),
                autoTestIntervalSec,
            )
        }

        fun safeParseSubscriptionMetadata(
            headers: Map<String, String>,
            yamlContent: String,
        ): SubscriptionMetadataDto? =
            callNativeJson("parseSubscriptionMetadata") {
                parseSubscriptionMetadata(json.encodeToString(headers), yamlContent)
            }

        fun safeServiceCheckPresets(): ServiceCheckPresetsDto? =
            callNativeJson("serviceCheckPresets") { serviceCheckPresets() }

        fun safeClassifyServiceCheck(
            target: ServiceCheckTargetDto,
            statusCode: Int,
            body: String,
            finalUrl: String,
            regionHint: String,
        ): ClassifiedServiceCheckDto? {
            val parsed = callNativeJson<ClassifiedServiceCheckDto>(
                "classifyServiceCheck",
                logDecodeError = true,
            ) {
                classifyServiceCheck(json.encodeToString(target), statusCode, body, finalUrl, regionHint)
            } ?: return null
            if (parsed.ok == false || !parsed.error.isNullOrBlank()) {
                Log.w(TAG, "classifyServiceCheck native error: ${parsed.error ?: "unknown error"}")
                return null
            }
            return parsed.takeIf { it.status.isNotBlank() }
        }

        fun safeParseBaseRulesFromYaml(profileYaml: String): List<VisualRuleItem> {
            if (profileYaml.isBlank()) return emptyList()
            callNativeJson<List<VisualRuleItem>>("parseBaseRulesFromYaml") {
                parseBaseRulesFromYaml(profileYaml)
            }?.let { return it }
            return fallbackParseBaseRulesFromYaml(profileYaml)
        }

        fun safeMergeRuleOverrides(
            baseRules: List<VisualRuleItem>,
            customRules: List<CustomRuleItem>,
        ): List<VisualRuleItem>? {
            val parsed = callNativeJson<VisualRulesResultDto>("mergeRuleOverrides") {
                mergeRuleOverrides(json.encodeToString(baseRules), json.encodeToString(customRules))
            } ?: return null
            if (!parsed.ok) {
                Log.w(TAG, "mergeRuleOverrides error: ${parsed.error}")
                return null
            }
            return parsed.rules
        }

        fun safeToCustomRules(visualRules: List<VisualRuleItem>): List<CustomRuleItem>? {
            val parsed = callNativeJson<CustomRulesResultDto>("toCustomRules") {
                toCustomRules(json.encodeToString(visualRules))
            } ?: return null
            if (!parsed.ok) {
                Log.w(TAG, "toCustomRules error: ${parsed.error}")
                return null
            }
            return parsed.rules
        }

        fun safeCollectProxyGroupsFromYaml(profileYaml: String): List<String> {
            if (profileYaml.isBlank()) return emptyList()
            return callNativeJson<List<String>>("collectProxyGroupsFromYaml") {
                collectProxyGroupsFromYaml(profileYaml)
            }.orEmpty()
        }

        internal fun fallbackParseBaseRulesFromYaml(profileYaml: String): List<VisualRuleItem> {
            val out = mutableListOf<VisualRuleItem>()
            var inRules = false
            val seenCounts = mutableMapOf<String, Int>()
            for (line in profileYaml.lineSequence()) {
                val trimmed = line.trim()
                if (trimmed.isEmpty() || trimmed.startsWith("#")) continue
                if (!line[0].isWhitespace()) {
                    inRules = trimmed.startsWith("rules:")
                    continue
                }
                if (!inRules) continue
                if (!trimmed.startsWith("-")) continue
                val rawRule = trimmed.removePrefix("-").trim().trim('"', '\'')
                if (rawRule.isEmpty()) continue
                val occ = seenCounts.getOrDefault(rawRule, 0)
                seenCounts[rawRule] = occ + 1
                val parts = rawRule.split(',').map { it.trim() }
                val ruleType = parts.getOrNull(0).orEmpty().uppercase()
                val payload = if (ruleType == "MATCH") "" else parts.getOrNull(1).orEmpty()
                val proxy = if (ruleType == "MATCH") {
                    parts.getOrNull(1).orEmpty()
                } else {
                    parts.getOrNull(2).orEmpty()
                }
                val extra = if (ruleType == "MATCH") parts.drop(2) else parts.drop(3)
                out.add(
                    VisualRuleItem(
                        id = "base:$occ:$rawRule",
                        ruleType = ruleType,
                        payload = payload,
                        proxy = proxy,
                        additionalParams = extra,
                        isCustom = false,
                        sourceRule = rawRule,
                        sourceOccurrence = occ,
                        enabled = true,
                    ),
                )
            }
            return out
        }

        /**
         * Validates and normalizes custom theme pack JSON via Rust `qzyrium_core::themes::ThemeStore::validate`.
         * Returns `null` only when `libqzyrium_mobile.so` is unavailable or predates `validateCustomTheme`.
         */
        fun safeValidateCustomTheme(rawJson: String): Result<CustomThemePack>? {
            val parsed = callNativeJson<ThemeValidationResultDto>("validateCustomTheme") {
                validateCustomTheme(rawJson)
            } ?: return null
            return if (parsed.ok && parsed.theme != null) {
                Result.success(parsed.theme.copy(builtIn = false))
            } else {
                Result.failure(
                    IllegalArgumentException(
                        parsed.error?.takeIf { it.isNotBlank() } ?: "Invalid theme JSON",
                    ),
                )
            }
        }

        fun safeSampleThemeTemplate(): String? =
            callNativeRaw("sampleThemeTemplate") { sampleThemeTemplate() }

        fun safeParseOfflineProxies(
            profileYaml: String,
            runDir: String,
            selectedJson: String,
        ): String? {
            if (!isLoaded) return null
            return runCatching { parseOfflineProxies(profileYaml, runDir, selectedJson) }.getOrNull()
        }

        fun safeParseDeepLink(rawUri: String): Pair<String, String?>? {
            if (isLoaded) {
                val nativeRes = try {
                    parseClashDeepLink(rawUri)
                } catch (_: UnsatisfiedLinkError) {
                    return fallbackParseDeepLink(rawUri)
                } catch (t: Throwable) {
                    Log.w(TAG, "parseClashDeepLink failed: ${t.message}")
                    return null
                }
                if (nativeRes.isNullOrBlank()) return null
                val obj = runCatching { json.decodeFromString<JsonObject>(nativeRes) }.getOrNull()
                    ?: return null
                if (obj["ok"]?.jsonPrimitive?.booleanOrNull != true) {
                    return null
                }
                val url = obj["url"]?.jsonPrimitive?.contentOrNull?.trim()?.takeIf { it.isNotBlank() }
                    ?: return null
                if (!SafeImageLoader.isValidHttpsExternalUrl(url)) return null
                val name = obj["name"]?.jsonPrimitive?.contentOrNull?.trim()?.takeIf { it.isNotBlank() }
                return url to name
            }
            return fallbackParseDeepLink(rawUri)
        }

        internal fun fallbackParseDeepLink(rawUri: String): Pair<String, String?>? = runCatching {
            val trimmed = rawUri.trim()
            if (trimmed.isEmpty()) return null
            val parsed = URI(trimmed)
            val scheme = parsed.scheme?.lowercase(Locale.US) ?: return null
            if (scheme !in ALLOWED_DEEP_LINK_SCHEMES) return null
            if (!parsed.rawUserInfo.isNullOrEmpty()) return null
            val rawQuery = parsed.rawQuery?.takeIf { it.isNotBlank() } ?: return null
            val params = mutableMapOf<String, String>()
            for (pair in rawQuery.split('&')) {
                if (pair.isEmpty()) continue
                val eqIdx = pair.indexOf('=')
                if (eqIdx <= 0) continue
                val key = URLDecoder.decode(pair.substring(0, eqIdx), "UTF-8")
                if (key !in params) {
                    params[key] = URLDecoder.decode(pair.substring(eqIdx + 1), "UTF-8")
                }
            }
            val url = params["url"]?.trim()?.takeIf { it.isNotBlank() } ?: return null
            if (!SafeImageLoader.isValidHttpsExternalUrl(url)) return null
            val name = params["name"]?.trim()?.takeIf { it.isNotBlank() }
            url to name
        }.getOrNull()

        fun safeValidateRule(ruleType: String, payload: String): Pair<Boolean, String?> {
            if (isLoaded) {
                runCatching { validateRule(ruleType, payload) }.getOrNull()?.let { res ->
                    runCatching {
                        val parsed = json.decodeFromString<RuleValidationDto>(res)
                        return parsed.valid to parsed.error
                    }
                }
            }
            if (ruleType.equals("MATCH", ignoreCase = true)) return true to null
            return if (payload.isBlank()) {
                false to "Payload is required"
            } else {
                true to null
            }
        }

        fun localizeCoreError(raw: String, isRu: Boolean): String =
            CoreErrorLocalizer.localize(raw, isRu)

        fun safeCoreVersion(): String {
            if (isLoaded) {
                runCatching { coreVersion() }
                    .getOrNull()
                    ?.takeIf { it.isNotBlank() }
                    ?.let { return it }
            }
            return "fallback"
        }

        fun safeCheckAppUpdate(
            target: String,
            currentVersion: String,
            preferredAbis: List<String> = emptyList(),
            fallbackProxy: String? = null,
        ): Result<AppUpdateCheckDto> {
            if (!isLoaded) {
                return Result.failure(IllegalStateException("Native core library not loaded"))
            }
            val abisCsv = preferredAbis
                .map { it.trim() }
                .filter { it.isNotEmpty() }
                .joinToString(",")
            val proxy = fallbackProxy?.trim().orEmpty()
            val raw = try {
                checkAppUpdateEx(target, currentVersion, abisCsv, proxy)
            } catch (_: UnsatisfiedLinkError) {
                try {
                    checkAppUpdate(target, currentVersion)
                } catch (t: Throwable) {
                    return Result.failure(t)
                }
            } catch (t: Throwable) {
                return Result.failure(t)
            }
            if (raw.isNullOrBlank()) {
                return Result.failure(IllegalStateException("Empty update check response"))
            }
            return runCatching {
                val parsed = json.decodeFromString<AppUpdateCheckDto>(raw)
                if (!parsed.ok) {
                    throw IllegalStateException(
                        parsed.error?.takeIf { it.isNotBlank() } ?: "Update check failed",
                    )
                }
                parsed
            }
        }

        private val LOGFMT_REGEX = Regex("""^(?:time="([^"]+)"\s+)?level=(\w+)\s+msg=("(?:[^"\\]|\\.)*"|.*)$""")

        fun parseLogfmtFast(raw: String): ParsedMihomoLog {
            val trimmed = raw.trim()
            if (trimmed.isEmpty()) return ParsedMihomoLog(level = null, message = "")
            val match = LOGFMT_REGEX.matchEntire(trimmed)
            if (match != null) {
                val lvl = when (match.groupValues[2].lowercase()) {
                    "trace", "debug" -> "debug"
                    "warn", "warning" -> "warning"
                    "fatal", "panic", "error" -> "error"
                    else -> "info"
                }
                val rawMsg = match.groupValues[3]
                val msg = if (rawMsg.length >= 2 && rawMsg.startsWith("\"") && rawMsg.endsWith("\"")) {
                    if (rawMsg.contains("\\u") || rawMsg.contains("\\n") || rawMsg.contains("\\t")) {
                        runCatching { json.parseToJsonElement(rawMsg).jsonPrimitive.content }
                            .getOrElse { rawMsg.substring(1, rawMsg.length - 1).replace("\\\"", "\"").replace("\\\\", "\\") }
                    } else {
                        rawMsg.substring(1, rawMsg.length - 1).replace("\\\"", "\"").replace("\\\\", "\\")
                    }
                } else {
                    rawMsg
                }
                return ParsedMihomoLog(level = lvl, message = msg)
            }
            val fallbackLevel = when {
                trimmed.contains("level=error", ignoreCase = true) -> "error"
                trimmed.contains("level=warning", ignoreCase = true) || trimmed.contains("level=warn", ignoreCase = true) -> "warning"
                trimmed.contains("level=debug", ignoreCase = true) -> "debug"
                else -> null
            }
            return ParsedMihomoLog(level = fallbackLevel, message = trimmed)
        }

        fun safeParseMihomoLogLine(raw: String): ParsedMihomoLog {
            val trimmed = raw.trim()
            if (trimmed.isEmpty()) return ParsedMihomoLog(level = null, message = "")
            if (isLoaded) {
                val native = runCatching { parseMihomoLogLine(trimmed) }.getOrNull()
                if (!native.isNullOrBlank()) {
                    runCatching { json.decodeFromString(ParsedMihomoLog.serializer(), native) }
                        .getOrNull()
                        ?.let { return it }
                }
            }
            return parseLogfmtFast(trimmed)
        }

        fun safeResolveGlobeLocations(
            profileYaml: String,
            runDir: String,
            groups: List<ProxyGroup>,
            nodes: Map<String, ProxyNodeInfo>,
            connectionChains: List<List<String>>,
            origin: GlobePoint?,
            fallbackCountry: String,
            mode: RoutingMode,
            coreRunning: Boolean,
        ): GlobeLocations {
            if (!isLoaded) {
                return GlobeLocations(origin = origin)
            }
            return runCatching {
                val groupsJson = json.encodeToString(groups)
                val nodesJson = json.encodeToString(nodes)
                val connectionsJson = json.encodeToString(
                    connectionChains.mapNotNull { chains ->
                        chains.takeIf { it.isNotEmpty() }?.let { GlobeConnectionChainDto(chains = it) }
                    },
                )
                val originJson = if (origin != null) json.encodeToString(origin) else ""
                val raw = resolveGlobeLocations(
                    profileYaml = profileYaml,
                    runDir = runDir,
                    groupsJson = groupsJson,
                    nodesJson = nodesJson,
                    connectionsJson = connectionsJson,
                    originJson = originJson,
                    fallbackCountry = fallbackCountry,
                    mode = mode.wireValue,
                    coreRunning = coreRunning,
                )
                if (!raw.isNullOrBlank()) {
                    json.decodeFromString<GlobeLocations>(raw)
                } else {
                    GlobeLocations(origin = origin)
                }
            }.getOrElse { err ->
                Log.w(TAG, "resolveGlobeLocations failed: ${err.message}")
                GlobeLocations(origin = origin)
            }
        }

        private fun shouldStripTopLevelKey(key: String): Boolean {
            return key in TOP_LEVEL_OVERRIDE_KEYS ||
                key.startsWith("external-controller") ||
                key.startsWith("external-ui")
        }

        private val AUTO_GROUP_TYPES = setOf("url-test", "fallback", "load-balance")

        private fun clampFallbackProxyGroups(lines: List<String>, minAutoIntervalSec: Int): List<String> {
            val out = ArrayList<String>(lines.size + 8)
            var inProxyGroups = false
            var itemLines = mutableListOf<String>()
            var itemIndent = -1

            fun flushItem() {
                if (itemLines.isEmpty()) return
                val typeLine = itemLines.firstOrNull { line ->
                    val t = line.trim().removePrefix("-").trim()
                    t.startsWith("type:")
                }
                val gtype = typeLine?.substringAfter(':')?.trim()?.trim('"', '\'')?.lowercase(Locale.US)
                if (gtype != null && gtype in AUTO_GROUP_TYPES) {
                    val fieldIndent = if (itemLines.size > 1) {
                        val nextIndent = itemLines[1].indexOfFirst { !it.isWhitespace() }
                        if (nextIndent > itemIndent) " ".repeat(nextIndent) else " ".repeat(itemIndent + 2)
                    } else {
                        " ".repeat(itemIndent + 2)
                    }
                    var hasLazy = false
                    var hasInterval = false
                    val adjusted = itemLines.map { line ->
                        val t = line.trim()
                        val body = if (t.startsWith("-")) t.removePrefix("-").trim() else t
                        when {
                            body.startsWith("lazy:") -> {
                                hasLazy = true
                                val prefix = line.substring(0, line.indexOf("lazy:"))
                                "${prefix}lazy: true"
                            }
                            body.startsWith("interval:") -> {
                                hasInterval = true
                                val rawVal = body.substringAfter(':').trim().trim('"', '\'').toIntOrNull()
                                if (rawVal == null || rawVal < minAutoIntervalSec) {
                                    val prefix = line.substring(0, line.indexOf("interval:"))
                                    "${prefix}interval: $minAutoIntervalSec"
                                } else {
                                    line
                                }
                            }
                            else -> line
                        }
                    }.toMutableList()
                    if (!hasLazy) adjusted.add("${fieldIndent}lazy: true")
                    if (!hasInterval) adjusted.add("${fieldIndent}interval: $minAutoIntervalSec")
                    out.addAll(adjusted)
                } else {
                    out.addAll(itemLines)
                }
                itemLines = mutableListOf()
                itemIndent = -1
            }

            for (line in lines) {
                val trimmed = line.trim()
                if (trimmed.isEmpty() || trimmed.startsWith("#")) {
                    if (inProxyGroups && itemLines.isNotEmpty()) {
                        itemLines.add(line)
                    } else {
                        out.add(line)
                    }
                    continue
                }
                val indent = line.indexOfFirst { !it.isWhitespace() }.coerceAtLeast(0)
                if (indent == 0) {
                    if (inProxyGroups) flushItem()
                    inProxyGroups = trimmed.startsWith("proxy-groups:")
                    out.add(line)
                    continue
                }
                if (!inProxyGroups) {
                    out.add(line)
                    continue
                }
                if (trimmed.startsWith("-") && (itemIndent == -1 || indent <= itemIndent)) {
                    flushItem()
                    itemIndent = indent
                    itemLines.add(line)
                } else if (itemLines.isNotEmpty()) {
                    itemLines.add(line)
                } else {
                    out.add(line)
                }
            }
            if (inProxyGroups) flushItem()
            return out
        }

        internal fun buildFallbackConfig(
            profileYaml: String,
            mixedPort: Int,
            controllerPort: Int,
            logLevel: String = DEFAULT_LOG_LEVEL,
            autoTestIntervalSec: Int = 600,
        ): String {
            val normalizedYaml = profileYaml.trimStart('\uFEFF')
            val firstContentLine = normalizedYaml.lineSequence()
                .map { it.trimStart('\uFEFF').trim() }
                .firstOrNull { it.isNotEmpty() && !it.startsWith("#") && it != "---" }
            if (firstContentLine != null && firstContentLine.startsWith("{")) {
                throw IllegalArgumentException("Flow/JSON root YAML mappings are not supported in fallback config builder")
            }
            // Strip conflicting and security-sensitive top-level keys (including their indented child blocks)
            // from the source YAML so our port/controller/secret/TUN/mobile-power settings take precedence.
            val cleanedLines = mutableListOf<String>()
            var skippingBlock = false
            for (rawLine in normalizedYaml.lineSequence()) {
                val line = rawLine.trimStart('\uFEFF')
                if (line.isBlank() || line.trimStart().startsWith("#")) {
                    if (!skippingBlock) cleanedLines.add(line)
                    continue
                }
                if (line[0].isWhitespace()) {
                    if (!skippingBlock) cleanedLines.add(line)
                    continue
                }
                val colonIdx = line.indexOf(':')
                if (colonIdx > 0) {
                    val key = line.substring(0, colonIdx)
                        .trimStart('\uFEFF')
                        .trim()
                        .trim('"', '\'')
                        .trimStart('\uFEFF')
                        .lowercase(Locale.US)
                    if (shouldStripTopLevelKey(key)) {
                        skippingBlock = true
                        continue
                    }
                }
                skippingBlock = false
                cleanedLines.add(line)
            }
            val minAutoInterval = autoTestIntervalSec.coerceIn(300, 86_400)
            val cleanedBody = clampFallbackProxyGroups(cleanedLines, minAutoInterval).joinToString("\n")
            val secret = NetworkClients.sessionControllerSecret
            require(secret.isNotBlank()) { "Session controller secret is empty" }
            val resolvedLogLevel = sanitizeLogLevel(logLevel)
            return buildString {
                appendLine("mixed-port: $mixedPort")
                appendLine("allow-lan: false")
                appendLine("bind-address: 127.0.0.1")
                appendLine("mode: rule")
                appendLine("log-level: $resolvedLogLevel")
                appendLine("external-controller: 127.0.0.1:$controllerPort")
                appendLine("secret: \"$secret\"")
                appendLine("ipv6: false")
                appendLine("find-process-mode: off")
                appendLine("geodata-loader: memconservative")
                appendLine("geo-auto-update: false")
                appendLine("tcp-concurrent: false")
                appendLine("disable-keep-alive: true")
                appendLine("geosite-matcher: succinct")
                appendLine("keep-alive-idle: 600")
                appendLine("keep-alive-interval: 60")
                appendLine("profile:")
                appendLine("  store-selected: false")
                appendLine("  store-fake-ip: false")
                appendLine("tun:")
                appendLine("  enable: false")
                appendLine()
                append(cleanedBody)
            }
        }
    }
}
