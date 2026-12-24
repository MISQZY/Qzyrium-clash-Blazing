package com.qzyrium.vpn.ui.screens

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.qzyrium.vpn.NativeCore
import com.qzyrium.vpn.data.CustomRuleItem
import com.qzyrium.vpn.data.InstalledAppItem
import com.qzyrium.vpn.data.SplitTunnelMode
import com.qzyrium.vpn.data.VisualRuleItem
import com.qzyrium.vpn.ui.components.DesktopTextField
import com.qzyrium.vpn.ui.components.QzyriumFocusableChip
import com.qzyrium.vpn.ui.components.QzyriumModalDialog
import com.qzyrium.vpn.ui.components.QzyriumSearchBar
import com.qzyrium.vpn.ui.components.QzyriumSectionLabel
import com.qzyrium.vpn.ui.components.QzyriumSegmentedControl
import com.qzyrium.vpn.ui.components.QzyriumToggleRow
import com.qzyrium.vpn.ui.components.tvFocusableListRow
import com.qzyrium.vpn.ui.theme.LocalDeviceClass
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.UiDeviceClass
import com.qzyrium.vpn.R
import com.qzyrium.vpn.ui.theme.resStr

private val RULE_TYPE_CHOICES = listOf(
    "AUTO",
    "DOMAIN-SUFFIX",
    "DOMAIN",
    "DOMAIN-KEYWORD",
    "DOMAIN-REGEX",
    "IP-CIDR",
    "IP-CIDR6",
    "GEOIP",
    "GEOSITE",
    "DST-PORT",
    "PROCESS-NAME",
    "RULE-SET",
    "MATCH",
)

private fun buildRuleTargets(
    primaryProxyTarget: String,
    groupNames: List<String>,
    currentTarget: String? = null,
): List<String> = buildList {
    add("DIRECT")
    add("REJECT")
    add("REJECT-DROP")
    if (primaryProxyTarget.isNotBlank() && primaryProxyTarget !in this) {
        add(primaryProxyTarget)
    }
    for (g in groupNames) {
        val name = g.trim()
        if (name.isNotEmpty() && name !in this) add(name)
    }
    val cur = currentTarget?.trim().orEmpty()
    if (cur.isNotEmpty() && cur !in this) add(cur)
}

@Composable
internal fun AddSiteRuleDialog(
    hasActiveProfile: Boolean,
    isRu: Boolean,
    primaryProxyTarget: String,
    proxyGroupNames: List<String>,
    editingRule: CustomRuleItem? = null,
    onAddRule: (action: String, ruleType: String, payload: String, target: String) -> Boolean,
    onUpdateRule: (ruleId: String, ruleType: String, payload: String, target: String, position: String) -> Boolean,
    onDismiss: () -> Unit,
) {
    val c = LocalQzyriumColors.current
    val isEditing = editingRule != null
    val initialType = editingRule?.type?.uppercase()?.takeIf { it.isNotBlank() } ?: "AUTO"
    val initialTarget = editingRule?.proxy?.takeIf { it.isNotBlank() } ?: "DIRECT"
    val initialPosition = if (editingRule?.position.equals("bottom", ignoreCase = true)) "bottom" else "top"

    var selectedType by remember(editingRule?.id) { mutableStateOf(initialType) }
    var payloadInput by remember(editingRule?.id) { mutableStateOf(editingRule?.payload.orEmpty()) }
    var selectedTarget by remember(editingRule?.id) { mutableStateOf(initialTarget) }
    var selectedPosition by remember(editingRule?.id) { mutableStateOf(initialPosition) }
    var siteError by remember(editingRule?.id) { mutableStateOf<String?>(null) }

    val availableTypes = remember(isEditing, initialType) {
        val base = if (isEditing) RULE_TYPE_CHOICES.filterNot { it == "AUTO" } else RULE_TYPE_CHOICES
        if (initialType !in base && initialType != "AUTO") listOf(initialType) + base else base
    }
    val targetOptions = remember(primaryProxyTarget, proxyGroupNames, initialTarget) {
        buildRuleTargets(primaryProxyTarget, proxyGroupNames, initialTarget)
    }

    val emptyMsg = resStr(R.string.rules_editor_enter_a_rule_value)
    val invalidMsg = resStr(R.string.rules_editor_invalid_rule_value)
    val noProfileMsg = resStr(R.string.rules_editor_add_a_subscription_profile_first)
    val isMatch = selectedType == "MATCH"

    val placeholderText = when (selectedType) {
        "DOMAIN" -> "www.example.com"
        "DOMAIN-SUFFIX" -> "example.com"
        "DOMAIN-KEYWORD" -> "google"
        "DOMAIN-REGEX" -> "^.*\\.example\\.com$"
        "IP-CIDR" -> "192.168.1.0/24"
        "IP-CIDR6" -> "2001:db8::/32"
        "GEOIP" -> "RU / LAN / US"
        "GEOSITE" -> "youtube / openai"
        "DST-PORT" -> "443 / 8000-9000"
        "PROCESS-NAME" -> "com.example.app"
        "RULE-SET" -> "provider-name"
        "MATCH" -> ""
        else -> "example.com / 192.168.1.0/24"
    }

    QzyriumModalDialog(
        title = if (isEditing) {
            resStr(R.string.rules_editor_edit_rule)
        } else {
            resStr(R.string.rules_editor_add_rule)
        },
        onDismiss = onDismiss,
        primaryActionLabel = resStr(R.string.common_save),
        onPrimaryAction = {
            if (!hasActiveProfile) {
                siteError = noProfileMsg
                return@QzyriumModalDialog
            }
            val (resolvedType, resolvedPayload) = if (selectedType == "AUTO") {
                classifyHostToRule(payloadInput)
            } else if (selectedType == "MATCH") {
                "MATCH" to ""
            } else {
                selectedType to payloadInput.trim()
            }
            if (resolvedType != "MATCH" && resolvedPayload.isBlank()) {
                siteError = emptyMsg
                return@QzyriumModalDialog
            }
            val (valid, nativeErr) = NativeCore.safeValidateRule(resolvedType, resolvedPayload)
            if (!valid) {
                siteError = nativeErr?.let { NativeCore.localizeCoreError(it, isRu) } ?: invalidMsg
                return@QzyriumModalDialog
            }
            val ok = if (editingRule != null) {
                onUpdateRule(editingRule.id, resolvedType, resolvedPayload, selectedTarget, selectedPosition)
            } else {
                val action = if (selectedPosition == "bottom") "append" else "prepend"
                onAddRule(action, resolvedType, resolvedPayload, selectedTarget)
            }
            if (ok) {
                onDismiss()
            } else {
                siteError = invalidMsg
            }
        },
        maxWidth = 520.dp,
    ) {
        QzyriumSectionLabel(title = resStr(R.string.rules_editor_rule_type))
        LazyRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            items(availableTypes, key = { it }) { rt ->
                QzyriumFocusableChip(
                    label = if (rt == "AUTO") resStr(R.string.rules_editor_auto) else rt,
                    active = selectedType == rt,
                    onClick = {
                        selectedType = rt
                        siteError = null
                    },
                )
            }
        }

        if (!isMatch) {
            DesktopTextField(
                value = payloadInput,
                onValueChange = {
                    payloadInput = it
                    siteError = null
                },
                label = resStr(R.string.rules_editor_rule_payload),
                placeholder = placeholderText,
                monospace = true,
                modifier = Modifier.fillMaxWidth(),
            )
        }

        siteError?.let { err ->
            Text(text = err, fontSize = 14.sp, color = c.destructive)
        }

        QzyriumSectionLabel(title = resStr(R.string.rules_editor_target_group_action))
        RuleTargetChipRow(
            targets = targetOptions,
            selectedTarget = selectedTarget,
            onSelect = { selectedTarget = it },
            localizeBuiltins = true,
        )

        QzyriumSectionLabel(title = resStr(R.string.rules_editor_position))
        QzyriumSegmentedControl(
            options = listOf(
                resStr(R.string.rules_editor_top_priority),
                resStr(R.string.rules_editor_bottom_before_match),
            ),
            selectedIndex = if (selectedPosition == "bottom") 1 else 0,
            onSelect = { idx -> selectedPosition = if (idx == 1) "bottom" else "top" },
            accentSelected = true,
        )

        if (selectedType == "AUTO" || selectedType == "DOMAIN-SUFFIX") {
            Text(
                text = resStr(R.string.rules_editor_subdomains_are_matched_automatically_e_g),
                fontSize = 13.sp,
                color = c.mutedForeground,
            )
        }
    }
}

@Composable
internal fun BaseRuleOverrideDialog(
    rule: VisualRuleItem,
    primaryProxyTarget: String,
    proxyGroupNames: List<String>,
    onSave: (newTarget: String, enabled: Boolean) -> Unit,
    onDismiss: () -> Unit,
) {
    val c = LocalQzyriumColors.current
    var selectedTarget by remember(rule.id, rule.sourceRule, rule.sourceOccurrence) {
        mutableStateOf(rule.proxy.ifBlank { primaryProxyTarget })
    }
    var enabled by remember(rule.id, rule.sourceRule, rule.sourceOccurrence) {
        mutableStateOf(!rule.isDeleted && rule.enabled)
    }
    val targetOptions = remember(primaryProxyTarget, proxyGroupNames, rule.proxy) {
        buildRuleTargets(primaryProxyTarget, proxyGroupNames, rule.proxy)
    }

    QzyriumModalDialog(
        title = resStr(R.string.rules_editor_override_base_rule),
        onDismiss = onDismiss,
        primaryActionLabel = resStr(R.string.common_apply),
        onPrimaryAction = {
            onSave(selectedTarget, enabled)
            onDismiss()
        },
        maxWidth = 500.dp,
    ) {
        Text(
            text = buildString {
                append(rule.ruleType)
                if (rule.payload.isNotBlank()) append(", ${rule.payload}")
            },
            fontFamily = FontFamily.Monospace,
            fontSize = 15.sp,
            fontWeight = FontWeight.SemiBold,
            color = c.primary,
        )

        QzyriumToggleRow(
            title = resStr(R.string.rules_editor_rule_enabled),
            description = resStr(R.string.rules_editor_disabled_rules_are_excluded_when_building),
            checked = enabled,
            onToggle = { enabled = !enabled },
            horizontalPadding = 4.dp,
            verticalPadding = 4.dp,
        )

        QzyriumSectionLabel(title = resStr(R.string.rules_editor_target_group))
        RuleTargetChipRow(
            targets = targetOptions,
            selectedTarget = selectedTarget,
            onSelect = { selectedTarget = it },
            localizeBuiltins = true,
        )
    }
}

internal enum class SplitAppFilter {
    USER,
    ALL,
    SELECTED,
    SYSTEM,
}

internal fun findStaleSplitTunnelPackages(
    installedApps: List<InstalledAppItem>,
    selectedPackages: Set<String>,
): List<String> {
    if (installedApps.isEmpty() || selectedPackages.isEmpty()) return emptyList()
    val installedSet = installedApps.mapTo(HashSet(installedApps.size)) { it.packageName }
    return selectedPackages.filter { it !in installedSet }.sorted()
}

internal fun filterSplitTunnelApps(
    installedApps: List<InstalledAppItem>,
    query: String,
    filter: SplitAppFilter,
    selectedPackages: Set<String>,
    initialSelected: Set<String>,
    tabSelected: Set<String> = selectedPackages,
): List<InstalledAppItem> {
    val q = query.trim().lowercase()
    val filtered = installedApps.filter { app ->
        val queryOk = q.isEmpty() ||
            app.label.lowercase().contains(q) ||
            app.packageName.lowercase().contains(q)
        if (!queryOk) return@filter false
        when (filter) {
            SplitAppFilter.ALL -> true
            SplitAppFilter.USER -> q.isNotEmpty() ||
                !app.isSystem ||
                app.packageName in initialSelected ||
                app.packageName in selectedPackages
            SplitAppFilter.SYSTEM -> app.isSystem
            SplitAppFilter.SELECTED -> app.packageName in selectedPackages ||
                app.packageName in tabSelected
        }
    }
    return filtered.sortedWith(
        compareByDescending<InstalledAppItem> {
            it.packageName in initialSelected
        }.thenBy { it.label.lowercase() },
    )
}

@Composable
fun SplitTunnelAppsDialog(
    splitMode: SplitTunnelMode,
    selectedPackages: Set<String>,
    installedApps: List<InstalledAppItem>,
    loadingInstalledApps: Boolean,
    onApplyPackages: (Set<String>) -> Unit,
    onDismiss: () -> Unit,
    onReloadApps: () -> Unit = {},
) {
    val c = LocalQzyriumColors.current
    val isTv = LocalDeviceClass.current == UiDeviceClass.TV
    var appSearch by remember { mutableStateOf("") }
    // Default to ALL on Android TV so preinstalled streaming apps (YouTube, Netflix, etc.) are selectable immediately.
    var activeFilter by remember(isTv) {
        mutableStateOf(if (isTv) SplitAppFilter.ALL else SplitAppFilter.USER)
    }
    // Keep edits in a local draft so toggling multiple apps produces a single VPN reload on Apply.
    var draftSelected by remember { mutableStateOf(selectedPackages) }
    // Snapshot initial selection order on open so toggling checkboxes never jumps rows mid-interaction.
    val initialSelected = remember { selectedPackages }
    // Snapshot selection when switching into the SELECTED tab so unchecked rows stay visible
    // during the current visit and can be re-checked cleanly.
    var tabSelected by remember { mutableStateOf(selectedPackages) }

    val toggleDraftPackage: (String) -> Unit = { pkg ->
        draftSelected = if (pkg in draftSelected) {
            draftSelected - pkg
        } else {
            draftSelected + pkg
        }
    }

    // One-shot load guard if list was empty on open
    var didRequestReload by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        if (!didRequestReload && installedApps.isEmpty() && !loadingInstalledApps) {
            didRequestReload = true
            onReloadApps()
        }
    }

    val visibleApps = remember(installedApps, appSearch, activeFilter, draftSelected, initialSelected, tabSelected) {
        filterSplitTunnelApps(
            installedApps = installedApps,
            query = appSearch,
            filter = activeFilter,
            selectedPackages = draftSelected,
            initialSelected = initialSelected,
            tabSelected = tabSelected,
        )
    }

    val stalePackages = remember(installedApps, draftSelected) {
        findStaleSplitTunnelPackages(installedApps, draftSelected)
    }

    val visibleStaleInSelected = remember(installedApps, draftSelected, tabSelected, activeFilter, appSearch) {
        if (activeFilter != SplitAppFilter.SELECTED || installedApps.isEmpty()) {
            emptyList()
        } else {
            val installedSet = installedApps.mapTo(HashSet(installedApps.size)) { it.packageName }
            val q = appSearch.trim().lowercase()
            (draftSelected + tabSelected)
                .filter { pkg -> pkg !in installedSet && (q.isEmpty() || pkg.lowercase().contains(q)) }
                .sorted()
        }
    }

    QzyriumModalDialog(
        title = if (splitMode == SplitTunnelMode.BYPASS_SELECTED) {
            resStr(R.string.rules_editor_bypass_apps)
        } else {
            resStr(R.string.rules_editor_vpn_only_apps)
        },
        onDismiss = onDismiss,
        primaryActionLabel = resStr(R.string.common_apply),
        onPrimaryAction = {
            onApplyPackages(draftSelected)
            onDismiss()
        },
        maxWidth = 520.dp,
        scrollable = false,
    ) {
        if (!isTv) {
            QzyriumSearchBar(
                value = appSearch,
                onValueChange = { appSearch = it },
                placeholder = resStr(R.string.rules_editor_search_apps),
            )
        }
        val filterChips = listOf(
            SplitAppFilter.USER to resStr(R.string.rules_editor_user),
            SplitAppFilter.ALL to resStr(R.string.connections_all),
            SplitAppFilter.SELECTED to "${resStr(R.string.rules_selected)} (${draftSelected.size})",
            SplitAppFilter.SYSTEM to resStr(R.string.rules_editor_system),
        )
        LazyRow(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            items(filterChips, key = { it.first.name }) { (chipFilter, label) ->
                QzyriumFocusableChip(
                    label = label,
                    active = activeFilter == chipFilter,
                    onClick = {
                        if (chipFilter == SplitAppFilter.SELECTED) {
                            tabSelected = draftSelected
                        }
                        activeFilter = chipFilter
                    },
                )
            }
        }

        if (stalePackages.isNotEmpty()) {
            QzyriumFocusableChip(
                label = resStr(R.string.rules_editor_clear_uninstalled, stalePackages.size),
                active = false,
                accentColor = c.destructive,
                onClick = {
                    draftSelected = draftSelected - stalePackages.toSet()
                },
            )
        }

        if (loadingInstalledApps && installedApps.isEmpty()) {
            Text(
                text = resStr(R.string.rules_editor_loading_installed_apps),
                fontSize = 14.sp,
                color = c.mutedForeground,
            )
        } else if (visibleApps.isEmpty() && visibleStaleInSelected.isEmpty()) {
            Text(
                text = resStr(R.string.rules_editor_no_matching_apps_found),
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
                    val checked = app.packageName in draftSelected
                    Row(
                        modifier = Modifier
                            .tvFocusableListRow(
                                onClick = { toggleDraftPackage(app.packageName) },
                                cornerRadius = 8.dp,
                                baseColor = if (checked) c.primarySoft.copy(alpha = 0.55f) else Color.Transparent,
                                surfaceColor = c.popover,
                                focusedMixWeight = 0.16f,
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
                items(visibleStaleInSelected, key = { "stale:$it" }) { pkg ->
                    val checked = pkg in draftSelected
                    Row(
                        modifier = Modifier
                            .tvFocusableListRow(
                                onClick = { toggleDraftPackage(pkg) },
                                cornerRadius = 8.dp,
                                baseColor = if (checked) c.primarySoft.copy(alpha = 0.4f) else Color.Transparent,
                                surfaceColor = c.popover,
                                focusedMixWeight = 0.16f,
                            )
                            .padding(horizontal = 10.dp, vertical = 10.dp),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Column(modifier = Modifier.weight(1f).padding(end = 8.dp)) {
                            Text(
                                text = pkg,
                                fontSize = 14.sp,
                                fontFamily = FontFamily.Monospace,
                                fontWeight = if (checked) FontWeight.SemiBold else FontWeight.Medium,
                                color = if (checked) c.primary else c.mutedForeground,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Text(
                                text = resStr(R.string.rules_editor_uninstalled),
                                fontSize = 12.sp,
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
