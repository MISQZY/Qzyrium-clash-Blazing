package com.qzyrium.vpn

import com.qzyrium.vpn.data.CustomRuleItem
import com.qzyrium.vpn.data.CustomThemePack
import com.qzyrium.vpn.data.VisualRuleItem
import kotlinx.serialization.Serializable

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
