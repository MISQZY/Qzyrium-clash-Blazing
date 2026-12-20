package com.qzyrium.vpn

import android.util.Log
import com.qzyrium.vpn.core.JsonFormats
import com.qzyrium.vpn.core.MihomoProcessManager
import com.qzyrium.vpn.core.NetworkClients
import com.qzyrium.vpn.core.SafeImageLoader
import com.qzyrium.vpn.data.AppSettings
import com.qzyrium.vpn.data.ConnectionEntry
import com.qzyrium.vpn.data.CustomRuleItem
import com.qzyrium.vpn.data.CustomThemePack
import com.qzyrium.vpn.data.GlobeLocations
import com.qzyrium.vpn.data.GlobePoint
import com.qzyrium.vpn.data.ProxyGroup
import com.qzyrium.vpn.data.ProxyNodeInfo
import com.qzyrium.vpn.data.RoutingMode
import com.qzyrium.vpn.data.VisualRuleItem
import com.qzyrium.vpn.data.sanitizeLogLevel
import kotlinx.serialization.Serializable
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonPrimitive
import okio.ByteString.Companion.decodeBase64
import okio.ByteString.Companion.toByteString
import java.net.URI
import java.net.URLDecoder
import java.nio.ByteBuffer
import java.nio.charset.CodingErrorAction
import java.security.SecureRandom
import java.util.Locale
import javax.crypto.Cipher
import javax.crypto.Mac
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec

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

        fun isEncryptedBackupJson(rawJson: String): Boolean {
            val trimmed = rawJson.trimStart()
            if (!trimmed.startsWith("{")) return false
            return runCatching {
                val obj = json.parseToJsonElement(trimmed) as? JsonObject
                obj?.get("format")?.jsonPrimitive?.contentOrNull == "qzyrium-backup-encrypted"
            }.getOrDefault(false)
        }

        fun safeEncryptBackupJson(plaintextJson: String, password: String): Result<String> = runCatching {
            require(password.isNotEmpty()) { "Backup encryption password must not be empty" }
            if (plaintextJson.toByteArray(Charsets.UTF_8).size > MAX_BACKUP_BYTES) {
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
            encryptBackupJsonJvmFallback(plaintextJson, password)
        }

        fun safeDecryptBackupJson(rawJson: String, password: String): Result<String> = runCatching {
            if (rawJson.toByteArray(Charsets.UTF_8).size > MAX_BACKUP_BYTES) {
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
            decryptBackupJsonJvmFallback(rawJson, password)
        }

        @Serializable
        private data class EncryptedBackupEnvelope(
            val format: String,
            val version: Int,
            val kdf: String,
            val iterations: Int,
            val cipher: String,
            val salt: String,
            val nonce: String,
            val ciphertext: String,
        )

        private const val MAX_BACKUP_BYTES = 100 * 1024 * 1024
        private const val BACKUP_ENC_FORMAT = "qzyrium-backup-encrypted"
        private const val BACKUP_ENC_AAD = "qzyrium-backup-encrypted:v1"
        private const val BACKUP_PBKDF2_ITERS = 600_000

        /**
         * Pure-JVM RFC 2898 / RFC 6070 PBKDF2-HMAC-SHA256 using `HmacSHA256` (available since API 1),
         * avoiding `SecretKeyFactory("PBKDF2WithHmacSHA256")` which is missing on Android 7.0–7.1 (API 24–25)
         * and matching Rust `ring::pbkdf2` UTF-8 password byte encoding.
         */
        internal fun pbkdf2HmacSha256(
            passwordBytes: ByteArray,
            salt: ByteArray,
            iterations: Int,
            keyLenBytes: Int = 32,
        ): ByteArray {
            require(iterations > 0) { "Invalid PBKDF2 iteration count in encrypted backup" }
            require(keyLenBytes > 0) { "Invalid PBKDF2 key length" }
            val mac = Mac.getInstance("HmacSHA256")
            val keyMaterial = if (passwordBytes.isEmpty()) ByteArray(1) else passwordBytes
            mac.init(SecretKeySpec(keyMaterial, "HmacSHA256"))
            val hashLen = mac.macLength
            val blockCount = (keyLenBytes + hashLen - 1) / hashLen
            val derived = ByteArray(keyLenBytes)
            val intBlock = ByteArray(4)
            var offset = 0
            for (blockIndex in 1..blockCount) {
                intBlock[0] = ((blockIndex ushr 24) and 0xFF).toByte()
                intBlock[1] = ((blockIndex ushr 16) and 0xFF).toByte()
                intBlock[2] = ((blockIndex ushr 8) and 0xFF).toByte()
                intBlock[3] = (blockIndex and 0xFF).toByte()
                mac.update(salt)
                mac.update(intBlock)
                var u = mac.doFinal()
                val t = u.copyOf()
                try {
                    for (iter in 2..iterations) {
                        u = mac.doFinal(u)
                        for (i in t.indices) {
                            t[i] = (t[i].toInt() xor u[i].toInt()).toByte()
                        }
                    }
                    val toCopy = minOf(hashLen, keyLenBytes - offset)
                    System.arraycopy(t, 0, derived, offset, toCopy)
                    offset += toCopy
                } finally {
                    u.fill(0)
                    t.fill(0)
                }
            }
            return derived
        }

        private fun deriveAesKey(password: String, salt: ByteArray, iterations: Int): SecretKeySpec {
            val pwBytes = password.toByteArray(Charsets.UTF_8)
            val keyBytes = try {
                pbkdf2HmacSha256(pwBytes, salt, iterations, 32)
            } finally {
                pwBytes.fill(0)
            }
            return try {
                SecretKeySpec(keyBytes, "AES")
            } finally {
                keyBytes.fill(0)
            }
        }

        private fun encryptBackupJsonJvmFallback(plaintextJson: String, password: String): String {
            val plaintextBytes = plaintextJson.toByteArray(Charsets.UTF_8)
            if (plaintextBytes.size > MAX_BACKUP_BYTES) {
                error("Backup JSON exceeds 100 MiB size limit")
            }
            val rng = SecureRandom()
            val salt = ByteArray(16).also { rng.nextBytes(it) }
            val nonce = ByteArray(12).also { rng.nextBytes(it) }
            val key = deriveAesKey(password, salt, BACKUP_PBKDF2_ITERS)
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.ENCRYPT_MODE, key, GCMParameterSpec(128, nonce))
            cipher.updateAAD(BACKUP_ENC_AAD.toByteArray(Charsets.UTF_8))
            val sealed = cipher.doFinal(plaintextBytes)
            return json.encodeToString(
                EncryptedBackupEnvelope(
                    format = BACKUP_ENC_FORMAT,
                    version = 1,
                    kdf = "pbkdf2-hmac-sha256",
                    iterations = BACKUP_PBKDF2_ITERS,
                    cipher = "aes-256-gcm",
                    salt = salt.toByteString().base64(),
                    nonce = nonce.toByteString().base64(),
                    ciphertext = sealed.toByteString().base64(),
                ),
            )
        }

        private fun decryptBackupJsonJvmFallback(rawJson: String, password: String): String {
            if (rawJson.toByteArray(Charsets.UTF_8).size > MAX_BACKUP_BYTES) {
                error("Backup JSON exceeds 100 MiB size limit")
            }
            val env = runCatching { json.decodeFromString<EncryptedBackupEnvelope>(rawJson) }
                .getOrElse { error("Invalid encrypted Qzyrium backup format") }
            if (env.format != BACKUP_ENC_FORMAT || env.version != 1) {
                error("Unsupported encrypted backup format or version")
            }
            if (env.kdf != "pbkdf2-hmac-sha256" || env.cipher != "aes-256-gcm") {
                error("Unsupported encrypted backup cipher or KDF")
            }
            if (env.iterations !in 100_000..2_000_000) {
                error("Invalid PBKDF2 iteration count in encrypted backup")
            }
            val salt = env.salt.trim().decodeBase64()?.toByteArray()
                ?.takeIf { it.size == 16 }
                ?: error("Invalid salt length in encrypted backup")
            val nonce = env.nonce.trim().decodeBase64()?.toByteArray()
                ?.takeIf { it.size == 12 }
                ?: error("Invalid nonce length in encrypted backup")
            val sealed = env.ciphertext.trim().decodeBase64()?.toByteArray()
                ?: error("Invalid base64 ciphertext in encrypted backup")
            if (sealed.size > MAX_BACKUP_BYTES) {
                error("Encrypted backup payload exceeds 100 MiB size limit")
            }
            val key = deriveAesKey(password, salt, env.iterations)
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(128, nonce))
            cipher.updateAAD(BACKUP_ENC_AAD.toByteArray(Charsets.UTF_8))
            val plain = runCatching { cipher.doFinal(sealed) }
                .getOrElse { error("Incorrect backup password or corrupted encrypted backup") }
            val decoder = Charsets.UTF_8.newDecoder()
                .onMalformedInput(CodingErrorAction.REPORT)
                .onUnmappableCharacter(CodingErrorAction.REPORT)
            return runCatching { decoder.decode(ByteBuffer.wrap(plain)).toString() }
                .getOrElse { error("Decrypted backup is not valid UTF-8") }
        }

        fun safeConvertSubscription(raw: String): String {
            if (isLoaded) {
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
            )
        }

        fun safeBuildConfig(
            profileYaml: String,
            mixedPort: Int,
            controllerPort: Int,
            settingsJson: String = "",
            customRulesJson: String = "[]",
            logLevel: String = "info",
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
            return buildFallbackConfig(profileYaml, mixedPort, controllerPort, sanitizeLogLevel(logLevel))
        }

        fun safeParseSubscriptionMetadata(
            headers: Map<String, String>,
            yamlContent: String,
        ): SubscriptionMetadataDto? {
            if (!isLoaded) return null
            val raw = try {
                val headersJson = json.encodeToString(headers)
                parseSubscriptionMetadata(headersJson, yamlContent)
            } catch (_: UnsatisfiedLinkError) {
                return null
            } catch (t: Throwable) {
                Log.w(TAG, "parseSubscriptionMetadata failed: ${t.message}")
                return null
            }
            if (raw.isNullOrBlank()) return null
            return runCatching {
                json.decodeFromString<SubscriptionMetadataDto>(raw)
            }.getOrNull()
        }

        fun safeServiceCheckPresets(): ServiceCheckPresetsDto? {
            if (!isLoaded) return null
            val raw = try {
                serviceCheckPresets()
            } catch (_: UnsatisfiedLinkError) {
                return null
            } catch (t: Throwable) {
                Log.w(TAG, "serviceCheckPresets failed: ${t.message}")
                return null
            }
            if (raw.isNullOrBlank()) return null
            return runCatching {
                json.decodeFromString<ServiceCheckPresetsDto>(raw)
            }.getOrNull()
        }

        fun safeClassifyServiceCheck(
            target: ServiceCheckTargetDto,
            statusCode: Int,
            body: String,
            finalUrl: String,
            regionHint: String,
        ): ClassifiedServiceCheckDto? {
            if (!isLoaded) return null
            val raw = try {
                val targetJson = json.encodeToString(target)
                classifyServiceCheck(targetJson, statusCode, body, finalUrl, regionHint)
            } catch (_: UnsatisfiedLinkError) {
                return null
            } catch (t: Throwable) {
                Log.w(TAG, "classifyServiceCheck failed: ${t.message}")
                return null
            }
            if (raw.isNullOrBlank()) return null
            val parsed = runCatching {
                json.decodeFromString<ClassifiedServiceCheckDto>(raw)
            }.onFailure { err ->
                Log.w(TAG, "classifyServiceCheck decode failed: ${err.message}")
            }.getOrNull() ?: return null
            if (parsed.ok == false || !parsed.error.isNullOrBlank()) {
                Log.w(TAG, "classifyServiceCheck native error: ${parsed.error ?: "unknown error"}")
                return null
            }
            return parsed.takeIf { it.status.isNotBlank() }
        }

        fun safeParseBaseRulesFromYaml(profileYaml: String): List<VisualRuleItem> {
            if (profileYaml.isBlank()) return emptyList()
            if (isLoaded) {
                val raw = try {
                    parseBaseRulesFromYaml(profileYaml)
                } catch (_: UnsatisfiedLinkError) {
                    null
                } catch (t: Throwable) {
                    Log.w(TAG, "parseBaseRulesFromYaml failed: ${t.message}")
                    null
                }
                if (!raw.isNullOrBlank()) {
                    runCatching { json.decodeFromString<List<VisualRuleItem>>(raw) }
                        .getOrNull()
                        ?.let { return it }
                }
            }
            return fallbackParseBaseRulesFromYaml(profileYaml)
        }

        fun safeMergeRuleOverrides(
            baseRules: List<VisualRuleItem>,
            customRules: List<CustomRuleItem>,
        ): List<VisualRuleItem>? {
            if (!isLoaded) return null
            val raw = try {
                mergeRuleOverrides(json.encodeToString(baseRules), json.encodeToString(customRules))
            } catch (_: UnsatisfiedLinkError) {
                return null
            } catch (t: Throwable) {
                Log.w(TAG, "mergeRuleOverrides failed: ${t.message}")
                return null
            }
            if (raw.isNullOrBlank()) return null
            val parsed = runCatching { json.decodeFromString<VisualRulesResultDto>(raw) }.getOrNull() ?: return null
            if (!parsed.ok) {
                Log.w(TAG, "mergeRuleOverrides error: ${parsed.error}")
                return null
            }
            return parsed.rules
        }

        fun safeToCustomRules(visualRules: List<VisualRuleItem>): List<CustomRuleItem>? {
            if (!isLoaded) return null
            val raw = try {
                toCustomRules(json.encodeToString(visualRules))
            } catch (_: UnsatisfiedLinkError) {
                return null
            } catch (t: Throwable) {
                Log.w(TAG, "toCustomRules failed: ${t.message}")
                return null
            }
            if (raw.isNullOrBlank()) return null
            val parsed = runCatching { json.decodeFromString<CustomRulesResultDto>(raw) }.getOrNull() ?: return null
            if (!parsed.ok) {
                Log.w(TAG, "toCustomRules error: ${parsed.error}")
                return null
            }
            return parsed.rules
        }

        fun safeCollectProxyGroupsFromYaml(profileYaml: String): List<String> {
            if (profileYaml.isBlank() || !isLoaded) return emptyList()
            val raw = try {
                collectProxyGroupsFromYaml(profileYaml)
            } catch (_: UnsatisfiedLinkError) {
                return emptyList()
            } catch (t: Throwable) {
                Log.w(TAG, "collectProxyGroupsFromYaml failed: ${t.message}")
                return emptyList()
            }
            if (raw.isNullOrBlank()) return emptyList()
            return runCatching { json.decodeFromString<List<String>>(raw) }.getOrDefault(emptyList())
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
            if (!isLoaded) return null
            val raw = try {
                validateCustomTheme(rawJson)
            } catch (_: UnsatisfiedLinkError) {
                return null
            } catch (t: Throwable) {
                Log.w(TAG, "validateCustomTheme failed: ${t.message}")
                return null
            }
            if (raw.isNullOrBlank()) return null
            val parsed = runCatching {
                json.decodeFromString<ThemeValidationResultDto>(raw)
            }.getOrNull() ?: return null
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

        fun safeSampleThemeTemplate(): String? {
            if (!isLoaded) return null
            return try {
                sampleThemeTemplate()?.takeIf { it.isNotBlank() }
            } catch (_: UnsatisfiedLinkError) {
                null
            } catch (t: Throwable) {
                Log.w(TAG, "sampleThemeTemplate failed: ${t.message}")
                null
            }
        }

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

        fun localizeCoreError(raw: String, isRu: Boolean): String {
            if (!isRu) return raw
            val trimmed = raw.trim()
            return when {
                trimmed == "Payload is required" || trimmed == "Payload cannot be empty" ->
                    "Укажите значение правила"
                trimmed == "Payload cannot contain newlines or control characters" ->
                    "Значение не может содержать переносы строк или управляющие символы"
                trimmed.startsWith("Expected valid IP or CIDR suffix") ->
                    "Ожидается корректный IP или CIDR (например, 8.8.8.8/24)"
                trimmed.startsWith("Expected numeric ASN") ->
                    "Ожидается числовой ASN (например, 13335)"
                trimmed == "Expected 'tcp' or 'udp'" ->
                    "Ожидается «tcp» или «udp»"
                trimmed.startsWith("Expected country code") ->
                    "Ожидается код страны (например, RU, US, CN)"
                trimmed == "Logical rule nesting is too deep" ->
                    "Слишком глубокая вложенность логического правила"
                trimmed == "Logical rule clause must be formatted as (TYPE,PAYLOAD)" ->
                    "Условие логического правила должно быть в формате (TYPE,PAYLOAD)"
                trimmed.startsWith("Logical rules must be wrapped in parentheses") ->
                    "Логические правила должны быть заключены в скобки, например ((DOMAIN,example.com),(NETWORK,UDP))"
                trimmed == "Logical rule must contain at least one clause" ->
                    "Логическое правило должно содержать хотя бы одно условие"
                trimmed == "NOT rule expects exactly 1 clause" ->
                    "Правило NOT требует ровно 1 условие"
                trimmed.endsWith("rule expects at least 2 clauses") -> {
                    val rt = trimmed.substringBefore(" rule expects").trim()
                    "Правило $rt требует не менее 2 условий"
                }
                trimmed.startsWith("Enter a hostname without protocol") ->
                    "Введите домен без протокола, слэшей, запятых и пробелов (например, example.com)"
                trimmed == "Domain keyword cannot contain spaces or commas" ->
                    "Ключевое слово домена не может содержать пробелы или запятые"
                trimmed == "Regex payload cannot contain commas" ->
                    "Регулярное выражение не может содержать запятые"
                trimmed.startsWith("Invalid regular expression:") ->
                    "Некорректное регулярное выражение: ${trimmed.substringAfter(':').trim()}"
                trimmed == "Rule payload cannot contain commas" ->
                    "Значение правила не может содержать запятые"
                trimmed.startsWith("Expected CIDR notation") ->
                    "Ожидается формат CIDR (например, 192.168.1.0/24)"
                trimmed == "Invalid CIDR prefix length" ->
                    "Некорректная длина префикса CIDR"
                trimmed.startsWith("Expected IPv6 CIDR") ->
                    "Ожидается IPv6 CIDR (например, 2620:0:2d0:200::7/32)"
                trimmed.startsWith("Expected valid IPv4/IPv6 CIDR") ->
                    "Ожидается корректный IPv4/IPv6 CIDR (например, 192.168.1.0/24)"
                trimmed.startsWith("Expected integer or range") ->
                    "Ожидается число или диапазон ${trimmed.substringAfter("range").trim()}"
                trimmed.startsWith("Invalid range start:") ->
                    "Некорректное начало диапазона: ${trimmed.substringAfter(':').trim()}"
                trimmed.startsWith("Invalid range end:") ->
                    "Некорректный конец диапазона: ${trimmed.substringAfter(':').trim()}"
                trimmed.startsWith("Range must be within") ->
                    "Диапазон должен быть в пределах ${trimmed.substringAfter("within").trim()}"
                trimmed.startsWith("Invalid number:") ->
                    "Некорректное число: ${trimmed.substringAfter(':').trim()}"
                trimmed.startsWith("Value must be within") ->
                    "Значение должно быть в пределах ${trimmed.substringAfter("within").trim()}"
                trimmed.startsWith("Invalid YAML: '") &&
                    trimmed.endsWith("' object entries must contain a string 'rule' field") -> {
                    val field = trimmed
                        .removePrefix("Invalid YAML: '")
                        .removeSuffix("' object entries must contain a string 'rule' field")
                    "Некорректный YAML: объекты в '$field' должны содержать строковое поле 'rule'"
                }
                trimmed.startsWith("Invalid YAML: '") &&
                    trimmed.endsWith("' entries must be strings or rule objects") -> {
                    val field = trimmed
                        .removePrefix("Invalid YAML: '")
                        .removeSuffix("' entries must be strings or rule objects")
                    "Некорректный YAML: элементы '$field' должны быть строками или объектами правил"
                }
                trimmed.startsWith("Invalid YAML: '") && trimmed.endsWith("' must be a sequence") -> {
                    val field = trimmed
                        .removePrefix("Invalid YAML: '")
                        .removeSuffix("' must be a sequence")
                    "Некорректный YAML: '$field' должен быть списком"
                }
                trimmed.startsWith("Invalid YAML:") ->
                    "Некорректный YAML: ${trimmed.substringAfter(':').trim()}"
                trimmed == "YAML must contain a 'rules:' sequence" ->
                    "YAML должен содержать список 'rules:'"
                trimmed == "Invalid port range" ->
                    "Некорректный диапазон портов"
                trimmed.startsWith("Invalid mixed-port or controller-port") ->
                    "Некорректный mixed-port или controller-port (допустимо 1–65535)"
                trimmed.startsWith("Invalid settings JSON:") ->
                    "Некорректный JSON настроек: ${trimmed.substringAfter(':').trim()}"
                trimmed.startsWith("Invalid settings:") ->
                    "Некорректные настройки: ${trimmed.substringAfter(':').trim()}"
                trimmed.startsWith("Invalid customRules JSON:") ->
                    "Некорректный JSON пользовательских правил: ${trimmed.substringAfter(':').trim()}"
                trimmed.startsWith("Invalid baseRules JSON:") ->
                    "Некорректный JSON базовых правил: ${trimmed.substringAfter(':').trim()}"
                trimmed.startsWith("Invalid visualRules JSON:") ->
                    "Некорректный JSON визуальных правил: ${trimmed.substringAfter(':').trim()}"
                trimmed.startsWith("Unsupported rule type:") ->
                    "Неподдерживаемый тип правила: ${trimmed.substringAfter(':').trim()}"
                trimmed.startsWith("Unknown rule type:") ->
                    "Неизвестный тип правила: ${trimmed.substringAfter(':').trim()}"
                trimmed == "Rule type is required" ->
                    "Укажите тип правила"
                trimmed == "Proxy target is required" ->
                    "Укажите целевой прокси или группу"
                trimmed == "Proxy target cannot contain commas or control characters" ->
                    "Целевой прокси не может содержать запятые или управляющие символы"
                trimmed == "Additional rule parameter contains invalid characters" ->
                    "Дополнительный параметр правила содержит недопустимые символы"
                trimmed.startsWith("Rule type ") && trimmed.endsWith(" does not support no-resolve") -> {
                    val rt = trimmed
                        .removePrefix("Rule type ")
                        .removeSuffix(" does not support no-resolve")
                        .trim()
                    "Тип правила $rt не поддерживает параметр no-resolve"
                }
                trimmed.startsWith("Rule type ") && trimmed.endsWith(" does not support src") -> {
                    val rt = trimmed
                        .removePrefix("Rule type ")
                        .removeSuffix(" does not support src")
                        .trim()
                    "Тип правила $rt не поддерживает параметр src"
                }
                trimmed.startsWith("Unsupported rule parameter:") ->
                    "Неподдерживаемый параметр правила: ${trimmed.substringAfter(':').trim()}"
                trimmed.startsWith("SUB-RULE payload must be wrapped") ->
                    "Значение SUB-RULE должно быть в скобках, например (NETWORK,tcp)"
                trimmed.startsWith("Invalid SUB-RULE inner rule:") ->
                    "Некорректное внутреннее правило SUB-RULE: ${trimmed.substringAfter(':').trim()}"
                trimmed.startsWith("Invalid logical clause:") ->
                    "Некорректное условие в логическом правиле: ${trimmed.substringAfter(':').trim()}"
                trimmed == "Profile YAML is empty" ->
                    "YAML профиля пуст"
                trimmed == "Invalid profile YAML" ->
                    "Некорректный YAML профиля"
                trimmed.startsWith("Invalid profile YAML:") ->
                    "Некорректный YAML профиля: ${trimmed.substringAfter(':').trim()}"
                trimmed == "Profile YAML must be a mapping" ->
                    "YAML профиля должен быть словарём"
                trimmed.startsWith("Port collision: mixed-port and controller-port cannot both be ") -> {
                    val port = trimmed.substringAfter("cannot both be ").trim()
                    "Конфликт портов: mixed-port и controller-port не могут оба использовать порт $port"
                }
                trimmed.startsWith("Port collision:") ->
                    "Конфликт портов: ${trimmed.substringAfter(':').trim()}"
                trimmed == "Serialization failed" ->
                    "Ошибка сериализации"
                trimmed.startsWith("Update check timed out") ->
                    "Превышено время ожидания проверки обновлений"
                trimmed == "Update check thread panicked" ->
                    "Внутренняя ошибка при проверке обновлений"
                trimmed.startsWith("Unsupported update target:") ->
                    "Неподдерживаемая платформа обновления: ${trimmed.substringAfter(':').trim()}"
                trimmed == "Validation failed" ->
                    "Ошибка проверки правила"
                trimmed.startsWith("Theme JSON exceeds") ->
                    "Размер JSON темы превышает лимит 256 КБ"
                trimmed.startsWith("Invalid theme JSON:") ->
                    "Некорректный JSON темы: ${trimmed.substringAfter(':').trim()}"
                trimmed == "Invalid theme JSON" ->
                    "Некорректный JSON темы"
                trimmed.startsWith("Unsafe identifier:") ->
                    "Недопустимый идентификатор: ${trimmed.substringAfter(':').trim()}"
                trimmed == "Theme name must be 1-80 characters" ->
                    "Название темы должно содержать от 1 до 80 символов"
                trimmed == "Theme ID conflicts with a built-in theme" ||
                    trimmed == "Theme ID conflicts with built-in theme" ->
                    "ID темы конфликтует со встроенной темой"
                trimmed == "Theme base must be 'dark' or 'light'" ->
                    "Базовая тема должна быть «dark» или «light»"
                trimmed == "Theme pack must contain between 1 and 200 color tokens" ->
                    "Тема должна содержать от 1 до 200 цветовых токенов"
                trimmed.startsWith("Invalid theme token key:") ->
                    "Недопустимый ключ токена темы: ${trimmed.substringAfter(':').trim()}"
                trimmed.startsWith("Unsafe or invalid CSS value for token ") -> {
                    val tok = trimmed.removePrefix("Unsafe or invalid CSS value for token ").trim()
                    "Небезопасное или некорректное CSS-значение для токена $tok"
                }
                trimmed == "Theme pack must contain 'colors' or 'tokens' object" ->
                    "JSON темы должен содержать объект 'colors' или 'tokens'"
                trimmed.startsWith("Invalid theme id:") ->
                    "Недопустимый ID темы: ${trimmed.substringAfter(':').trim()}"
                trimmed.startsWith("Invalid value for token ") -> {
                    val tok = trimmed.removePrefix("Invalid value for token ").trim()
                    "Некорректное значение для токена $tok"
                }
                trimmed.startsWith("Invalid identifier:") ->
                    "Недопустимый идентификатор: ${trimmed.substringAfter(':').trim()}"

                // BackgroundImageManager errors
                trimmed == "Image exceeds 15 MiB size limit" ->
                    "Размер изображения превышает лимит 15 МБ"
                trimmed.startsWith("SVG and HTML files are not supported") ->
                    "Файлы SVG и HTML не поддерживаются в качестве фона"
                trimmed.startsWith("Image dimensions exceed") ->
                    "Разрешение изображения превышает допустимый лимит"
                trimmed == "Unable to open selected image" ->
                    "Не удалось открыть выбранное изображение"
                trimmed == "Unable to decode image" ->
                    "Не удалось декодировать изображение"
                trimmed == "Unsupported or corrupt image format" ->
                    "Неподдерживаемый или повреждённый формат изображения"
                trimmed == "Failed to encode background image" ->
                    "Не удалось сохранить фоновое изображение"

                // AppRepository backup / profile / subscription errors
                trimmed == "Backup file exceeds 20 MiB limit" ->
                    "Файл резервной копии превышает лимит 20 МБ"
                trimmed.contains("exceeds 100 MiB size limit") ->
                    "Размер резервной копии превышает лимит 100 МБ"
                trimmed == "Backup encryption password must not be empty" ->
                    "Пароль шифрования резервной копии не может быть пустым"
                trimmed == "Encrypted backup requires a password" ->
                    "Эта резервная копия зашифрована. Введите пароль перед восстановлением."
                trimmed == "Incorrect backup password or corrupted encrypted backup" ->
                    "Неверный пароль резервной копии или файл повреждён."
                trimmed == "Invalid encrypted Qzyrium backup format" ||
                    trimmed.startsWith("Invalid encrypted Qzyrium backup format") ->
                    "Некорректный формат зашифрованной резервной копии Qzyrium"
                trimmed == "Unsupported encrypted backup format or version" ->
                    "Неподдерживаемый формат или версия зашифрованной резервной копии"
                trimmed == "Unsupported encrypted backup cipher or KDF" ->
                    "Неподдерживаемый алгоритм шифрования или KDF в резервной копии"
                trimmed.startsWith("Invalid PBKDF2 iteration count") ->
                    "Некорректное число итераций PBKDF2 в зашифрованной резервной копии"
                trimmed.startsWith("Invalid salt length") ||
                    trimmed.startsWith("Invalid base64 salt") ->
                    "Некорректная длина соли в зашифрованной резервной копии"
                trimmed.startsWith("Invalid nonce length") ||
                    trimmed.startsWith("Invalid base64 nonce") ->
                    "Некорректная длина nonce в зашифрованной резервной копии"
                trimmed.startsWith("Invalid base64 ciphertext") ->
                    "Повреждённые зашифрованные данные в резервной копии"
                trimmed.startsWith("Decrypted backup is not valid UTF-8") ->
                    "Расшифрованная резервная копия содержит некорректные данные UTF-8"
                trimmed == "Failed to encrypt backup payload" ->
                    "Не удалось зашифровать резервную копию"
                trimmed == "Invalid Qzyrium backup format" ->
                    "Некорректный формат резервной копии Qzyrium"
                trimmed == "No active profile configured" || trimmed == "No active profile selected" ->
                    "Активный профиль не выбран"
                trimmed == "Only https:// subscription URLs are supported" ||
                    trimmed == "Subscription URL must start with https://" ||
                    trimmed == "Subscription URL must use https://" ->
                    "Поддерживаются только ссылки подписки https://"
                trimmed.startsWith("Subscription blocked by security policy:") -> {
                    val reason = localizeCoreError(trimmed.substringAfter(':').trim(), true)
                    "Подписка заблокирована политикой безопасности: $reason"
                }
                trimmed == "Subscription blocked by security policy" ->
                    "Подписка заблокирована политикой безопасности"
                trimmed == "Invalid subscription URL" ->
                    "Некорректный URL подписки"
                trimmed == "Subscription URL must not contain embedded credentials" ->
                    "URL подписки не должен содержать логин или пароль"
                trimmed.startsWith("Blocked subscription host:") ->
                    "Хост подписки заблокирован политикой безопасности: ${trimmed.substringAfter(':').trim()}"
                trimmed == "Blocked HTTPS to HTTP redirect downgrade" ->
                    "Заблокирован небезопасный редирект с HTTPS на HTTP"
                trimmed == "Subscription exceeds 15 MiB limit" ->
                    "Размер подписки превышает лимит 15 МБ"
                trimmed == "Converted profile is empty" ->
                    "Преобразованный профиль пуст"
                trimmed == "Configuration content is empty" ->
                    "Содержимое конфигурации пусто"
                trimmed == "YAML content cannot be empty" ->
                    "YAML-содержимое не может быть пустым"
                trimmed.startsWith("HTTP ") && trimmed.endsWith(" while downloading subscription") -> {
                    val code = trimmed.removePrefix("HTTP ").removeSuffix(" while downloading subscription").trim()
                    "Ошибка HTTP $code при загрузке подписки"
                }
                trimmed == "Failed reading subscription body" ->
                    "Не удалось прочитать ответ подписки"

                // QzyriumVpnService / Core lifecycle / Config build errors
                trimmed == "Failed to establish Android TUN interface" ->
                    "Не удалось создать интерфейс Android TUN"
                trimmed.startsWith("TUN bridge (libhev-socks5-tunnel.so) failed to start") ->
                    "Не удалось запустить TUN-мост (libhev-socks5-tunnel.so). Переключитесь в режим Прокси в Настройках или переустановите приложение."
                trimmed.startsWith("Failed to enter foreground service state") ->
                    "Не удалось запустить фоновый сервис VPN"
                trimmed.startsWith("VPN core exited unexpectedly (code ") ||
                    trimmed.startsWith("Mihomo core exited unexpectedly (code ") -> {
                    val code = trimmed.substringAfter("(code ").substringBefore(")").trim()
                    "Ядро VPN неожиданно завершило работу (код $code)"
                }
                trimmed.startsWith("VPN core exited during startup") ||
                    trimmed.startsWith("Mihomo core exited during startup") ->
                    "Ядро VPN завершило работу при запуске. Подробности смотрите в Логах."
                trimmed == "Core failed to start" ->
                    "Не удалось запустить ядро VPN"
                trimmed.startsWith("VPN core executable (libmihomo.so) not found") ||
                    trimmed.startsWith("Mihomo executable (libmihomo.so) not found") ->
                    "Исполняемый файл ядра VPN (libmihomo.so) не найден или недоступен для запуска"
                trimmed.startsWith("Failed to build VPN configuration from profile YAML") ||
                    trimmed.startsWith("Failed to build Mihomo configuration from profile YAML") ->
                    "Не удалось собрать конфигурацию VPN из YAML профиля. Проверьте синтаксис профиля и пользовательские правила."
                trimmed == "Flow/JSON root YAML mappings are not supported in fallback config builder" ->
                    "Корневые JSON/flow-объекты YAML не поддерживаются в резервном сборщике конфигурации"
                trimmed == "Session controller secret is empty" ->
                    "Секрет контроллера сессии пуст"
                trimmed == "Native core library not loaded" ->
                    "Нативная библиотека ядра не загружена"
                trimmed == "Empty update check response" ->
                    "Пустой ответ при проверке обновлений"
                trimmed == "Update check failed" ->
                    "Не удалось проверить обновления"

                // ViewModelUpdaterExt errors
                trimmed == "SHA-256 mismatch" ->
                    "Контрольная сумма SHA-256 не совпадает"
                trimmed == "Missing or invalid SHA-256 checksum" ->
                    "Отсутствует или некорректна контрольная сумма SHA-256"
                trimmed == "APK exceeds 250 MiB size limit" ->
                    "Размер APK превышает лимит 250 МБ"
                trimmed == "Untrusted installer download host" ->
                    "Недоверенный источник загрузки установщика"
                trimmed.startsWith("Blocked update redirect to untrusted host:") ->
                    "Заблокирован редирект обновления на недоверенный хост: ${trimmed.substringAfter(':').trim()}"
                trimmed == "Empty installer body" ->
                    "Пустой файл установщика"

                // GeoDatabaseUpdater / SafeImageLoader / FileIoUtils errors
                trimmed == "Only https:// URLs are allowed" || trimmed == "Only https scheme is allowed" ->
                    "Разрешены только URL со схемой https://"
                trimmed == "Malformed URL" ->
                    "Некорректный URL"
                trimmed == "URL must not contain embedded credentials" ->
                    "URL не должен содержать логин или пароль"
                trimmed.startsWith("Blocked host:") ->
                    "Хост заблокирован политикой безопасности: ${trimmed.substringAfter(':').trim()}"
                trimmed.startsWith("Blocked resolved address for ") ->
                    "IP-адрес хоста ${trimmed.removePrefix("Blocked resolved address for ").trim()} заблокирован политикой безопасности"
                trimmed == "Blocked by DNS SSRF policy" ->
                    "Заблокировано политикой защиты DNS (SSRF)"
                trimmed == "DNS lookup failed" ->
                    "Ошибка разрешения DNS"
                trimmed.startsWith("Empty DNS response for ") ->
                    "Пустой ответ DNS для ${trimmed.removePrefix("Empty DNS response for ").trim()}"
                trimmed == "Too many redirects" ->
                    "Слишком много перенаправлений"
                trimmed == "Missing redirect location" || trimmed == "Missing redirect target" ->
                    "Отсутствует адрес перенаправления"
                trimmed == "Invalid redirect URL" ->
                    "Некорректный URL перенаправления"
                trimmed == "Empty response body" ->
                    "Пустое тело ответа"
                trimmed == "Response exceeds size limit" ||
                    (trimmed.startsWith("Response exceeds ") && (trimmed.endsWith(" byte limit") || trimmed.endsWith(" MiB limit"))) ->
                    "Размер ответа превышает допустимый лимит"
                trimmed.startsWith("Downloaded geodata file is too small") ||
                    trimmed.startsWith("Downloaded file is unexpectedly small") ->
                    "Загруженный файл геоданных слишком мал или повреждён"
                trimmed.startsWith("Downloaded file exceeds ") && trimmed.endsWith(" MiB limit") ->
                    "Загруженный файл превышает допустимый лимит размера"
                trimmed == "Blocked or invalid base URL" ->
                    "Базовый URL заблокирован или некорректен"
                trimmed == "Mirror must use https://" ->
                    "Зеркало должно использовать https://"
                trimmed == "Blocked or invalid mirror URL" || trimmed == "Blocked mirror URL" ->
                    "URL зеркала заблокирован или некорректен"
                trimmed == "Blocked or invalid mirrored URL" ->
                    "Итоговый URL зеркала заблокирован или некорректен"
                trimmed == "Network error" ->
                    "Сетевая ошибка"
                trimmed.startsWith("Failed to create temporary file for ") ->
                    "Не удалось создать временный файл для ${trimmed.removePrefix("Failed to create temporary file for ").trim()}"
                trimmed.startsWith("Failed to save ") ->
                    "Не удалось сохранить ${trimmed.removePrefix("Failed to save ").trim()}"
                trimmed.startsWith("Failed to atomically replace ") ->
                    "Не удалось сохранить файл ${trimmed.removePrefix("Failed to atomically replace ").trim()}"
                trimmed.matches(Regex("^HTTP \\d{3}$")) ->
                    "Ошибка $trimmed"
                else -> raw
            }
        }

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
            connections: List<ConnectionEntry>,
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
                val connectionsJson = json.encodeToString(connections)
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

        internal fun buildFallbackConfig(
            profileYaml: String,
            mixedPort: Int,
            controllerPort: Int,
            logLevel: String = "info",
        ): String {
            val normalizedYaml = profileYaml.trimStart('\uFEFF')
            val firstContentLine = normalizedYaml.lineSequence()
                .map { it.trimStart('\uFEFF').trim() }
                .firstOrNull { it.isNotEmpty() && !it.startsWith("#") && it != "---" }
            if (firstContentLine != null && firstContentLine.startsWith("{")) {
                throw IllegalArgumentException("Flow/JSON root YAML mappings are not supported in fallback config builder")
            }
            // Strip conflicting and security-sensitive top-level keys (including their indented child blocks)
            // from the source YAML so our port/controller/secret/TUN settings always take precedence.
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
            val cleanedBody = cleanedLines.joinToString("\n")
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
                appendLine("tun:")
                appendLine("  enable: false")
                appendLine()
                append(cleanedBody)
            }
        }
    }
}

@Serializable
data class AppUpdateCheckDto(
    val ok: Boolean = false,
    val currentVersion: String = "",
    val latestVersion: String = "",
    val updateAvailable: Boolean = false,
    val releaseUrl: String? = null,
    val installerUrl: String? = null,
    val installerSha256: String? = null,
    val notes: String = "",
    val error: String? = null,
)

@Serializable
data class ParsedLogPart(
    val text: String = "",
    val kind: String? = null,
)

@Serializable
data class ParsedMihomoLog(
    val level: String? = null,
    val message: String = "",
    val parts: List<ParsedLogPart> = emptyList(),
)

@Serializable
data class SubscriptionMetadataDto(
    val title: String? = null,
    val commentTitle: String? = null,
    val upload: Long? = null,
    val download: Long? = null,
    val total: Long? = null,
    val expire: Long? = null,
    val updateInterval: Int? = null,
    val profileLogo: String? = null,
    val profileBackground: String? = null,
    val announce: String? = null,
    val supportUrl: String? = null,
    val displayMode: String? = null,
    val protocolsHidden: Boolean? = null,
    val deviceStatus: String? = null,
)

@Serializable
data class ServiceCheckContentMatcherDto(
    val source: String = "text",
    val path: String? = null,
    val available: String = "",
    val blocked: String? = null,
)

@Serializable
data class ServiceCheckTargetDto(
    val id: String,
    val name: String,
    val url: String,
    val expected: String = "200-399",
    val kind: String? = null,
    val preset: String? = null,
    val content: ServiceCheckContentMatcherDto? = null,
)

@Serializable
data class ServiceCheckPresetsDto(
    val geocheck: List<ServiceCheckTargetDto> = emptyList(),
    val default: List<ServiceCheckTargetDto> = emptyList(),
)

@Serializable
data class ClassifiedServiceCheckDto(
    val ok: Boolean? = null,
    val error: String? = null,
    val status: String = "",
    val details: String? = null,
    val region: String? = null,
    val needsNetflixOriginalsProbe: Boolean = false,
)

@Serializable
private data class VisualRulesResultDto(
    val ok: Boolean = false,
    val rules: List<VisualRuleItem>? = null,
    val error: String? = null,
)

@Serializable
private data class CustomRulesResultDto(
    val ok: Boolean = false,
    val rules: List<CustomRuleItem>? = null,
    val error: String? = null,
)

@Serializable
private data class RuleValidationDto(
    val valid: Boolean = false,
    val error: String? = null,
)

@Serializable
private data class ConfigBuildResultDto(
    val ok: Boolean = false,
    val yaml: String? = null,
    val error: String? = null,
)

@Serializable
private data class ThemeValidationResultDto(
    val ok: Boolean = false,
    val theme: CustomThemePack? = null,
    val error: String? = null,
)
