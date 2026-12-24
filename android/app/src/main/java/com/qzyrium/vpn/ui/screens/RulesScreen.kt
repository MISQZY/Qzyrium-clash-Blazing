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
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.qzyrium.vpn.data.CustomRuleItem
import com.qzyrium.vpn.data.InstalledAppItem
import com.qzyrium.vpn.data.ProfileItem
import com.qzyrium.vpn.data.ProxyGroup
import com.qzyrium.vpn.data.RoutingMode
import com.qzyrium.vpn.data.RuleEntry
import com.qzyrium.vpn.data.SplitTunnelMode
import com.qzyrium.vpn.data.VisualRuleItem
import com.qzyrium.vpn.data.VpnConnectionState
import com.qzyrium.vpn.data.primaryProxyTarget
import com.qzyrium.vpn.data.visibleGroups
import com.qzyrium.vpn.ui.QzyriumUiState
import com.qzyrium.vpn.ui.components.QzyriumFocusableChip
import com.qzyrium.vpn.ui.components.QzyriumGroupedSurface
import com.qzyrium.vpn.ui.components.QzyriumSectionLabel
import com.qzyrium.vpn.ui.components.QzyriumSegmentedControl
import com.qzyrium.vpn.ui.components.SectionTitle
import com.qzyrium.vpn.ui.theme.LocalDeviceClass
import com.qzyrium.vpn.ui.theme.LocalIsRussian
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.UiDeviceClass
import com.qzyrium.vpn.R
import com.qzyrium.vpn.ui.theme.resStr
import com.qzyrium.vpn.ui.theme.resPlural
import kotlinx.coroutines.flow.StateFlow

@Immutable
private data class RulesUiSlice(
    val isConnected: Boolean,
    val routingMode: RoutingMode,
    val splitTunnelMode: SplitTunnelMode,
    val splitTunnelPackages: Set<String>,
    val activeProfile: ProfileItem?,
    val proxyGroups: List<ProxyGroup>,
    val liveRules: List<RuleEntry>,
    val installedApps: List<InstalledAppItem>,
    val loadingInstalledApps: Boolean,
    val isRu: Boolean,
)

@Composable
fun RulesScreen(
    state: QzyriumUiState,
    liveRulesFlow: StateFlow<List<RuleEntry>>,
    onSelectMode: (RoutingMode) -> Unit,
    onTogglePreset: (presetId: String, rules: List<Triple<String, String, String>>) -> Unit,
    onSetSplitMode: (SplitTunnelMode) -> Unit,
    onApplySplitPackages: (Set<String>) -> Unit,
    onLoadInstalledApps: () -> Unit,
    onAddRule: (action: String, ruleType: String, payload: String, target: String) -> Boolean,
    onUpdateRule: (ruleId: String, ruleType: String, payload: String, target: String, position: String) -> Boolean,
    onToggleRule: (String) -> Unit,
    onRemoveRule: (String) -> Unit,
    onToggleBaseRule: (VisualRuleItem) -> Unit,
    onOverrideBaseRule: (VisualRuleItem, newTarget: String, enabled: Boolean) -> Unit,
    onLoadMergedRules: suspend (String) -> List<VisualRuleItem>,
) {
    var showAddSiteDialog by remember { mutableStateOf(false) }
    var editingCustomRule by remember { mutableStateOf<CustomRuleItem?>(null) }
    var editingBaseRule by remember { mutableStateOf<VisualRuleItem?>(null) }
    var showAppsDialog by remember { mutableStateOf(false) }
    var mergedProfileRules by remember { mutableStateOf<List<VisualRuleItem>>(emptyList()) }

    // Isolate RulesScreenContent from 1-second VPN traffic/connection/log ticks in QzyriumUiState.
    val liveRules by liveRulesFlow.collectAsStateWithLifecycle()
    val isConnected = state.vpn.state == VpnConnectionState.CONNECTED
    val activeProfile = state.activeProfile
    val isRu = LocalIsRussian.current

    var loadedRulesProfileId by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(activeProfile?.id, activeProfile?.customRules, activeProfile?.updatedAt) {
        val pid = activeProfile?.id
        if (pid != loadedRulesProfileId) {
            mergedProfileRules = emptyList()
            loadedRulesProfileId = pid
        }
        mergedProfileRules = if (pid != null) onLoadMergedRules(pid) else emptyList()
    }

    val slice = remember(
        isConnected,
        state.settings.mode,
        state.settings.splitTunnelMode,
        state.settings.splitTunnelPackages,
        activeProfile,
        state.proxyGroups,
        liveRules,
        state.installedApps,
        state.loadingInstalledApps,
        isRu,
    ) {
        RulesUiSlice(
            isConnected = isConnected,
            routingMode = state.settings.mode,
            splitTunnelMode = state.settings.splitTunnelMode,
            splitTunnelPackages = state.settings.splitTunnelPackages,
            activeProfile = activeProfile,
            proxyGroups = state.proxyGroups,
            liveRules = liveRules,
            installedApps = state.installedApps,
            loadingInstalledApps = state.loadingInstalledApps,
            isRu = isRu,
        )
    }

    val primaryProxyTarget = remember(state.proxyGroups, state.settings.mode) {
        state.proxyGroups.primaryProxyTarget(state.settings.mode)
    }
    val proxyGroupNames = remember(state.proxyGroups) {
        state.proxyGroups.visibleGroups(RoutingMode.RULE).map { it.name }
    }

    RulesScreenContent(
        slice = slice,
        mergedProfileRules = mergedProfileRules,
        onSelectMode = onSelectMode,
        onTogglePreset = onTogglePreset,
        onSetSplitMode = onSetSplitMode,
        onLoadInstalledApps = onLoadInstalledApps,
        onToggleRule = onToggleRule,
        onEditRule = { rule ->
            editingCustomRule = rule
            showAddSiteDialog = true
        },
        onRemoveRule = onRemoveRule,
        onToggleBaseRule = onToggleBaseRule,
        onEditBaseRule = { rule -> editingBaseRule = rule },
        onOpenAddSiteDialog = {
            editingCustomRule = null
            showAddSiteDialog = true
        },
        onOpenAppsDialog = { showAppsDialog = true },
    )

    // Add / Edit Custom Rule Dialog (with Rule Type, Target Group, and Position pickers)
    if (showAddSiteDialog) {
        AddSiteRuleDialog(
            hasActiveProfile = activeProfile != null,
            isRu = isRu,
            primaryProxyTarget = primaryProxyTarget,
            proxyGroupNames = proxyGroupNames,
            editingRule = editingCustomRule,
            onAddRule = onAddRule,
            onUpdateRule = onUpdateRule,
            onDismiss = {
                showAddSiteDialog = false
                editingCustomRule = null
            },
        )
    }

    // Override Base Profile Rule Dialog
    editingBaseRule?.let { baseRule ->
        BaseRuleOverrideDialog(
            rule = baseRule,
            primaryProxyTarget = primaryProxyTarget,
            proxyGroupNames = proxyGroupNames,
            onSave = { newTarget, enabled ->
                onOverrideBaseRule(baseRule, newTarget, enabled)
            },
            onDismiss = { editingBaseRule = null },
        )
    }

    // Per-App Split Tunneling Picker Modal
    if (showAppsDialog) {
        SplitTunnelAppsDialog(
            splitMode = state.settings.splitTunnelMode,
            selectedPackages = state.settings.splitTunnelPackages,
            installedApps = state.installedApps,
            loadingInstalledApps = state.loadingInstalledApps,
            onApplyPackages = onApplySplitPackages,
            onReloadApps = onLoadInstalledApps,
            onDismiss = { showAppsDialog = false },
        )
    }
}

@Composable
private fun RulesScreenContent(
    slice: RulesUiSlice,
    mergedProfileRules: List<VisualRuleItem>,
    onSelectMode: (RoutingMode) -> Unit,
    onTogglePreset: (presetId: String, rules: List<Triple<String, String, String>>) -> Unit,
    onSetSplitMode: (SplitTunnelMode) -> Unit,
    onLoadInstalledApps: () -> Unit,
    onToggleRule: (String) -> Unit,
    onEditRule: (CustomRuleItem) -> Unit,
    onRemoveRule: (String) -> Unit,
    onToggleBaseRule: (VisualRuleItem) -> Unit,
    onEditBaseRule: (VisualRuleItem) -> Unit,
    onOpenAddSiteDialog: () -> Unit,
    onOpenAppsDialog: () -> Unit,
) {
    val c = LocalQzyriumColors.current
    val deviceClass = LocalDeviceClass.current
    val isTv = deviceClass == UiDeviceClass.TV
    val isPhone = deviceClass == UiDeviceClass.PHONE

    var activeTab by remember { mutableIntStateOf(0) } // 0 = Smart, 1 = Active Profile Rules
    var liveSearch by remember { mutableStateOf("") }

    val customRules = slice.activeProfile?.customRules.orEmpty()
    val userSiteRules = remember(customRules) {
        customRules.filter { !it.id.startsWith("preset:") && it.sourceRule.isNullOrBlank() && !it.isDeleted }
    }
    val profileRuleCount = remember(mergedProfileRules, slice.liveRules) {
        val baseCount = mergedProfileRules.count { !it.isCustom && !it.sourceRule.isNullOrBlank() }
        if (baseCount > 0) baseCount else slice.liveRules.size
    }
    val activePresetIds = remember(customRules) {
        customRules
            .filter { it.id.startsWith("preset:") && it.enabled }
            .mapNotNull { it.id.split(':').getOrNull(1) }
            .toSet()
    }

    val primaryProxyTarget = remember(slice.proxyGroups, slice.routingMode) {
        slice.proxyGroups.primaryProxyTarget(slice.routingMode)
    }

    val splitMode = slice.splitTunnelMode
    val selectedPkgCount = slice.splitTunnelPackages.size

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
                    resStr(R.string.rules_smart_rules),
                    resStr(R.string.rules_profile, profileRuleCount),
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
                val presetsLabel = resPlural(R.plurals.rules_presets_count, activePresetIds.size, activePresetIds.size)
                val sitesLabel = resPlural(R.plurals.rules_sites_count, userSiteRules.size, userSiteRules.size)
                SectionTitle(
                    title = resStr(R.string.proxies_rules),
                    subtitle = "$presetsLabel · $sitesLabel",
                    modifier = Modifier.weight(1f).padding(end = 16.dp),
                )
                QzyriumSegmentedControl(
                    options = listOf(
                        resStr(R.string.rules_smart),
                        resStr(R.string.rules_profile_2, profileRuleCount),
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
                verticalArrangement = Arrangement.spacedBy(0.dp),
            ) {
                // 1. Routing Mode — clean segmented control directly on canvas (no outer box!)
                item(key = "routing_mode", contentType = "routing-mode") {
                    Column(
                        modifier = Modifier.padding(bottom = 18.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        QzyriumSectionLabel(title = resStr(R.string.rules_routing_mode))
                        QzyriumSegmentedControl(
                            options = listOf(
                                resStr(R.string.proxies_rules),
                                resStr(R.string.rules_global),
                                resStr(R.string.dashboard_tv_layout_direct),
                            ),
                            selectedIndex = when (slice.routingMode) {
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
                            text = when (slice.routingMode) {
                                RoutingMode.RULE -> resStr(R.string.rules_traffic_follows_profile_rules_presets_and)
                                RoutingMode.GLOBAL -> resStr(R.string.rules_all_device_traffic_is_routed_through)
                                RoutingMode.DIRECT -> resStr(R.string.rules_all_traffic_connects_directly_bypassing_vp)
                            },
                            fontSize = 14.sp,
                            color = c.mutedForeground,
                            modifier = Modifier.padding(horizontal = 4.dp),
                        )
                    }
                }

                // 2. Per-App Split Tunneling — clean segmented control + quiet action link
                item(key = "app_routing", contentType = "app-routing") {
                    Column(
                        modifier = Modifier.padding(bottom = 18.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        QzyriumSectionLabel(
                            title = resStr(R.string.rules_per_app_routing),
                            trailing = if (splitMode != SplitTunnelMode.DISABLED) {
                                {
                                    QzyriumFocusableChip(
                                        label = resStr(R.string.rules_pick, selectedPkgCount),
                                        active = true,
                                        ghost = true,
                                        onClick = {
                                            if (slice.installedApps.isEmpty()) {
                                                onLoadInstalledApps()
                                            }
                                            onOpenAppsDialog()
                                        },
                                    )
                                }
                            } else {
                                null
                            },
                        )
                        SplitTunnelModeSelector(
                            mode = splitMode,
                            onSelect = onSetSplitMode,
                            segmented = true,
                        )
                        Text(
                            text = when (splitMode) {
                                SplitTunnelMode.DISABLED -> resStr(R.string.rules_all_apps_use_the_vpn_connection)
                                SplitTunnelMode.BYPASS_SELECTED -> resStr(R.string.rules_selected_apps_bypass_the_vpn_and)
                                SplitTunnelMode.PROXY_ONLY_SELECTED -> resStr(R.string.rules_only_selected_apps_are_routed_through)
                            },
                            fontSize = 13.sp,
                            color = c.mutedForeground,
                            modifier = Modifier.padding(horizontal = 4.dp),
                        )
                    }
                }

                // 3. Quick Presets — ONE unified grouped surface (2 grouped columns on TV/Tablet)
                item(key = "presets_group", contentType = "presets-group") {
                    Column(
                        modifier = Modifier.padding(bottom = 18.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        QzyriumSectionLabel(title = resStr(R.string.rules_quick_presets))
                        if (isPhone) {
                            PresetColumnCard(
                                presets = MOBILE_TV_PRESETS,
                                activePresetIds = activePresetIds,
                                primaryProxyTarget = primaryProxyTarget,
                                onTogglePreset = onTogglePreset,
                            )
                        } else {
                            val half = (MOBILE_TV_PRESETS.size + 1) / 2
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.spacedBy(12.dp),
                                verticalAlignment = Alignment.Top,
                            ) {
                                PresetColumnCard(
                                    presets = MOBILE_TV_PRESETS.take(half),
                                    activePresetIds = activePresetIds,
                                    primaryProxyTarget = primaryProxyTarget,
                                    onTogglePreset = onTogglePreset,
                                    modifier = Modifier.weight(1f),
                                )
                                PresetColumnCard(
                                    presets = MOBILE_TV_PRESETS.drop(half),
                                    activePresetIds = activePresetIds,
                                    primaryProxyTarget = primaryProxyTarget,
                                    onTogglePreset = onTogglePreset,
                                    modifier = Modifier.weight(1f),
                                )
                            }
                        }
                    }
                }

                // 4. Custom Sites — lazy virtualized rows with quiet header action
                item(key = "custom_sites_header", contentType = "custom-sites-header") {
                    Column(
                        modifier = Modifier.padding(bottom = 8.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        QzyriumSectionLabel(
                            title = resStr(R.string.rules_custom_sites, userSiteRules.size),
                            trailing = {
                                QzyriumFocusableChip(
                                    label = resStr(R.string.common_add),
                                    icon = Icons.Rounded.Add,
                                    active = true,
                                    ghost = true,
                                    onClick = onOpenAddSiteDialog,
                                )
                            },
                        )
                        if (userSiteRules.isEmpty()) {
                            Text(
                                text = resStr(R.string.rules_tap_add_to_route_any_domain),
                                fontSize = 14.sp,
                                color = c.mutedForeground,
                                modifier = Modifier.padding(horizontal = 4.dp),
                            )
                        }
                    }
                }

                items(
                    items = userSiteRules,
                    key = { it.id },
                    contentType = { "custom-site-row" },
                ) { item ->
                    QzyriumGroupedSurface(
                        modifier = Modifier.padding(bottom = 6.dp),
                        cornerRadius = 12.dp,
                    ) {
                        CustomSiteListRow(
                            item = item,
                            isRu = slice.isRu,
                            onToggle = { onToggleRule(item.id) },
                            onEdit = { onEditRule(item) },
                            onRemove = { onRemoveRule(item.id) },
                        )
                    }
                }
            }
        } else {
            LiveRulesInspectorTab(
                mergedRules = mergedProfileRules,
                liveRules = slice.liveRules,
                liveSearch = liveSearch,
                onLiveSearchChange = { liveSearch = it },
                onToggleBaseRule = onToggleBaseRule,
                onEditBaseRule = onEditBaseRule,
                isTv = isTv,
            )
        }
    }
}

@Composable
private fun PresetColumnCard(
    presets: List<RoutingPresetSpec>,
    activePresetIds: Set<String>,
    primaryProxyTarget: String,
    onTogglePreset: (presetId: String, rules: List<Triple<String, String, String>>) -> Unit,
    modifier: Modifier = Modifier,
) {
    QzyriumGroupedSurface(modifier = modifier) {
        Column(
            modifier = Modifier.padding(vertical = 4.dp),
            verticalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            presets.forEach { preset ->
                PresetListRow(
                    preset = preset,
                    enabled = preset.id in activePresetIds,
                    onToggle = { onTogglePreset(preset.id, preset.buildRules(primaryProxyTarget)) },
                )
            }
        }
    }
}
