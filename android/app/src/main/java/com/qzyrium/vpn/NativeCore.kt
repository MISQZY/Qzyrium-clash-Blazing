package com.qzyrium.vpn

import android.net.Uri
import android.util.Log
import com.qzyrium.vpn.core.JsonFormats
import com.qzyrium.vpn.core.NetworkClients
import com.qzyrium.vpn.data.ConnectionEntry
import com.qzyrium.vpn.data.CustomThemePack
import com.qzyrium.vpn.data.GlobeLocations
import com.qzyrium.vpn.data.GlobePoint
import com.qzyrium.vpn.data.ProxyGroup
import com.qzyrium.vpn.data.ProxyNodeInfo
import com.qzyrium.vpn.data.RoutingMode
import com.qzyrium.vpn.data.isHttpUrl
import kotlinx.serialization.Serializable
import kotlinx.serialization.encodeToString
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
        private val json get() = JsonFormats.Default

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
                            ?: "Failed to build Mihomo configuration from profile YAML."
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
                    "Failed to build Mihomo configuration from profile YAML. Check profile syntax and custom rules.",
                    cause,
                )
            }
            return buildFallbackConfig(profileYaml, mixedPort, controllerPort)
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
            return runCatching {
                json.decodeFromString<ClassifiedServiceCheckDto>(raw)
            }.getOrNull()?.takeIf { it.status.isNotBlank() }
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
                if (!url.isHttpUrl()) return null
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
    val status: String = "",
    val details: String? = null,
    val region: String? = null,
    val needsNetflixOriginalsProbe: Boolean = false,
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
