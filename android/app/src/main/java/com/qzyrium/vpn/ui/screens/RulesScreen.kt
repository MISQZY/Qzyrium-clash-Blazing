package com.qzyrium.vpn.ui.screens

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.qzyrium.vpn.data.RoutingMode
import com.qzyrium.vpn.data.SplitTunnelMode
import com.qzyrium.vpn.ui.QzyriumUiState
import com.qzyrium.vpn.ui.components.QzyriumFocusableChip
import com.qzyrium.vpn.ui.components.QzyriumGroupedSurface
import com.qzyrium.vpn.ui.components.QzyriumSectionLabel
import com.qzyrium.vpn.ui.components.QzyriumSegmentedControl
import com.qzyrium.vpn.ui.components.SectionTitle
import com.qzyrium.vpn.ui.theme.LocalDeviceClass
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.UiDeviceClass
import com.qzyrium.vpn.ui.theme.tr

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
            LiveRulesInspectorTab(
                liveRules = state.liveRules,
                liveSearch = liveSearch,
                onLiveSearchChange = { liveSearch = it },
                isTv = isTv,
            )
        }
    }

    // Simple Mobile/TV "Add Site" Dialog
    if (showAddSiteDialog) {
        AddSiteRuleDialog(
            state = state,
            primaryProxyTarget = primaryProxyTarget,
            siteInput = siteInput,
            siteError = siteError,
            siteAction = siteAction,
            onSiteInputChange = { siteInput = it },
            onSiteErrorChange = { siteError = it },
            onSiteActionChange = { siteAction = it },
            onAddRule = onAddRule,
            onDismiss = {
                showAddSiteDialog = false
                siteInput = ""
                siteError = null
            },
        )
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
