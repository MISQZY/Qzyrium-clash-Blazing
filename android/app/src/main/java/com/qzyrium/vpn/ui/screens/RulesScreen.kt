package com.qzyrium.vpn.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.focusable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Block
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.DeleteOutline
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
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.qzyrium.vpn.NativeCore
import com.qzyrium.vpn.data.CustomRuleItem
import com.qzyrium.vpn.data.RoutingMode
import com.qzyrium.vpn.data.SplitTunnelMode
import com.qzyrium.vpn.ui.QzyriumUiState
import com.qzyrium.vpn.ui.components.DesktopSwitch
import com.qzyrium.vpn.ui.components.DesktopTextField
import com.qzyrium.vpn.ui.components.QzyriumEmptyState
import com.qzyrium.vpn.ui.components.QzyriumFocusableChip
import com.qzyrium.vpn.ui.components.QzyriumGroupedSurface
import com.qzyrium.vpn.ui.components.QzyriumIconButton
import com.qzyrium.vpn.ui.components.QzyriumModalDialog
import com.qzyrium.vpn.ui.components.QzyriumSearchBar
import com.qzyrium.vpn.ui.components.QzyriumSectionLabel
import com.qzyrium.vpn.ui.components.QzyriumSegmentedControl
import com.qzyrium.vpn.ui.components.SectionTitle
import com.qzyrium.vpn.ui.components.dpadClickable
import com.qzyrium.vpn.ui.theme.LocalDeviceClass
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.UiDeviceClass
import com.qzyrium.vpn.ui.theme.mixColor
import com.qzyrium.vpn.ui.theme.tr

private enum class RuleActionChoice { VPN, DIRECT, BLOCK }

private data class RoutingPresetSpec(
    val id: String,
    val titleRu: String,
    val titleEn: String,
    val descRu: String,
    val descEn: String,
    val action: RuleActionChoice,
    val icon: ImageVector,
    val buildRules: (proxyTarget: String) -> List<Triple<String, String, String>>,
)

private val MOBILE_TV_PRESETS = listOf(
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

private fun parseSimpleDomainOrIp(raw: String): Pair<String, String> {
    var cleaned = raw.trim().lowercase()
    val hadScheme = cleaned.startsWith("https://") || cleaned.startsWith("http://")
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

    cleaned = cleaned.substringBefore('/')
    // Strip trailing :port from hostnames (e.g. example.com:8443 -> example.com)
    val hostOnly = cleaned.substringBefore(':')
    if (IPV4_CIDR_REGEX.matches(hostOnly)) {
        return "IP-CIDR" to "$hostOnly/32"
    }
    val domain = hostOnly.removePrefix("www.").trimStart('.')
    return "DOMAIN-SUFFIX" to domain
}

@Composable
fun RulesScreen(
    state: QzyriumUiState,
    onSelectMode: (RoutingMode) -> Unit,
    onTogglePreset: (presetId: String, rules: List<Triple<String, String, String>>) -> Unit,
    onSetSplitMode: (SplitTunnelMode) -> Unit,
    onToggleSplitPackage: (String) -> Unit,
    onLoadInstalledApps: () -> Unit,
    onAddRule: (action: String, ruleType: String, payload: String, target: String) -> Boolean,
    onToggleRule: (String) -> Unit,
    onRemoveRule: (String) -> Unit,
) {
    val c = LocalQzyriumColors.current
    val deviceClass = LocalDeviceClass.current
    val isTv = deviceClass == UiDeviceClass.TV
    val isPhone = deviceClass == UiDeviceClass.PHONE

    var activeTab by remember { mutableIntStateOf(0) } // 0 = Smart, 1 = Active Profile Rules
    var showAddSiteDialog by remember { mutableStateOf(false) }
    var showAppsDialog by remember { mutableStateOf(false) }
    var siteInput by remember { mutableStateOf("") }
    var siteError by remember { mutableStateOf<String?>(null) }
    var siteAction by remember { mutableStateOf(RuleActionChoice.DIRECT) }
    var liveSearch by remember { mutableStateOf("") }

    val customRules = state.activeProfile?.customRules.orEmpty()
    val userSiteRules = remember(customRules) {
        customRules.filterNot { it.id.startsWith("preset:") }
    }
    val activePresetIds = remember(customRules) {
        customRules
            .filter { it.id.startsWith("preset:") && it.enabled }
            .mapNotNull { it.id.split(':').getOrNull(1) }
            .toSet()
    }

    val primaryProxyTarget = remember(state.proxyGroups) {
        state.proxyGroups.firstOrNull { g ->
            !g.hidden && g.name != "GLOBAL" && g.name != "DIRECT" && g.name != "REJECT"
        }?.name ?: "PROXY"
    }

    val filteredLiveRules = remember(state.liveRules, liveSearch) {
        val q = liveSearch.trim().lowercase()
        val base = if (q.isEmpty()) state.liveRules else {
            state.liveRules.filter { r ->
                r.payload.lowercase().contains(q) ||
                    r.proxy.lowercase().contains(q) ||
                    r.type.lowercase().contains(q)
            }
        }
        base.take(250)
    }

    val splitMode = state.settings.splitTunnelMode
    val selectedPkgCount = state.settings.splitTunnelPackages.size

    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(horizontal = if (isTv) 28.dp else 16.dp, vertical = 14.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        // Header: on Phone skip redundant "Правила" title (already shown in underline tab above)
        if (isPhone) {
            QzyriumSegmentedControl(
                options = listOf(
                    tr("Умные правила", "Smart Rules"),
                    tr("Из профиля (${state.liveRules.size})", "Profile (${state.liveRules.size})"),
                ),
                selectedIndex = activeTab,
                onSelect = { activeTab = it },
            )
        } else {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                SectionTitle(
                    title = tr("Правила", "Rules"),
                    subtitle = tr(
                        "${activePresetIds.size} пресетов · ${userSiteRules.size} сайтов",
                        "${activePresetIds.size} presets · ${userSiteRules.size} sites",
                    ),
                    modifier = Modifier.weight(1f).padding(end = 16.dp),
                )
                QzyriumSegmentedControl(
                    options = listOf(
                        tr("Умные", "Smart"),
                        tr("Профиль (${state.liveRules.size})", "Profile (${state.liveRules.size})"),
                    ),
                    selectedIndex = activeTab,
                    onSelect = { activeTab = it },
                    modifier = Modifier.widthIn(max = 300.dp),
                )
            }
        }

        if (activeTab == 0) {
            LazyColumn(
                modifier = Modifier.fillMaxSize(),
                contentPadding = PaddingValues(bottom = 24.dp),
                verticalArrangement = Arrangement.spacedBy(18.dp),
            ) {
                // 1. Routing Mode — clean segmented control directly on canvas (no outer box!)
                item(key = "routing_mode") {
                    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        QzyriumSectionLabel(title = tr("РЕЖИМ МАРШРУТИЗАЦИИ", "ROUTING MODE"))
                        QzyriumSegmentedControl(
                            options = listOf(
                                tr("Правила", "Rules"),
                                tr("Весь VPN", "Global"),
                                tr("Напрямую", "Direct"),
                            ),
                            selectedIndex = when (state.settings.mode) {
                                RoutingMode.RULE -> 0
                                RoutingMode.GLOBAL -> 1
                                RoutingMode.DIRECT -> 2
                            },
                            onSelect = { idx ->
                                onSelectMode(
                                    when (idx) {
                                        1 -> RoutingMode.GLOBAL
                                        2 -> RoutingMode.DIRECT
                                        else -> RoutingMode.RULE
                                    },
                                )
                            },
                            accentSelected = true,
                        )
                        Text(
                            text = when (state.settings.mode) {
                                RoutingMode.RULE -> tr(
                                    "Трафик распределяется по правилам профиля, пресетам и вашим сайтам.",
                                    "Traffic follows profile rules, presets, and your custom sites.",
                                )
                                RoutingMode.GLOBAL -> tr(
                                    "Весь трафик устройства направляется через выбранный прокси.",
                                    "All device traffic is routed through the selected proxy.",
                                )
                                RoutingMode.DIRECT -> tr(
                                    "Все сайты открываются напрямую, минуя VPN-серверы.",
                                    "All traffic connects directly bypassing VPN servers.",
                                )
                            },
                            fontSize = 14.sp,
                            color = c.mutedForeground,
                            modifier = Modifier.padding(horizontal = 4.dp),
                        )
                    }
                }

                // 2. Per-App Split Tunneling — clean segmented control + quiet action link
                item(key = "app_routing") {
                    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        QzyriumSectionLabel(
                            title = tr("ПРИЛОЖЕНИЯ (SPLIT-TUNNEL)", "PER-APP ROUTING"),
                            trailing = if (splitMode != SplitTunnelMode.DISABLED) {
                                {
                                    QzyriumFocusableChip(
                                        label = tr("Выбрать ($selectedPkgCount)", "Pick ($selectedPkgCount)"),
                                        active = true,
                                        ghost = true,
                                        onClick = {
                                            if (state.installedApps.isEmpty()) {
                                                onLoadInstalledApps()
                                            }
                                            showAppsDialog = true
                                        },
                                    )
                                }
                            } else {
                                null
                            },
                        )
                        QzyriumSegmentedControl(
                            options = listOf(
                                tr("Все", "All"),
                                tr("Исключить", "Bypass"),
                                tr("Выбранные", "Selected"),
                            ),
                            selectedIndex = when (splitMode) {
                                SplitTunnelMode.DISABLED -> 0
                                SplitTunnelMode.BYPASS_SELECTED -> 1
                                SplitTunnelMode.PROXY_ONLY_SELECTED -> 2
                            },
                            onSelect = { idx ->
                                val next = when (idx) {
                                    1 -> SplitTunnelMode.BYPASS_SELECTED
                                    2 -> SplitTunnelMode.PROXY_ONLY_SELECTED
                                    else -> SplitTunnelMode.DISABLED
                                }
                                onSetSplitMode(next)
                            },
                        )
                        Text(
                            text = when (splitMode) {
                                SplitTunnelMode.DISABLED -> tr(
                                    "Все приложения используют VPN-подключение.",
                                    "All apps use the VPN connection.",
                                )
                                SplitTunnelMode.BYPASS_SELECTED -> tr(
                                    "Выбранные приложения идут напрямую в обход VPN.",
                                    "Selected apps bypass the VPN and connect directly.",
                                )
                                SplitTunnelMode.PROXY_ONLY_SELECTED -> tr(
                                    "Только выбранные приложения идут через VPN.",
                                    "Only selected apps are routed through the VPN.",
                                )
                            },
                            fontSize = 13.sp,
                            color = c.mutedForeground,
                            modifier = Modifier.padding(horizontal = 4.dp),
                        )
                    }
                }

                // 3. Quick Presets — ONE unified grouped surface (2 grouped columns on TV/Tablet)
                item(key = "presets_group") {
                    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        QzyriumSectionLabel(title = tr("БЫСТРЫЕ ПРАВИЛА", "QUICK PRESETS"))
                        if (isPhone) {
                            QzyriumGroupedSurface {
                                Column(
                                    modifier = Modifier.padding(vertical = 4.dp),
                                    verticalArrangement = Arrangement.spacedBy(2.dp),
                                ) {
                                    MOBILE_TV_PRESETS.forEach { preset ->
                                        val enabled = preset.id in activePresetIds
                                        PresetListRow(
                                            preset = preset,
                                            enabled = enabled,
                                            onToggle = { onTogglePreset(preset.id, preset.buildRules(primaryProxyTarget)) },
                                        )
                                    }
                                }
                            }
                        } else {
                            val half = (MOBILE_TV_PRESETS.size + 1) / 2
                            val leftCol = MOBILE_TV_PRESETS.take(half)
                            val rightCol = MOBILE_TV_PRESETS.drop(half)
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.spacedBy(12.dp),
                                verticalAlignment = Alignment.Top,
                            ) {
                                QzyriumGroupedSurface(modifier = Modifier.weight(1f)) {
                                    Column(
                                        modifier = Modifier.padding(vertical = 4.dp),
                                        verticalArrangement = Arrangement.spacedBy(2.dp),
                                    ) {
                                        leftCol.forEach { preset ->
                                            PresetListRow(
                                                preset = preset,
                                                enabled = preset.id in activePresetIds,
                                                onToggle = { onTogglePreset(preset.id, preset.buildRules(primaryProxyTarget)) },
                                            )
                                        }
                                    }
                                }
                                QzyriumGroupedSurface(modifier = Modifier.weight(1f)) {
                                    Column(
                                        modifier = Modifier.padding(vertical = 4.dp),
                                        verticalArrangement = Arrangement.spacedBy(2.dp),
                                    ) {
                                        rightCol.forEach { preset ->
                                            PresetListRow(
                                                preset = preset,
                                                enabled = preset.id in activePresetIds,
                                                onToggle = { onTogglePreset(preset.id, preset.buildRules(primaryProxyTarget)) },
                                            )
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                // 4. Custom Sites — ONE unified grouped surface with quiet header action
                item(key = "custom_sites") {
                    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        QzyriumSectionLabel(
                            title = tr("СВОИ САЙТЫ (${userSiteRules.size})", "CUSTOM SITES (${userSiteRules.size})"),
                            trailing = {
                                QzyriumFocusableChip(
                                    label = tr("Добавить", "Add"),
                                    icon = Icons.Rounded.Add,
                                    active = true,
                                    ghost = true,
                                    onClick = { showAddSiteDialog = true },
                                )
                            },
                        )
                        if (userSiteRules.isEmpty()) {
                            Text(
                                text = tr(
                                    "Нажмите «Добавить», чтобы пустить нужный сайт или IP напрямую, через VPN или заблокировать.",
                                    "Tap 'Add' to route any domain or IP directly, through VPN, or block it.",
                                ),
                                fontSize = 14.sp,
                                color = c.mutedForeground,
                                modifier = Modifier.padding(horizontal = 4.dp),
                            )
                        } else {
                            QzyriumGroupedSurface {
                                Column(
                                    modifier = Modifier.padding(vertical = 4.dp),
                                    verticalArrangement = Arrangement.spacedBy(2.dp),
                                ) {
                                    val isRu = state.settings.language.equals("ru", ignoreCase = true)
                                    userSiteRules.forEach { item ->
                                        CustomSiteListRow(
                                            item = item,
                                            isRu = isRu,
                                            onToggle = { onToggleRule(item.id) },
                                            onRemove = { onRemoveRule(item.id) },
                                        )
                                    }
                                }
                            }
                        }
                    }
                }
            }
        } else {
            // Read-only Active Profile Rules Inspector
            if (!isTv && state.liveRules.isNotEmpty()) {
                QzyriumSearchBar(
                    value = liveSearch,
                    onValueChange = { liveSearch = it },
                    placeholder = tr("Поиск в правилах профиля…", "Search active profile rules…"),
                )
            }
            if (filteredLiveRules.isEmpty()) {
                QzyriumEmptyState(
                    icon = Icons.Rounded.Route,
                    title = if (state.liveRules.isEmpty()) {
                        tr("Нет активных правил", "No active rules")
                    } else {
                        tr("Совпадений не найдено", "No matches")
                    },
                    subtitle = if (state.liveRules.isEmpty()) {
                        tr("Подключите VPN, чтобы посмотреть правила текущего профиля.", "Connect VPN to inspect live profile rules.")
                    } else {
                        null
                    },
                )
            } else {
                val totalMatching = remember(state.liveRules, liveSearch) {
                    val q = liveSearch.trim().lowercase()
                    if (q.isEmpty()) state.liveRules.size else {
                        state.liveRules.count { r ->
                            r.payload.lowercase().contains(q) ||
                                r.proxy.lowercase().contains(q) ||
                                r.type.lowercase().contains(q)
                        }
                    }
                }
                LazyColumn(
                    modifier = Modifier
                        .fillMaxSize()
                        .clip(RoundedCornerShape(14.dp))
                        .background(c.card),
                    contentPadding = PaddingValues(vertical = 4.dp),
                ) {
                    itemsIndexed(
                        items = filteredLiveRules,
                        key = { idx, r -> "$idx:${r.type}:${r.payload}:${r.proxy}" },
                    ) { _, r ->
                        var focused by remember { mutableStateOf(false) }
                        val rowShape = RoundedCornerShape(8.dp)
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clip(rowShape)
                                .background(if (focused) mixColor(c.primary, 0.14f, c.card) else Color.Transparent)
                                .then(
                                    if (focused) Modifier.border(1.5.dp, c.primary, rowShape) else Modifier,
                                )
                                .then(
                                    if (isTv) {
                                        Modifier
                                            .onFocusChanged { focused = it.isFocused }
                                            .focusable()
                                    } else {
                                        Modifier
                                    },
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
                                color = when (r.proxy.uppercase()) {
                                    "DIRECT" -> c.success
                                    "REJECT", "REJECT-DROP" -> c.destructive
                                    else -> c.primary
                                },
                                maxLines = 1,
                            )
                        }
                    }
                    if (totalMatching > filteredLiveRules.size) {
                        item(key = "live-rules-truncated") {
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
    }

    // Simple Mobile/TV "Add Site" Dialog
    if (showAddSiteDialog) {
        val emptyMsg = tr("Введите домен или IP/подсеть", "Enter a domain or IP/CIDR")
        val invalidMsg = tr("Некорректное значение правила", "Invalid domain or IP/CIDR")
        val noProfileMsg = tr("Сначала добавьте профиль подписки", "Add a subscription profile first")
        QzyriumModalDialog(
            title = tr("Добавить сайт", "Add Site Rule"),
            onDismiss = {
                showAddSiteDialog = false
                siteInput = ""
                siteError = null
            },
            primaryActionLabel = tr("Сохранить", "Save"),
            onPrimaryAction = {
                val (ruleType, cleanedPayload) = parseSimpleDomainOrIp(siteInput)
                if (cleanedPayload.isBlank()) {
                    siteError = emptyMsg
                } else if (state.activeProfile == null) {
                    siteError = noProfileMsg
                } else {
                    val target = when (siteAction) {
                        RuleActionChoice.VPN -> primaryProxyTarget
                        RuleActionChoice.DIRECT -> "DIRECT"
                        RuleActionChoice.BLOCK -> "REJECT"
                    }
                    if (onAddRule("prepend", ruleType, cleanedPayload, target)) {
                        siteInput = ""
                        siteError = null
                        showAddSiteDialog = false
                    } else {
                        val (_, nativeErr) = NativeCore.safeValidateRule(ruleType, cleanedPayload)
                        val isRu = state.settings.language.equals("ru", ignoreCase = true)
                        siteError = nativeErr?.let { NativeCore.localizeCoreError(it, isRu) } ?: invalidMsg
                    }
                }
            },
        ) {
            DesktopTextField(
                value = siteInput,
                onValueChange = {
                    siteInput = it
                    siteError = null
                },
                label = tr("Домен или IP-адрес", "Domain or IP address"),
                placeholder = "example.com / 192.168.1.0/24",
                monospace = true,
                modifier = Modifier.fillMaxWidth(),
            )
            siteError?.let { err ->
                Text(text = err, fontSize = 14.sp, color = c.destructive)
            }
            QzyriumSectionLabel(title = tr("ДЕЙСТВИЕ", "ACTION"))
            QzyriumSegmentedControl(
                options = listOf(
                    tr("Через VPN", "Via VPN"),
                    tr("Напрямую", "Direct"),
                    tr("Блок", "Block"),
                ),
                selectedIndex = when (siteAction) {
                    RuleActionChoice.VPN -> 0
                    RuleActionChoice.DIRECT -> 1
                    RuleActionChoice.BLOCK -> 2
                },
                onSelect = { idx ->
                    siteAction = when (idx) {
                        0 -> RuleActionChoice.VPN
                        1 -> RuleActionChoice.DIRECT
                        else -> RuleActionChoice.BLOCK
                    }
                },
                accentSelected = true,
            )
            Text(
                text = tr(
                    "Поддомены учитываются автоматически (например, google.com включает *.google.com).",
                    "Subdomains are matched automatically (e.g. google.com includes *.google.com).",
                ),
                fontSize = 13.sp,
                color = c.mutedForeground,
            )
        }
    }

    // Per-App Split Tunneling Picker Modal
    if (showAppsDialog) {
        SplitTunnelAppsDialog(
            state = state,
            onTogglePackage = onToggleSplitPackage,
            onReloadApps = onLoadInstalledApps,
            onDismiss = { showAppsDialog = false },
        )
    }
}

@Composable
fun SplitTunnelAppsDialog(
    state: QzyriumUiState,
    onTogglePackage: (String) -> Unit,
    onDismiss: () -> Unit,
    onReloadApps: () -> Unit = {},
) {
    val c = LocalQzyriumColors.current
    val isTv = LocalDeviceClass.current == UiDeviceClass.TV
    var appSearch by remember { mutableStateOf("") }
    // Default to showing system apps on Android TV so preinstalled streaming apps (YouTube, Netflix, etc.) are selectable!
    var showSystemApps by remember(isTv) { mutableStateOf(isTv) }
    var sysRowFocused by remember { mutableStateOf(false) }
    val splitMode = state.settings.splitTunnelMode

    // Automatically reload if list was evicted by onTrimMemory while dialog remained open
    androidx.compose.runtime.LaunchedEffect(state.installedApps.isEmpty()) {
        if (state.installedApps.isEmpty() && !state.loadingInstalledApps) {
            onReloadApps()
        }
    }

    val visibleApps = remember(state.installedApps, appSearch, showSystemApps, state.settings.splitTunnelPackages) {
        val q = appSearch.trim().lowercase()
        val filtered = state.installedApps.filter { app ->
            val sysOk = showSystemApps || !app.isSystem || app.packageName in state.settings.splitTunnelPackages
            val queryOk = q.isEmpty() ||
                app.label.lowercase().contains(q) ||
                app.packageName.lowercase().contains(q)
            (q.isNotEmpty() || sysOk) && queryOk
        }
        filtered.sortedWith(
            compareByDescending<com.qzyrium.vpn.data.InstalledAppItem> {
                it.packageName in state.settings.splitTunnelPackages
            }.thenBy { it.label.lowercase() },
        )
    }

    QzyriumModalDialog(
        title = if (splitMode == SplitTunnelMode.BYPASS_SELECTED) {
            tr("Исключить приложения", "Bypass Apps")
        } else {
            tr("Приложения через VPN", "VPN-Only Apps")
        },
        onDismiss = onDismiss,
        maxWidth = 520.dp,
        scrollable = false,
    ) {
        if (!isTv) {
            QzyriumSearchBar(
                value = appSearch,
                onValueChange = { appSearch = it },
                placeholder = tr("Поиск приложений…", "Search apps…"),
            )
        }
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(10.dp))
                .background(if (sysRowFocused) c.muted.copy(alpha = 0.55f) else Color.Transparent)
                .then(
                    if (sysRowFocused) Modifier.border(1.5.dp, c.primary, RoundedCornerShape(10.dp))
                    else Modifier,
                )
                .dpadClickable(
                    onFocusChange = { sysRowFocused = it },
                    onClick = { showSystemApps = !showSystemApps },
                )
                .padding(horizontal = 8.dp, vertical = 6.dp),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = tr("Системные приложения", "Show system apps"),
                fontSize = 14.sp,
                color = c.mutedForeground,
                modifier = Modifier.weight(1f).padding(end = 8.dp),
            )
            DesktopSwitch(checked = showSystemApps, onCheckedChange = null, focusable = false)
        }

        if (state.loadingInstalledApps && state.installedApps.isEmpty()) {
            Text(
                text = tr("Список приложений загружается…", "Loading installed apps…"),
                fontSize = 14.sp,
                color = c.mutedForeground,
            )
        } else if (visibleApps.isEmpty()) {
            Text(
                text = tr("Приложения не найдены", "No matching apps found"),
                fontSize = 14.sp,
                color = c.mutedForeground,
            )
        } else {
            LazyColumn(
                modifier = Modifier
                    .fillMaxWidth()
                    .heightIn(max = if (isTv) 310.dp else 400.dp),
                verticalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                items(visibleApps, key = { it.packageName }) { app ->
                    val checked = app.packageName in state.settings.splitTunnelPackages
                    var focused by remember { mutableStateOf(false) }
                    val rowShape = RoundedCornerShape(8.dp)
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(rowShape)
                            .background(
                                when {
                                    focused -> mixColor(c.primary, 0.16f, c.popover)
                                    checked -> c.primarySoft.copy(alpha = 0.55f)
                                    else -> Color.Transparent
                                },
                            )
                            .then(
                                if (focused) Modifier.border(1.8.dp, c.primary, rowShape) else Modifier,
                            )
                            .dpadClickable(
                                onFocusChange = { focused = it },
                                onClick = { onTogglePackage(app.packageName) },
                            )
                            .padding(horizontal = 10.dp, vertical = 10.dp),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Column(modifier = Modifier.weight(1f).padding(end = 8.dp)) {
                            Text(
                                text = app.label,
                                fontSize = 15.sp,
                                fontWeight = if (checked) FontWeight.SemiBold else FontWeight.Medium,
                                color = if (checked) c.primary else c.foreground,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Text(
                                text = app.packageName,
                                fontSize = 13.sp,
                                fontFamily = FontFamily.Monospace,
                                color = c.mutedForeground,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                        if (checked) {
                            Icon(
                                imageVector = Icons.Rounded.Check,
                                contentDescription = null,
                                tint = c.primary,
                                modifier = Modifier.size(18.dp),
                            )
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun PresetListRow(
    preset: RoutingPresetSpec,
    enabled: Boolean,
    onToggle: () -> Unit,
) {
    val c = LocalQzyriumColors.current
    var focused by remember { mutableStateOf(false) }
    val (actionLabel, actionColor) = when (preset.action) {
        RuleActionChoice.VPN -> tr("Через VPN", "VPN") to c.primary
        RuleActionChoice.DIRECT -> tr("Напрямую", "Direct") to c.success
        RuleActionChoice.BLOCK -> tr("Блок", "Block") to c.destructive
    }

    val rowShape = RoundedCornerShape(10.dp)
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(rowShape)
            .background(if (focused) mixColor(c.primary, 0.14f, c.card) else Color.Transparent)
            .then(
                if (focused) Modifier.border(1.8.dp, c.primary, rowShape) else Modifier,
            )
            .dpadClickable(onFocusChange = { focused = it }, onClick = onToggle)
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
private fun CustomSiteListRow(
    item: CustomRuleItem,
    isRu: Boolean,
    onToggle: () -> Unit,
    onRemove: () -> Unit,
) {
    val c = LocalQzyriumColors.current
    var focused by remember { mutableStateOf(false) }
    val localizedError = remember(item.validationError, isRu) {
        item.validationError
            ?.takeIf { it.isNotBlank() }
            ?.let { NativeCore.localizeCoreError(it, isRu) }
    }
    val hasError = localizedError != null
    val effectivelyActive = item.enabled && !hasError

    val (actionLabel, actionColor) = when (item.proxy.uppercase()) {
        "DIRECT" -> tr("Напрямую", "Direct") to c.success
        "REJECT", "REJECT-DROP" -> tr("Блок", "Block") to c.destructive
        else -> tr("Через VPN", "VPN") to c.primary
    }

    val rowShape = RoundedCornerShape(10.dp)
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(rowShape)
            .background(if (focused) mixColor(c.primary, 0.14f, c.card) else Color.Transparent)
            .then(
                if (focused) Modifier.border(1.8.dp, c.primary, rowShape) else Modifier,
            )
            .dpadClickable(onFocusChange = { focused = it }, onClick = onToggle)
            .padding(start = 14.dp, end = 6.dp, top = 10.dp, bottom = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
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
                    "$actionLabel · ${tr("Ошибка · Откл", "Error · Disabled")}"
                } else {
                    "$actionLabel · ${if (item.enabled) tr("Вкл", "On") else tr("Выкл", "Off")}"
                },
                fontSize = 13.sp,
                color = when {
                    hasError -> c.destructive
                    item.enabled -> actionColor
                    else -> c.mutedForeground
                },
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
        QzyriumIconButton(
            icon = Icons.Rounded.DeleteOutline,
            contentDescription = tr("Удалить", "Remove"),
            tint = c.destructive,
            onClick = onRemove,
            size = 40.dp,
            iconSize = 17.dp,
        )
    }
}
