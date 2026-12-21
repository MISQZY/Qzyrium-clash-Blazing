package com.qzyrium.vpn

import com.qzyrium.vpn.data.CustomRuleItem
import com.qzyrium.vpn.data.CustomThemePack
import com.qzyrium.vpn.data.GlobePoint
import com.qzyrium.vpn.data.VisualRuleItem
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonObject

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
internal data class VisualRulesResultDto(
    val ok: Boolean = false,
    val rules: List<VisualRuleItem>? = null,
    val error: String? = null,
)

@Serializable
internal data class CustomRulesResultDto(
    val ok: Boolean = false,
    val rules: List<CustomRuleItem>? = null,
    val error: String? = null,
)

@Serializable
internal data class RuleValidationDto(
    val valid: Boolean = false,
    val error: String? = null,
)

@Serializable
internal data class ConfigBuildResultDto(
    val ok: Boolean = false,
    val yaml: String? = null,
    val error: String? = null,
)

@Serializable
internal data class ThemeValidationResultDto(
    val ok: Boolean = false,
    val theme: CustomThemePack? = null,
    val error: String? = null,
)

@Serializable
internal data class GlobeConnectionChainDto(
    val chains: List<String>,
)

@Serializable
data class GeoDownloadResultDto(
    val ok: Boolean = false,
    val bytes: Long = 0L,
    val usedMirror: Boolean = false,
    val usedProxy: Boolean = false,
    val blocked: Boolean = false,
    val error: String? = null,
)

@Serializable
data class ProxyIpInfoDto(
    val ip: String = "",
    val country: String? = null,
    val countryCode: String? = null,
    val city: String? = null,
    val region: String? = null,
    val asn: String? = null,
    val isp: String? = null,
    val org: String? = null,
    val ipType: String? = null,
)

@Serializable
data class ServiceCheckResultDto(
    val id: String = "",
    val name: String = "",
    val status: String = "unreachable",
    val delay: Long? = null,
    val region: String? = null,
    val httpStatus: Int? = null,
    val details: String? = null,
)

@Serializable
data class ServiceChecksRunDto(
    val ok: Boolean = false,
    val ipInfo: ProxyIpInfoDto? = null,
    val results: List<ServiceCheckResultDto> = emptyList(),
    val error: String? = null,
)

@Serializable
data class ResolvedPaletteArgbDto(
    val id: String = "dark",
    val name: String = "Dark",
    val mode: String = "dark",
    val radius: Float = 8f,
    val globeRoutes: List<Long> = emptyList(),
    val background: Long = 0L,
    val foreground: Long = 0L,
    val card: Long = 0L,
    val cardForeground: Long = 0L,
    val popover: Long = 0L,
    val popoverForeground: Long = 0L,
    val primary: Long = 0L,
    val primaryForeground: Long = 0L,
    val glow: Long = 0L,
    val glowBg: Long = 0L,
    val glowSecondary: Long = 0L,
    val secondary: Long = 0L,
    val secondaryForeground: Long = 0L,
    val muted: Long = 0L,
    val mutedForeground: Long = 0L,
    val accent: Long = 0L,
    val accentForeground: Long = 0L,
    val destructive: Long = 0L,
    val destructiveForeground: Long = 0L,
    val success: Long = 0L,
    val successForeground: Long = 0L,
    val warning: Long = 0L,
    val warningForeground: Long = 0L,
    val info: Long = 0L,
    val infoForeground: Long = 0L,
    val border: Long = 0L,
    val input: Long = 0L,
    val ring: Long = 0L,
    val sidebar: Long = 0L,
    val sidebarForeground: Long = 0L,
    val sidebarPrimary: Long = 0L,
    val sidebarPrimaryForeground: Long = 0L,
    val sidebarAccent: Long = 0L,
    val sidebarAccentForeground: Long = 0L,
    val sidebarBorder: Long = 0L,
    val globeActive: Long = 0L,
    val globeInactive: Long = 0L,
    val globeSurface: Long = 0L,
    val logDebug: Long = 0L,
    val logInfo: Long = 0L,
    val logWarning: Long = 0L,
    val logError: Long = 0L,
    val logArrow: Long = 0L,
    val logDestination: Long = 0L,
    val logRule: Long = 0L,
    val logSource: Long = 0L,
    val logProxy: Long = 0L,
    val logNode: Long = 0L,
    val mascotFurTop: Long = 0L,
    val mascotFurBottom: Long = 0L,
    val mascotPaws: Long = 0L,
    val mascotTag: Long = 0L,
    val mascotInk: Long = 0L,
    val mascotEdge: Long = 0L,
    val mascotVisor: Long = 0L,
    val mascotEyeWhite: Long = 0L,
    val mascotGlitch: Long = 0L,
)

@Serializable
data class ThemePaletteResultDto(
    val ok: Boolean = false,
    val palette: ResolvedPaletteArgbDto? = null,
    val error: String? = null,
)

@Serializable
data class DirectOriginResultDto(
    val ok: Boolean = false,
    val origin: GlobePoint? = null,
    val error: String? = null,
)

@Serializable
data class SubscriptionFetchResultDto(
    val ok: Boolean = false,
    val yaml: String? = null,
    val metadata: SubscriptionMetadataDto? = null,
    val securityPolicy: Boolean = false,
    val error: String? = null,
)

@Serializable
data class PathResultDto(
    val ok: Boolean = false,
    val path: String? = null,
    val error: String? = null,
)

@Serializable
data class SettingsSanitizeResultDto(
    val ok: Boolean = false,
    val settings: JsonObject? = null,
    val error: String? = null,
)
