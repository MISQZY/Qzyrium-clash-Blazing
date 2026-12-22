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
import androidx.compose.runtime.getValue
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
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
import com.qzyrium.vpn.R
import com.qzyrium.vpn.ui.theme.resStr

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
                    "DIRECT" -> resStr(R.string.rules_direct)
                    "REJECT" -> resStr(R.string.rules_reject)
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
    QzyriumSectionLabel(title = resStr(R.string.rules_action))
    QzyriumSegmentedControl(
        options = listOf(
            resStr(R.string.rules_via_vpn),
            resStr(R.string.dashboard_tv_layout_direct),
            resStr(R.string.rules_block),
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
                resStr(R.string.connections_all),
                resStr(R.string.rules_bypass),
                resStr(R.string.rules_selected),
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
                    label = resStr(R.string.rules_off),
                    active = mode == SplitTunnelMode.DISABLED,
                    onClick = { onSelect(SplitTunnelMode.DISABLED) },
                )
            }
            item(key = "split-bypass", contentType = "split-chip") {
                QzyriumFocusableChip(
                    label = resStr(R.string.rules_bypass),
                    active = mode == SplitTunnelMode.BYPASS_SELECTED,
                    onClick = { onSelect(SplitTunnelMode.BYPASS_SELECTED) },
                )
            }
            item(key = "split-only", contentType = "split-chip") {
                QzyriumFocusableChip(
                    label = resStr(R.string.rules_proxy_only),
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

private const val RULES_DISPLAY_LIMIT = 250

internal fun canonicalVisualRuleLine(raw: String): String =
    raw.split(",")
        .map { it.trim() }
        .filter { it.isNotEmpty() }
        .mapIndexed { idx, part -> if (idx == 0) part.uppercase() else part }
        .joinToString(",")

internal fun canonicalVisualRuleLine(
    ruleType: String,
    payload: String,
    proxy: String,
    additionalParams: List<String> = emptyList(),
): String = buildList(3 + additionalParams.size) {
    val type = ruleType.trim().uppercase()
    if (type.isNotEmpty()) add(type)
    val pl = payload.trim()
    if (pl.isNotEmpty()) add(pl)
    val pr = proxy.trim()
    if (pr.isNotEmpty()) add(pr)
    for (p in additionalParams) {
        val t = p.trim()
        if (t.isNotEmpty()) add(t)
    }
}.joinToString(",")

private fun isBaseRuleOverridden(r: VisualRuleItem): Boolean {
    if (r.isMoved) return true
    val src = r.sourceRule?.takeIf { it.isNotBlank() } ?: return false
    return canonicalVisualRuleLine(r.ruleType, r.payload, r.proxy, r.additionalParams) !=
        canonicalVisualRuleLine(src)
}

@Composable
private fun <T> SearchableRulesList(
    items: List<T>,
    searchQuery: String,
    onSearchChange: (String) -> Unit,
    searchPlaceholder: String,
    emptyTitle: String,
    emptySubtitle: String?,
    showSearchWhenEmpty: Boolean,
    isTv: Boolean,
    matchesQuery: (T, String) -> Boolean,
    itemKey: (Int, T) -> Any,
    contentType: String,
    truncatedKey: String,
    rowContent: @Composable (T) -> Unit,
) {
    val c = LocalQzyriumColors.current
    val filterResultState = remember { mutableStateOf(items.take(RULES_DISPLAY_LIMIT) to items.size) }
    LaunchedEffect(items, searchQuery) {
        val q = searchQuery.trim().lowercase()
        filterResultState.value = if (q.isEmpty()) {
            items.take(RULES_DISPLAY_LIMIT) to items.size
        } else if (items.size <= 64) {
            val matched = ArrayList<T>(minOf(items.size, RULES_DISPLAY_LIMIT))
            var count = 0
            for (item in items) {
                if (matchesQuery(item, q)) {
                    if (matched.size < RULES_DISPLAY_LIMIT) matched.add(item)
                    count++
                }
            }
            matched to count
        } else {
            withContext(Dispatchers.Default) {
                val matched = ArrayList<T>(minOf(items.size, RULES_DISPLAY_LIMIT))
                var count = 0
                for (item in items) {
                    if (matchesQuery(item, q)) {
                        if (matched.size < RULES_DISPLAY_LIMIT) matched.add(item)
                        count++
                    }
                }
                matched to count
            }
        }
    }
    val (filtered, totalMatching) = filterResultState.value

    if (!isTv && (showSearchWhenEmpty || items.isNotEmpty())) {
        QzyriumSearchBar(
            value = searchQuery,
            onValueChange = onSearchChange,
            placeholder = searchPlaceholder,
        )
    }
    if (filtered.isEmpty()) {
        QzyriumEmptyState(
            icon = Icons.Rounded.Route,
            title = if (items.isEmpty()) emptyTitle else resStr(R.string.connections_no_matches),
            subtitle = if (items.isEmpty()) emptySubtitle else null,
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
                items = filtered,
                key = itemKey,
                contentType = { _, _ -> contentType },
            ) { _, item ->
                rowContent(item)
            }
            if (totalMatching > filtered.size) {
                item(key = truncatedKey, contentType = "live-rules-truncated") {
                    Text(
                        text = resStr(R.string.rules_showing_first_of_rules, filtered.size, totalMatching),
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

    if (baseEditableRules.isNotEmpty()) {
        SearchableRulesList(
            items = baseEditableRules,
            searchQuery = liveSearch,
            onSearchChange = onLiveSearchChange,
            searchPlaceholder = resStr(R.string.rules_search_amp_override_profile_rules),
            emptyTitle = resStr(R.string.connections_no_matches),
            emptySubtitle = null,
            showSearchWhenEmpty = true,
            isTv = isTv,
            matchesQuery = { r, q ->
                r.payload.lowercase().contains(q) ||
                    r.proxy.lowercase().contains(q) ||
                    r.ruleType.lowercase().contains(q)
            },
            itemKey = { idx, r -> "${r.sourceRule}:${r.sourceOccurrence ?: idx}" },
            contentType = "base-rule-row",
            truncatedKey = "base-rules-truncated",
        ) { r ->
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
                                    "· ${resStr(R.string.rules_disabled)}"
                                } else {
                                    "· ${resStr(R.string.rules_overridden)}"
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
    } else {
        SearchableRulesList(
            items = liveRules,
            searchQuery = liveSearch,
            onSearchChange = onLiveSearchChange,
            searchPlaceholder = resStr(R.string.rules_search_active_profile_rules),
            emptyTitle = resStr(R.string.rules_no_active_rules),
            emptySubtitle = resStr(R.string.rules_connect_vpn_to_inspect_live_profile),
            showSearchWhenEmpty = false,
            isTv = isTv,
            matchesQuery = { r, q ->
                r.payload.lowercase().contains(q) ||
                    r.proxy.lowercase().contains(q) ||
                    r.type.lowercase().contains(q)
            },
            itemKey = { idx, r -> "$idx:${r.type}:${r.payload}:${r.proxy}" },
            contentType = "live-rule-row",
            truncatedKey = "live-rules-truncated",
        ) { r ->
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
        RuleActionChoice.VPN -> resStr(R.string.rules_vpn) to c.primary
        RuleActionChoice.DIRECT -> resStr(R.string.dashboard_tv_layout_direct) to c.success
        RuleActionChoice.BLOCK -> resStr(R.string.rules_block) to c.destructive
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
        "DIRECT" -> resStr(R.string.dashboard_tv_layout_direct)
        "REJECT", "REJECT-DROP" -> resStr(R.string.rules_block)
        else -> item.proxy
    }
    val actionColor = ruleTargetColor(item.proxy, c)
    val posLabel = if (item.position.equals("bottom", ignoreCase = true)) {
        resStr(R.string.rules_bottom)
    } else {
        resStr(R.string.rules_top)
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
                        "${item.type} · $actionLabel · ${resStr(R.string.rules_error_disabled)}"
                    } else {
                        "${item.type} · $actionLabel · $posLabel · ${if (item.enabled) resStr(R.string.rules_on) else resStr(R.string.rules_off)}"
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
            contentDescription = resStr(R.string.profile_edit),
            tint = c.mutedForeground,
            onClick = onEdit,
            size = 36.dp,
            iconSize = 17.dp,
        )
        QzyriumIconButton(
            icon = Icons.Rounded.DeleteOutline,
            contentDescription = resStr(R.string.rules_remove),
            tint = c.destructive,
            onClick = onRemove,
            size = 36.dp,
            iconSize = 17.dp,
        )
    }
}
