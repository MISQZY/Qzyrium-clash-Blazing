package com.qzyrium.vpn.data

import androidx.compose.runtime.Immutable
import com.qzyrium.vpn.core.AppConstants
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import java.util.Locale

@Serializable
enum class RoutingMode(val wireValue: String) {
    RULE("rule"),
    GLOBAL("global"),
    DIRECT("direct");

    companion object {
        fun fromWire(value: String?): RoutingMode = when (value?.lowercase()) {
            "global" -> GLOBAL
            "direct" -> DIRECT
            else -> RULE
        }
    }
}

@Serializable
enum class SplitTunnelMode {
    DISABLED,
    BYPASS_SELECTED,
    PROXY_ONLY_SELECTED,
}

@Serializable
enum class TunEngine {
    HEV,
    MIHOMO_DIRECT,
}

@Serializable
enum class TunStack(val wireValue: String) {
    GVISOR("gvisor"),
    MIXED("mixed"),
    SYSTEM("system"),
}

@Serializable
enum class ThemePreference {
    DARK,
    LIGHT,
    SYSTEM,
}

/**
 * Custom theme pack compatible 1-to-1 with Desktop `crates/qzyrium-core/src/themes.rs` JSON format.
 */
@Immutable
@Serializable
data class CustomThemePack(
    val id: String,
    val name: String,
    val mode: String = "dark", // "dark" | "light"
    val colors: Map<String, String> = emptyMap(),
    val builtIn: Boolean = false,
)

@Immutable
@Serializable
data class SubscriptionUsage(
    val upload: Long = 0L,
    val download: Long = 0L,
    val total: Long = 0L,
    val expire: Long? = null,
) {
    val used: Long get() = (upload + download).coerceAtLeast(0L)
    val ratio: Float get() = if (total > 0L) (used.toDouble() / total.toDouble()).toFloat().coerceIn(0f, 1f) else 0f
}

@Immutable
@Serializable
data class CustomRuleItem(
    val id: String,
    @SerialName("type") val type: String,
    val payload: String = "",
    val proxy: String = "DIRECT",
    val position: String = "top", // "top" | "bottom"
    val offset: Int? = null,
    val sourceRule: String? = null,
    val sourceOccurrence: Int? = null,
    val replacementRule: String? = null,
    val isDeleted: Boolean = false,
    val enabled: Boolean = true,
    val additionalParams: List<String> = emptyList(),
    val validationError: String? = null,
) {
    val displayRule: String
        get() {
            val base = if (type.equals("MATCH", ignoreCase = true) || payload.isBlank()) {
                "$type,$proxy"
            } else {
                "$type,$payload,$proxy"
            }
            val extra = additionalParams.filter { it.isNotBlank() }
            return if (extra.isEmpty()) base else "$base,${extra.joinToString(",")}"
        }
}

@Immutable
@Serializable
data class VisualRuleItem(
    val id: String = "",
    val ruleType: String = "",
    val payload: String = "",
    val proxy: String = "DIRECT",
    val additionalParams: List<String> = emptyList(),
    val position: String? = "top",
    val isCustom: Boolean = false,
    val isDeleted: Boolean = false,
    val offset: Int? = null,
    val sourceRule: String? = null,
    val sourceOccurrence: Int? = null,
    val isMoved: Boolean = false,
    val enabled: Boolean = true,
    val validationError: String? = null,
)

@Immutable
@Serializable
data class ProfileItem(
    val id: String,
    val name: String,
    val url: String? = null,
    val updatedAt: Long = System.currentTimeMillis(),
    val usage: SubscriptionUsage? = null,
    val customRules: List<CustomRuleItem> = emptyList(),
    val sendHwid: Boolean = false,
    val announcement: String? = null,
    val logo: String? = null,
    val background: String? = null,
    val updateIntervalHours: Int? = null,
    val supportUrl: String? = null,
    val deviceStatus: String? = null,
    val protocolsHidden: Boolean = false,
    val displayMode: String? = null,
)

val VALID_LOG_LEVELS: Set<String> = setOf("silent", "error", "warning", "info", "debug")
const val DEFAULT_LOG_LEVEL: String = "warning"

fun sanitizeLogLevel(raw: String?): String =
    raw?.trim()?.lowercase(Locale.US)?.takeIf { it in VALID_LOG_LEVELS } ?: DEFAULT_LOG_LEVEL

@Immutable
@Serializable
data class AppSettings(
    val language: String = "ru", // "ru" | "en"
    val theme: ThemePreference = ThemePreference.DARK,
    val activeThemeId: String = "dark", // "dark" | "light" | "system" | custom pack id
    val seasonalThemes: Boolean = true,
    val dismissedSeasonalGreetings: List<String> = emptyList(),
    val tourCompleted: Boolean = false,
    val useDynamicTheme: Boolean = true,
    val mode: RoutingMode = RoutingMode.RULE,
    val mixedPort: Int = AppConstants.DEFAULT_MIXED_PORT,
    val controllerPort: Int = AppConstants.DEFAULT_CONTROLLER_PORT,
    val allowLan: Boolean = false,
    val ipv6: Boolean = false,
    val logLevel: String = DEFAULT_LOG_LEVEL, // "silent" | "error" | "warning" | "info" | "debug"
    val enableTun: Boolean = true,
    val autoConnectOnBoot: Boolean = false,
    val autoUpdateProfiles: Boolean = true,
    val userAgent: String = AppConstants.DEFAULT_SUBSCRIPTION_USER_AGENT,
    val delayTestUrl: String = AppConstants.DEFAULT_DELAY_TEST_URL,
    val delayTestTimeoutMs: Int = 5000,
    val geoDownloadMirror: String = "",
    val splitTunnelMode: SplitTunnelMode = SplitTunnelMode.DISABLED,
    val splitTunnelPackages: Set<String> = emptySet(),
    val tvOverscanPadding: Boolean = true,
    val dnsOverrideEnabled: Boolean = false,
    val dnsFakeIp: Boolean = true,
    val snifferOverrideEnabled: Boolean = false,
    val snifferEnabled: Boolean = true,
    val dashboardSheetCollapsed: Boolean = false,
    val selectedGroupProxies: Map<String, String> = emptyMap(),
    val appIcon: String = "default",
    val customBackgroundPath: String? = null,
    val backgroundEnabled: Boolean = true,
    val backgroundBlur: Int = 0,
    val globeTwinkle: Boolean = true,
    val uriImportAutoGroup: Boolean = false,
    val autoTestIntervalSec: Int = 600,
    val autoTestMaxNodes: Int = 0,
    val tunEngine: TunEngine = TunEngine.MIHOMO_DIRECT,
    val tunStack: TunStack = TunStack.GVISOR,
)

@Immutable
@Serializable
data class ProxyGroup(
    val name: String,
    val type: String = "Selector",
    val now: String = "",
    val fixed: String? = null,
    val all: List<String> = emptyList(),
    val icon: String? = null,
    val hidden: Boolean = false,
    val testUrl: String? = null,
    val expectedStatus: String? = null,
) {
    val isSelector: Boolean
        get() = type.equals("Selector", ignoreCase = true) || type.equals("select", ignoreCase = true)

    val isManualOverrideType: Boolean
        get() = type.equals("Fallback", ignoreCase = true) ||
            type.equals("URLTest", ignoreCase = true) ||
            type.equals("url-test", ignoreCase = true)

    val isManuallySelectable: Boolean
        get() = isSelector || isManualOverrideType

    fun priorityTier(): Int = when {
        name.equals("GLOBAL", ignoreCase = true) -> 3
        isSelector -> 0
        type.equals("Fallback", ignoreCase = true) -> 1
        else -> 2
    }
}

fun List<ProxyGroup>.visibleGroups(mode: RoutingMode = RoutingMode.RULE): List<ProxyGroup> {
    val filtered = filter { g ->
        !g.hidden &&
            !g.name.equals("DIRECT", ignoreCase = true) &&
            !g.name.equals("REJECT", ignoreCase = true) &&
            (mode == RoutingMode.GLOBAL || !g.name.equals("GLOBAL", ignoreCase = true))
    }
    if (mode != RoutingMode.GLOBAL) return filtered
    val globalIdx = filtered.indexOfFirst { it.name.equals("GLOBAL", ignoreCase = true) }
    if (globalIdx <= 0) return filtered
    return buildList(filtered.size) {
        add(filtered[globalIdx])
        filtered.forEachIndexed { idx, g -> if (idx != globalIdx) add(g) }
    }
}

fun List<ProxyGroup>.primaryProxyGroup(mode: RoutingMode = RoutingMode.RULE): ProxyGroup? {
    if (mode == RoutingMode.GLOBAL) {
        firstOrNull { it.name.equals("GLOBAL", ignoreCase = true) }?.let { return it }
    }
    val visible = visibleGroups(RoutingMode.RULE)
    return visible.minByOrNull { it.priorityTier() }
        ?: firstOrNull { !it.hidden }
        ?: firstOrNull()
}

fun List<ProxyGroup>.primaryProxyTarget(mode: RoutingMode = RoutingMode.RULE): String =
    primaryProxyGroup(mode)?.name ?: "PROXY"

@Immutable
@Serializable
data class ProxyNodeInfo(
    val name: String,
    val type: String = "",
    val udp: Boolean = false,
    val delay: Int? = null,
    val icon: String? = null,
)

@Immutable
@Serializable
data class ProxyProviderInfo(
    val name: String,
    val vehicleType: String = "HTTP",
    val proxyCount: Int = 0,
    val updatedAt: String = "",
)

@Immutable
@Serializable
data class RuleProviderInfo(
    val name: String,
    val vehicleType: String = "HTTP",
    val behavior: String = "",
    val ruleCount: Int = 0,
    val updatedAt: String = "",
)

@Immutable
@Serializable
data class TrafficSample(
    @SerialName("up") val up: Long = 0L,
    @SerialName("down") val down: Long = 0L,
)

@Immutable
@Serializable
data class RuleEntry(
    val type: String = "",
    val payload: String = "",
    val proxy: String = "",
)

@Immutable
@Serializable
data class ConnectionEntry(
    val id: String = "",
    val host: String = "",
    val destinationIp: String = "",
    val destinationPort: String = "",
    val sourceIp: String = "",
    val sourcePort: String = "",
    val network: String = "tcp",
    val connType: String = "",
    val process: String = "",
    val rule: String = "",
    val ruleName: String = "",
    val rulePayload: String = "",
    val startTime: String = "",
    val chains: List<String> = emptyList(),
    val download: Long = 0L,
    val upload: Long = 0L,
)

@Immutable
data class ExitIpInfo(
    val ip: String,
    val country: String,
    val countryCode: String,
    val city: String = "",
    val isp: String = "",
    val asn: String = "",
    val ipType: String = "",
)

@Immutable
data class ServiceCheckResultItem(
    val id: String,
    val name: String,
    val available: Boolean,
    val statusKind: String = if (available) "available" else "blocked", // "available" | "restricted" | "challenged" | "blocked" | "rejected" | "unreachable" | "unknown"
    val statusText: String,
    val region: String = "",
    val latencyMs: Long,
)

/**
 * Converts a 2-letter ISO-3166-1 alpha-2 country code (e.g. "DE", "US") into its
 * Unicode Regional Indicator flag emoji ("🇩🇪", "🇺🇸"), or empty string if invalid.
 */
fun countryCodeToFlag(code: String?): String {
    val clean = code?.trim()?.uppercase(Locale.US) ?: return ""
    if (clean.length != 2 || clean[0] !in 'A'..'Z' || clean[1] !in 'A'..'Z') return ""
    val first = 0x1F1E6 + (clean[0] - 'A')
    val second = 0x1F1E6 + (clean[1] - 'A')
    return String(Character.toChars(first)) + String(Character.toChars(second))
}

@Immutable
@Serializable
data class LogEntry(
    val id: Long,
    val level: String,
    val payload: String,
    val source: String, // "mihomo" | "app"
    val time: String,
)

@Immutable
data class InstalledAppItem(
    val packageName: String,
    val label: String,
    val isSystem: Boolean,
)

@Immutable
@Serializable
data class GlobePoint(
    val lat: Float = 0f,
    val lon: Float = 0f,
    val label: String = "",
    val countryCode: String? = null,
    val city: String? = null,
)

@Immutable
@Serializable
data class GlobeRoute(
    val id: String = "",
    val name: String = "",
    val colorIndex: Int = 0,
    val from: GlobePoint = GlobePoint(),
    val to: GlobePoint = GlobePoint(),
    val hops: List<GlobePoint> = emptyList(),
    val delay: Int? = null,
    val activeConnections: Int = 0,
    val isChainSegment: Boolean = false,
)

@Immutable
@Serializable
data class GlobeLocations(
    val origin: GlobePoint? = null,
    val routes: List<GlobeRoute> = emptyList(),
    val pendingNodes: List<String> = emptyList(),
    val statusNote: String? = null,
)

enum class VpnConnectionState {
    DISCONNECTED,
    CONNECTING,
    CONNECTED,
    ERROR,
}

val VpnConnectionState.isActive: Boolean
    get() = this == VpnConnectionState.CONNECTED || this == VpnConnectionState.CONNECTING

fun String.isHttpUrl(): Boolean =
    startsWith("http://", ignoreCase = true) || startsWith("https://", ignoreCase = true)

@Immutable
data class VpnTrafficSnapshot(
    val up: Long = 0L,
    val down: Long = 0L,
    val sessionDownload: Long = 0L,
    val sessionUpload: Long = 0L,
)

@Immutable
data class VpnDiagnosticsSnapshot(
    val coreStarts: Long = 0L,
    val readinessProbes: Long = 0L,
    val reloads: Long = 0L,
    val trafficMonitorActiveMs: Long = 0L,
    val activeTunEngine: String = "",
)

@Immutable
data class VpnServiceSnapshot(
    val state: VpnConnectionState = VpnConnectionState.DISCONNECTED,
    val activeProfileName: String = "",
    val mode: RoutingMode = RoutingMode.RULE,
    val connectedSinceMs: Long? = null,
    val errorMessage: String? = null,
    val diagnostics: VpnDiagnosticsSnapshot = VpnDiagnosticsSnapshot(),
)

enum class NavDestination {
    DASHBOARD,
    PROXIES,
    PROFILES,
    CONNECTIONS,
    RULES,
    LOGS,
    SETTINGS,
}

private val BYTE_UNITS = arrayOf("B", "KB", "MB", "GB", "TB")
private val BYTE_UNITS_RU = arrayOf("Б", "КБ", "МБ", "ГБ", "ТБ")

fun formatBytes(bytes: Long, isRu: Boolean = false): String {
    val units = if (isRu) BYTE_UNITS_RU else BYTE_UNITS
    if (bytes <= 0L) return "0 ${units[0]}"
    var value = bytes.toDouble()
    var idx = 0
    while (value >= 1024.0 && idx < units.lastIndex) {
        value /= 1024.0
        idx++
    }
    return if (idx == 0) "${value.toLong()} ${units[0]}" else String.format(Locale.US, "%.2f %s", value, units[idx])
}

fun formatIsoTimestamp(raw: String): String {
    val trimmed = raw.trim()
    if (trimmed.isEmpty() || trimmed.startsWith("0001-01-01")) return ""
    return trimmed.substringBefore('.').substringBefore('Z').replace('T', ' ')
}

fun formatSpeed(bytesPerSec: Long, isRu: Boolean = false): String =
    "${formatBytes(bytesPerSec, isRu = isRu)}${if (isRu) "/с" else "/s"}"

fun formatDuration(elapsedMs: Long): String {
    val totalSecs = (elapsedMs / 1000L).coerceAtLeast(0L)
    val h = totalSecs / 3600L
    val m = (totalSecs % 3600L) / 60L
    val s = totalSecs % 60L
    return String.format(Locale.US, "%02d:%02d:%02d", h, m, s)
}
