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
            "allow-lan",
            "mode",
            "log-level",
            "external-controller",
            "secret",
            "ipv6",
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
                if (settingsJson.isNotBlank() || customRulesJson != "[]") {
                    runCatching { buildConfigWithSettings(profileYaml, settingsJson, customRulesJson) }
                        .getOrNull()
                        ?.takeIf { it.isNotBlank() }
                        ?.let { return it }
                }
                runCatching { buildConfig(profileYaml, mixedPort, controllerPort) }
                    .getOrNull()
                    ?.takeIf { it.isNotBlank() }
                    ?.let { return it }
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

        private fun buildFallbackConfig(
            profileYaml: String,
            mixedPort: Int,
            controllerPort: Int,
        ): String {
            // Strip conflicting top-level keys from the source YAML so our port/controller settings take precedence.
            val cleanedBody = profileYaml.lineSequence()
                .filterNot { line ->
                    val colonIdx = line.indexOf(':')
                    if (colonIdx <= 0 || line[0].isWhitespace()) {
                        false
                    } else {
                        line.substring(0, colonIdx).trim().lowercase() in TOP_LEVEL_OVERRIDE_KEYS
                    }
                }
                .joinToString("\n")
            val secret = NetworkClients.sessionControllerSecret
            return buildString {
                appendLine("mixed-port: $mixedPort")
                appendLine("allow-lan: false")
                appendLine("mode: rule")
                appendLine("log-level: info")
                appendLine("external-controller: 127.0.0.1:$controllerPort")
                appendLine("secret: \"$secret\"")
                appendLine("ipv6: false")
                appendLine()
                append(cleanedBody)
            }
        }
    }
}

@Serializable
private data class RuleValidationDto(
    val valid: Boolean = false,
    val error: String? = null,
)
