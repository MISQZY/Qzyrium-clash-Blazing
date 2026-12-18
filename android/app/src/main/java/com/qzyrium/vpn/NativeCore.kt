package com.qzyrium.vpn

import android.net.Uri
import android.util.Log
import com.qzyrium.vpn.core.NetworkClients
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonPrimitive

/**
 * JNI bridge to `crates/qzyrium-mobile` (`libqzyrium_mobile.so`).
 * All native symbols map 1-to-1 to `Java_com_qzyrium_vpn_NativeCore_*`.
 */
class NativeCore {
    companion object {
        private const val TAG = "NativeCore"
        private val json = Json { ignoreUnknownKeys = true }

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
        external fun buildConfig(profileYaml: String, mixedPort: Int, controllerPort: Int): String?

        @JvmStatic
        external fun buildConfigWithSettings(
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
        external fun validateRule(ruleType: String, payload: String): String?

        @JvmStatic
        external fun resolveEffectiveRules(
            baseRulesJson: String,
            customRulesJson: String,
        ): String?

        @JvmStatic
        external fun coreVersion(): String?

        @JvmStatic
        external fun parseMihomoLogLine(line: String): String?

        @JvmStatic
        external fun checkAppUpdate(target: String, currentVersion: String): String?

        fun safeConvertSubscription(raw: String): String {
            if (isLoaded) {
                runCatching { convertSubscription(raw) }
                    .getOrNull()
                    ?.takeIf { it.isNotBlank() }
                    ?.let { return it }
            }
            return raw
        }

        fun safeBuildConfig(
            profileYaml: String,
            mixedPort: Int,
            controllerPort: Int,
            settingsJson: String = "",
            customRulesJson: String = "[]",
        ): String {
            if (isLoaded) {
                // Never fall back to secret-less buildConfig() (which strips secret/rules and enables root TUN).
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
                    "Failed to build Mihomo configuration from profile YAML. Check profile syntax and custom rules.",
                    cause,
                )
            }
            return buildFallbackConfig(profileYaml, mixedPort, controllerPort)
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
                runCatching { parseClashDeepLink(rawUri) }.getOrNull()?.let { res ->
                    runCatching {
                        val obj = json.decodeFromString<JsonObject>(res)
                        if (obj["ok"]?.jsonPrimitive?.booleanOrNull == true) {
                            val url = obj["url"]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() }
                            if (url != null) {
                                val name = obj["name"]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() }
                                return url to name
                            }
                        }
                    }
                }
            }
            return runCatching {
                val parsed = Uri.parse(rawUri)
                val url = parsed.getQueryParameter("url") ?: return null
                if (!url.startsWith("http://") && !url.startsWith("https://")) return null
                val name = parsed.getQueryParameter("name")?.takeIf { it.isNotBlank() }
                url to name
            }.getOrNull()
        }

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
                false to "Payload cannot be empty"
            } else {
                true to null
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

        private val LOGFMT_REGEX = Regex("""^(?:time="([^"]+)"\s+)?level=(\w+)\s+msg=("(?:[^"\\]|\\.)*"|.*)$""")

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
            val match = LOGFMT_REGEX.matchEntire(trimmed)
            if (match != null) {
                val lvl = when (match.groupValues[2].lowercase()) {
                    "trace", "debug" -> "debug"
                    "warn", "warning" -> "warning"
                    "fatal", "panic", "error" -> "error"
                    else -> "info"
                }
                val rawMsg = match.groupValues[3]
                val msg = if (rawMsg.startsWith("\"") && rawMsg.endsWith("\"") && rawMsg.length >= 2) {
                    runCatching { json.parseToJsonElement(rawMsg).jsonPrimitive.content }
                        .getOrElse { rawMsg.trim('"') }
                } else {
                    rawMsg
                }
                return ParsedMihomoLog(level = lvl, message = msg)
            }
            return ParsedMihomoLog(level = null, message = trimmed)
        }

        private fun shouldStripTopLevelKey(key: String): Boolean {
            return key in TOP_LEVEL_OVERRIDE_KEYS ||
                key.startsWith("external-controller") ||
                key.startsWith("external-ui")
        }

        private fun buildFallbackConfig(
            profileYaml: String,
            mixedPort: Int,
            controllerPort: Int,
        ): String {
            // Strip conflicting and security-sensitive top-level keys (including their indented child blocks)
            // from the source YAML so our port/controller/secret/TUN settings always take precedence.
            val cleanedLines = mutableListOf<String>()
            var skippingBlock = false
            for (line in profileYaml.lineSequence()) {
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
                    val key = line.substring(0, colonIdx).trim().trim('"', '\'').lowercase()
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
            return buildString {
                appendLine("mixed-port: $mixedPort")
                appendLine("allow-lan: false")
                appendLine("bind-address: 127.0.0.1")
                appendLine("mode: rule")
                appendLine("log-level: warning")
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
private data class RuleValidationDto(
    val valid: Boolean = false,
    val error: String? = null,
)
