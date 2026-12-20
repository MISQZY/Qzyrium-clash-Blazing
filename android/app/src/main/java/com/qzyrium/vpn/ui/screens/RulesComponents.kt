package com.qzyrium.vpn.ui.screens

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.background
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Block
import androidx.compose.material.icons.rounded.DeleteOutline
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material.icons.rounded.ErrorOutline
import androidx.compose.material.icons.rounded.Lan
import androidx.compose.material.icons.rounded.Language
import androidx.compose.material.icons.rounded.Public
import androidx.compose.material.icons.rounded.Route
import androidx.compose.material.icons.rounded.Shield
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.qzyrium.vpn.NativeCore
import com.qzyrium.vpn.data.CustomRuleItem
import com.qzyrium.vpn.data.RuleEntry
import com.qzyrium.vpn.data.SplitTunnelMode
import com.qzyrium.vpn.data.VisualRuleItem
import com.qzyrium.vpn.data.isHttpUrl
import com.qzyrium.vpn.ui.components.DesktopSwitch
import com.qzyrium.vpn.ui.components.QzyriumEmptyState
import com.qzyrium.vpn.ui.components.QzyriumFocusableChip
import com.qzyrium.vpn.ui.components.QzyriumIconButton
import com.qzyrium.vpn.ui.components.QzyriumSearchBar
import com.qzyrium.vpn.ui.components.QzyriumSectionLabel
import com.qzyrium.vpn.ui.components.QzyriumSegmentedControl
import com.qzyrium.vpn.ui.components.tvFocusableListRow
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.QzyriumColors
import com.qzyrium.vpn.ui.theme.tr

private val LiveRulesListShape = RoundedCornerShape(14.dp)

internal fun ruleTargetColor(target: String, c: QzyriumColors): Color = when (target.uppercase()) {
    "DIRECT" -> c.success
    "REJECT", "REJECT-DROP" -> c.destructive
    else -> c.primary
}

@Composable
internal fun RuleTargetChipRow(
    targets: List<String>,
    selectedTarget: String,
    onSelect: (String) -> Unit,
    modifier: Modifier = Modifier,
    localizeBuiltins: Boolean = false,
) {
    val c = LocalQzyriumColors.current
    LazyRow(
        modifier = modifier,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        items(targets, key = { it }) { target ->
            val label = if (localizeBuiltins) {
                when (target.uppercase()) {
                    "DIRECT" -> tr("DIRECT (Напрямую)", "DIRECT")
                    "REJECT" -> tr("REJECT (Блок)", "REJECT")
                    else -> target
                }
            } else {
                target
            }
            QzyriumFocusableChip(
                label = label,
                active = selectedTarget.equals(target, ignoreCase = true),
                accentColor = ruleTargetColor(target, c),
                onClick = { onSelect(target) },
            )
        }
    }
}

internal enum class RuleActionChoice {
    VPN,
    DIRECT,
    BLOCK;

    fun resolveTarget(primaryProxyTarget: String): String = when (this) {
        VPN -> primaryProxyTarget
        DIRECT -> "DIRECT"
        BLOCK -> "REJECT"
    }
}

@Composable
internal fun RuleActionPicker(
    selected: RuleActionChoice,
    onSelect: (RuleActionChoice) -> Unit,
) {
    QzyriumSectionLabel(title = tr("ДЕЙСТВИЕ", "ACTION"))
    QzyriumSegmentedControl(
        options = listOf(
            tr("Через VPN", "Via VPN"),
            tr("Напрямую", "Direct"),
            tr("Блок", "Block"),
        ),
        selectedIndex = selected.ordinal,
        onSelect = { idx -> onSelect(RuleActionChoice.entries.getOrElse(idx) { RuleActionChoice.BLOCK }) },
        accentSelected = true,
    )
}

@Composable
internal fun SplitTunnelModeSelector(
    mode: SplitTunnelMode,
    onSelect: (SplitTunnelMode) -> Unit,
    modifier: Modifier = Modifier,
    segmented: Boolean = true,
) {
    val orderedModes = remember {
        listOf(
            SplitTunnelMode.DISABLED,
            SplitTunnelMode.BYPASS_SELECTED,
            SplitTunnelMode.PROXY_ONLY_SELECTED,
        )
    }
    if (segmented) {
        QzyriumSegmentedControl(
            options = listOf(
                tr("Все", "All"),
                tr("Исключить", "Bypass"),
                tr("Выбранные", "Selected"),
            ),
            selectedIndex = orderedModes.indexOf(mode).coerceAtLeast(0),
            onSelect = { idx -> onSelect(orderedModes.getOrElse(idx) { SplitTunnelMode.DISABLED }) },
            modifier = modifier,
        )
    } else {
        LazyRow(
            modifier = modifier,
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            item(key = "split-off", contentType = "split-chip") {
                QzyriumFocusableChip(
                    label = tr("Выкл", "Off"),
                    active = mode == SplitTunnelMode.DISABLED,
                    onClick = { onSelect(SplitTunnelMode.DISABLED) },
                )
            }
            item(key = "split-bypass", contentType = "split-chip") {
                QzyriumFocusableChip(
                    label = tr("Исключить", "Bypass"),
                    active = mode == SplitTunnelMode.BYPASS_SELECTED,
                    onClick = { onSelect(SplitTunnelMode.BYPASS_SELECTED) },
                )
            }
            item(key = "split-only", contentType = "split-chip") {
                QzyriumFocusableChip(
                    label = tr("Только выбранные", "Proxy Only"),
                    active = mode == SplitTunnelMode.PROXY_ONLY_SELECTED,
                    onClick = { onSelect(SplitTunnelMode.PROXY_ONLY_SELECTED) },
                )
            }
        }
    }
}

internal data class RoutingPresetSpec(
    val id: String,
    val titleRu: String,
    val titleEn: String,
    val descRu: String,
    val descEn: String,
    val action: RuleActionChoice,
    val icon: ImageVector,
    val buildRules: (proxyTarget: String) -> List<Triple<String, String, String>>,
)

internal val MOBILE_TV_PRESETS = listOf(
    RoutingPresetSpec(
        id = "lan_direct",
        titleRu = "Локальная сеть (LAN)",
        titleEn = "Local network (LAN)",
        descRu = "Роутер, NAS и домашние устройства",
        descEn = "Router, NAS & home LAN devices",
        action = RuleActionChoice.DIRECT,
        icon = Icons.Rounded.Lan,
        buildRules = { listOf(Triple("GEOIP", "LAN", "DIRECT")) },
    ),
    RoutingPresetSpec(
        id = "ru_direct",
        titleRu = "Российские сайты",
        titleEn = "Russian sites",
        descRu = "Банки, Госуслуги и домены .ru / .рф",
        descEn = "Banks, .ru domains & RU IPs",
        action = RuleActionChoice.DIRECT,
        icon = Icons.Rounded.Public,
        buildRules = {
            listOf(
                Triple("DOMAIN-SUFFIX", "ru", "DIRECT"),
                Triple("DOMAIN-SUFFIX", "xn--p1ai", "DIRECT"),
                Triple("GEOIP", "RU", "DIRECT"),
            )
        },
    ),
    RoutingPresetSpec(
        id = "block_ads",
        titleRu = "Блокировка рекламы",
        titleEn = "Ad & tracker block",
        descRu = "Отсекает рекламные сети и трекеры",
        descEn = "Blocks ad networks & trackers",
        action = RuleActionChoice.BLOCK,
        icon = Icons.Rounded.Block,
        buildRules = { listOf(Triple("GEOSITE", "category-ads-all", "REJECT")) },
    ),
    RoutingPresetSpec(
        id = "youtube_vpn",
        titleRu = "YouTube",
        titleEn = "YouTube",
        descRu = "Видео, превью и стриминг",
        descEn = "Video & streaming traffic",
        action = RuleActionChoice.VPN,
        icon = Icons.Rounded.Shield,
        buildRules = { proxy -> listOf(Triple("GEOSITE", "youtube", proxy)) },
    ),
    RoutingPresetSpec(
        id = "discord_vpn",
        titleRu = "Discord",
        titleEn = "Discord",
        descRu = "Чаты, голос и медиасерверы",
        descEn = "Voice, chat & media",
        action = RuleActionChoice.VPN,
        icon = Icons.Rounded.Shield,
        buildRules = { proxy -> listOf(Triple("GEOSITE", "discord", proxy)) },
    ),
    RoutingPresetSpec(
        id = "instagram_vpn",
        titleRu = "Instagram",
        titleEn = "Instagram",
        descRu = "Лента, Reels и CDN",
        descEn = "Feed, Reels & CDN",
        action = RuleActionChoice.VPN,
        icon = Icons.Rounded.Shield,
        buildRules = { proxy -> listOf(Triple("GEOSITE", "instagram", proxy)) },
    ),
    RoutingPresetSpec(
        id = "openai_vpn",
        titleRu = "ChatGPT / OpenAI",
        titleEn = "ChatGPT / OpenAI",
        descRu = "OpenAI и AI-сервисы",
        descEn = "OpenAI & AI services",
        action = RuleActionChoice.VPN,
        icon = Icons.Rounded.Shield,
        buildRules = { proxy -> listOf(Triple("GEOSITE", "openai", proxy)) },
    ),
    RoutingPresetSpec(
        id = "netflix_vpn",
        titleRu = "Netflix",
        titleEn = "Netflix",
        descRu = "Стриминг на ТВ и телефоне",
        descEn = "Streaming on TV & mobile",
        action = RuleActionChoice.VPN,
        icon = Icons.Rounded.Shield,
        buildRules = { proxy -> listOf(Triple("GEOSITE", "netflix", proxy)) },
    ),
)

private val IPV4_CIDR_REGEX = Regex("""^(\d{1,3}\.){3}\d{1,3}(/\d{1,2})?$""")
private val IPV6_CIDR_REGEX = Regex("""^[0-9a-f:]+(/\d{1,3})?$""")

internal fun classifyHostToRule(
    raw: String,
    fallbackIp: String? = null,
    stripWww: Boolean = true,
): Pair<String, String> {
    var cleaned = raw.trim().lowercase()
    val hadScheme = cleaned.isHttpUrl()
    if (hadScheme) {
        cleaned = cleaned.removePrefix("https://").removePrefix("http://")
    }
    cleaned = cleaned.substringBefore('?').substringBefore('#')

    // Preserve CIDR prefix length (e.g. 192.168.1.0/24 or 2001:db8::/32) when not a URL with path.
    if (!hadScheme && IPV4_CIDR_REGEX.matches(cleaned)) {
        val prefixLen = cleaned.substringAfter('/', "").toIntOrNull()
        if (prefixLen == null || prefixLen in 0..32) {
            val cidr = if ('/' in cleaned) cleaned else "$cleaned/32"
            return "IP-CIDR" to cidr
        }
    }
    val bracketless = cleaned.removePrefix("[").substringBefore(']')
    if (cleaned.startsWith("[") && ':' in bracketless) {
        val cidr = if ('/' in bracketless) bracketless else "$bracketless/128"
        return "IP-CIDR6" to cidr
    }
    if (!hadScheme && ':' in cleaned && IPV6_CIDR_REGEX.matches(cleaned)) {
        val cidr = if ('/' in cleaned) cleaned else "$cleaned/128"
        return "IP-CIDR6" to cidr
    }

    if (cleaned.isEmpty() && !fallbackIp.isNullOrBlank()) {
        return classifyHostToRule(fallbackIp, fallbackIp = null, stripWww = false)
    }

    cleaned = cleaned.substringBefore('/')
    // Strip trailing :port from hostnames (e.g. example.com:8443 -> example.com)
    val hostOnly = cleaned.substringBefore(':')
    if (IPV4_CIDR_REGEX.matches(hostOnly)) {
        return "IP-CIDR" to "$hostOnly/32"
    }
    val domain = if (stripWww) hostOnly.removePrefix("www.").trimStart('.') else hostOnly.trimStart('.')
    return "DOMAIN-SUFFIX" to domain
}

private fun canonicalVisualRuleLine(raw: String): String =
    raw.split(",")
        .map { it.trim() }
        .filter { it.isNotEmpty() }
        .mapIndexed { idx, part -> if (idx == 0) part.uppercase() else part }
        .joinToString(",")

private fun isBaseRuleOverridden(r: VisualRuleItem): Boolean {
    if (r.isMoved) return true
    val src = r.sourceRule?.takeIf { it.isNotBlank() } ?: return false
    val parts = ArrayList<String>(3 + r.additionalParams.size)
    parts.add(r.ruleType.trim().uppercase())
    if (r.payload.isNotBlank()) parts.add(r.payload.trim())
    parts.add(r.proxy.trim())
    for (p in r.additionalParams) {
        val t = p.trim()
        if (t.isNotEmpty()) parts.add(t)
    }
    return canonicalVisualRuleLine(parts.joinToString(",")) != canonicalVisualRuleLine(src)
}

@Composable
internal fun LiveRulesInspectorTab(
    mergedRules: List<VisualRuleItem>,
    liveRules: List<RuleEntry>,
    liveSearch: String,
    onLiveSearchChange: (String) -> Unit,
    onToggleBaseRule: (VisualRuleItem) -> Unit,
    onEditBaseRule: (VisualRuleItem) -> Unit,
    isTv: Boolean,
) {
    val c = LocalQzyriumColors.current
    val baseEditableRules = remember(mergedRules) {
        mergedRules.filter { !it.isCustom && !it.sourceRule.isNullOrBlank() }
    }
    val useBaseRules = baseEditableRules.isNotEmpty()

    if (useBaseRules) {
        val (filteredBase, totalMatching) = remember(baseEditableRules, liveSearch) {
            val q = liveSearch.trim().lowercase()
            if (q.isEmpty()) {
                baseEditableRules.take(250) to baseEditableRules.size
            } else {
                val matched = ArrayList<VisualRuleItem>(minOf(baseEditableRules.size, 250))
                var count = 0
                for (r in baseEditableRules) {
                    if (
                        r.payload.lowercase().contains(q) ||
                        r.proxy.lowercase().contains(q) ||
                        r.ruleType.lowercase().contains(q)
                    ) {
                        if (matched.size < 250) matched.add(r)
                        count++
                    }
                }
                matched to count
            }
        }

        if (!isTv) {
            QzyriumSearchBar(
                value = liveSearch,
                onValueChange = onLiveSearchChange,
                placeholder = tr("Поиск и переопределение правил профиля…", "Search & override profile rules…"),
            )
        }
        if (filteredBase.isEmpty()) {
            QzyriumEmptyState(
                icon = Icons.Rounded.Route,
                title = tr("Совпадений не найдено", "No matches"),
                subtitle = null,
            )
        } else {
            LazyColumn(
                modifier = Modifier
                    .fillMaxSize()
                    .clip(LiveRulesListShape)
                    .background(c.card),
                contentPadding = PaddingValues(vertical = 4.dp),
            ) {
                itemsIndexed(
                    items = filteredBase,
                    key = { idx, r -> "${r.sourceRule}:${r.sourceOccurrence ?: idx}" },
                    contentType = { _, _ -> "base-rule-row" },
                ) { _, r ->
                    val active = !r.isDeleted && r.enabled
                    val isOverridden = remember(r) { isBaseRuleOverridden(r) }
                    val proxyColor = ruleTargetColor(r.proxy, c)
                    Row(
                        modifier = Modifier
                            .tvFocusableListRow(
                                onClick = { onEditBaseRule(r) },
                                cornerRadius = 8.dp,
                                focusedBorderWidth = 1.5.dp,
                            )
                            .padding(start = 14.dp, end = 10.dp, top = 9.dp, bottom = 9.dp),
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Column(
                            modifier = Modifier.weight(1f),
                            verticalArrangement = Arrangement.spacedBy(2.dp),
                        ) {
                            Text(
                                text = "${r.ruleType}${if (r.payload.isNotBlank()) ", ${r.payload}" else ""}",
                                fontFamily = FontFamily.Monospace,
                                fontSize = 14.sp,
                                color = if (active) c.foreground else c.mutedForeground,
                                textDecoration = if (active) null else TextDecoration.LineThrough,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Row(
                                horizontalArrangement = Arrangement.spacedBy(6.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Text(
                                    text = r.proxy,
                                    fontSize = 12.sp,
                                    fontFamily = FontFamily.Monospace,
                                    fontWeight = FontWeight.SemiBold,
                                    color = if (active) proxyColor else c.mutedForeground,
                                    maxLines = 1,
                                )
                                if (!active || isOverridden) {
                                    Text(
                                        text = if (!active) {
                                            "· ${tr("Отключено", "Disabled")}"
                                        } else {
                                            "· ${tr("Изменено", "Overridden")}"
                                        },
                                        fontSize = 11.sp,
                                        color = if (!active) c.destructive else c.warning,
                                        maxLines = 1,
                                    )
                                }
                            }
                        }
                        DesktopSwitch(
                            checked = active,
                            onCheckedChange = { onToggleBaseRule(r) },
                            focusable = !isTv,
                        )
                    }
                }
                if (totalMatching > filteredBase.size) {
                    item(key = "base-rules-truncated", contentType = "live-rules-truncated") {
                        Text(
                            text = tr(
                                "Показаны первые ${filteredBase.size} из $totalMatching правил",
                                "Showing first ${filteredBase.size} of $totalMatching rules",
                            ),
                            fontSize = 13.sp,
                            color = c.mutedForeground,
                            modifier = Modifier.padding(horizontal = 14.dp, vertical = 10.dp),
                        )
                    }
                }
            }
        }
        return
    }

    val (filteredLiveRules, totalMatching) = remember(liveRules, liveSearch) {
        val q = liveSearch.trim().lowercase()
        if (q.isEmpty()) {
            liveRules.take(250) to liveRules.size
        } else {
            val matched = ArrayList<RuleEntry>(minOf(liveRules.size, 250))
            var count = 0
            for (r in liveRules) {
                if (
                    r.payload.lowercase().contains(q) ||
                    r.proxy.lowercase().contains(q) ||
                    r.type.lowercase().contains(q)
                ) {
                    if (matched.size < 250) matched.add(r)
                    count++
                }
            }
            matched to count
        }
    }

    if (!isTv && liveRules.isNotEmpty()) {
        QzyriumSearchBar(
            value = liveSearch,
            onValueChange = onLiveSearchChange,
            placeholder = tr("Поиск в правилах профиля…", "Search active profile rules…"),
        )
    }
    if (filteredLiveRules.isEmpty()) {
        QzyriumEmptyState(
            icon = Icons.Rounded.Route,
            title = if (liveRules.isEmpty()) {
                tr("Нет активных правил", "No active rules")
            } else {
                tr("Совпадений не найдено", "No matches")
            },
            subtitle = if (liveRules.isEmpty()) {
                tr("Подключите VPN, чтобы посмотреть правила текущего профиля.", "Connect VPN to inspect live profile rules.")
            } else {
                null
            },
        )
    } else {
        LazyColumn(
            modifier = Modifier
                .fillMaxSize()
                .clip(LiveRulesListShape)
                .background(c.card),
            contentPadding = PaddingValues(vertical = 4.dp),
        ) {
            itemsIndexed(
                items = filteredLiveRules,
                key = { idx, r -> "$idx:${r.type}:${r.payload}:${r.proxy}" },
                contentType = { _, _ -> "live-rule-row" },
            ) { _, r ->
                Row(
                    modifier = Modifier
                        .tvFocusableListRow(
                            focusableWhenReadOnly = isTv,
                            cornerRadius = 8.dp,
                            focusedBorderWidth = 1.5.dp,
                        )
                        .padding(horizontal = 14.dp, vertical = 10.dp),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = "${r.type}${if (r.payload.isNotBlank()) ", ${r.payload}" else ""}",
                        fontFamily = FontFamily.Monospace,
                        fontSize = 14.sp,
                        color = c.foreground,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f).padding(end = 10.dp),
                    )
                    Text(
                        text = r.proxy,
                        fontSize = 13.sp,
                        fontFamily = FontFamily.Monospace,
                        fontWeight = FontWeight.SemiBold,
                        color = ruleTargetColor(r.proxy, c),
                        maxLines = 1,
                    )
                }
            }
            if (totalMatching > filteredLiveRules.size) {
                item(key = "live-rules-truncated", contentType = "live-rules-truncated") {
                    Text(
                        text = tr(
                            "Показаны первые ${filteredLiveRules.size} из $totalMatching правил",
                            "Showing first ${filteredLiveRules.size} of $totalMatching rules",
                        ),
                        fontSize = 13.sp,
                        color = c.mutedForeground,
                        modifier = Modifier.padding(horizontal = 14.dp, vertical = 10.dp),
                    )
                }
            }
        }
    }
}

@Composable
internal fun PresetListRow(
    preset: RoutingPresetSpec,
    enabled: Boolean,
    onToggle: () -> Unit,
) {
    val c = LocalQzyriumColors.current
    val (actionLabel, actionColor) = when (preset.action) {
        RuleActionChoice.VPN -> tr("Через VPN", "VPN") to c.primary
        RuleActionChoice.DIRECT -> tr("Напрямую", "Direct") to c.success
        RuleActionChoice.BLOCK -> tr("Блок", "Block") to c.destructive
    }

    Row(
        modifier = Modifier
            .tvFocusableListRow(onClick = onToggle)
            .padding(horizontal = 14.dp, vertical = 11.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Icon(
            imageVector = preset.icon,
            contentDescription = null,
            tint = if (enabled) actionColor else c.mutedForeground,
            modifier = Modifier.size(20.dp),
        )
        Column(
            modifier = Modifier.weight(1f),
            verticalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Text(
                    text = tr(preset.titleRu, preset.titleEn),
                    fontSize = 16.sp,
                    fontWeight = FontWeight.Medium,
                    color = c.foreground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f, fill = false),
                )
                Text(
                    text = "· $actionLabel",
                    fontSize = 13.sp,
                    fontWeight = FontWeight.Medium,
                    color = if (enabled) actionColor else c.mutedForeground,
                    maxLines = 1,
                )
            }
            Text(
                text = tr(preset.descRu, preset.descEn),
                fontSize = 14.sp,
                color = c.mutedForeground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        DesktopSwitch(checked = enabled, onCheckedChange = null, focusable = false)
    }
}

@Composable
internal fun CustomSiteListRow(
    item: CustomRuleItem,
    isRu: Boolean,
    onToggle: () -> Unit,
    onEdit: () -> Unit,
    onRemove: () -> Unit,
) {
    val c = LocalQzyriumColors.current
    val localizedError = remember(item.validationError, isRu) {
        item.validationError
            ?.takeIf { it.isNotBlank() }
            ?.let { NativeCore.localizeCoreError(it, isRu) }
    }
    val hasError = localizedError != null
    val effectivelyActive = item.enabled && !hasError

    val actionLabel = when (item.proxy.uppercase()) {
        "DIRECT" -> tr("Напрямую", "Direct")
        "REJECT", "REJECT-DROP" -> tr("Блок", "Block")
        else -> item.proxy
    }
    val actionColor = ruleTargetColor(item.proxy, c)
    val posLabel = if (item.position.equals("bottom", ignoreCase = true)) {
        tr("Снизу", "Bottom")
    } else {
        tr("Сверху", "Top")
    }

    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(start = 4.dp, end = 6.dp, top = 2.dp, bottom = 2.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Row(
            modifier = Modifier
                .weight(1f)
                .tvFocusableListRow(
                    onClick = onToggle,
                    cornerRadius = 10.dp,
                )
                .padding(horizontal = 10.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Icon(
                imageVector = if (hasError) Icons.Rounded.ErrorOutline else Icons.Rounded.Language,
                contentDescription = null,
                tint = when {
                    hasError -> c.destructive
                    item.enabled -> actionColor
                    else -> c.mutedForeground
                },
                modifier = Modifier.size(18.dp),
            )
            Column(
                modifier = Modifier.weight(1f),
                verticalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                Text(
                    text = item.payload.ifBlank { item.type },
                    fontSize = 15.sp,
                    fontFamily = FontFamily.Monospace,
                    fontWeight = FontWeight.Medium,
                    color = if (effectivelyActive) c.foreground else c.mutedForeground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    text = if (hasError) {
                        "${item.type} · $actionLabel · ${tr("Ошибка · Откл", "Error · Disabled")}"
                    } else {
                        "${item.type} · $actionLabel · $posLabel · ${if (item.enabled) tr("Вкл", "On") else tr("Выкл", "Off")}"
                    },
                    fontSize = 12.sp,
                    color = when {
                        hasError -> c.destructive
                        item.enabled -> actionColor
                        else -> c.mutedForeground
                    },
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                localizedError?.let { errText ->
                    Text(
                        text = errText,
                        fontSize = 12.sp,
                        color = c.destructive,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
        QzyriumIconButton(
            icon = Icons.Rounded.Edit,
            contentDescription = tr("Редактировать", "Edit"),
            tint = c.mutedForeground,
            onClick = onEdit,
            size = 36.dp,
            iconSize = 17.dp,
        )
        QzyriumIconButton(
            icon = Icons.Rounded.DeleteOutline,
            contentDescription = tr("Удалить", "Remove"),
            tint = c.destructive,
            onClick = onRemove,
            size = 36.dp,
            iconSize = 17.dp,
        )
    }
}
