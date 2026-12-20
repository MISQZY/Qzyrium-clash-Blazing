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
import com.qzyrium.vpn.ui.theme.tr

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

    val emptyMsg = tr("Введите значение правила", "Enter a rule value")
    val invalidMsg = tr("Некорректное значение правила", "Invalid rule value")
    val noProfileMsg = tr("Сначала добавьте профиль подписки", "Add a subscription profile first")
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
            tr("Редактировать правило", "Edit Rule")
        } else {
            tr("Добавить правило", "Add Rule")
        },
        onDismiss = onDismiss,
        primaryActionLabel = tr("Сохранить", "Save"),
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
        QzyriumSectionLabel(title = tr("ТИП ПРАВИЛА", "RULE TYPE"))
        LazyRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            items(availableTypes, key = { it }) { rt ->
                QzyriumFocusableChip(
                    label = if (rt == "AUTO") tr("Авто", "Auto") else rt,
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
                label = tr("Значение правила", "Rule payload"),
                placeholder = placeholderText,
                monospace = true,
                modifier = Modifier.fillMaxWidth(),
            )
        }

        siteError?.let { err ->
            Text(text = err, fontSize = 14.sp, color = c.destructive)
        }

        QzyriumSectionLabel(title = tr("ЦЕЛЕВАЯ ГРУППА / ДЕЙСТВИЕ", "TARGET GROUP / ACTION"))
        LazyRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            items(targetOptions, key = { it }) { target ->
                val accent = when (target.uppercase()) {
                    "DIRECT" -> c.success
                    "REJECT", "REJECT-DROP" -> c.destructive
                    else -> c.primary
                }
                val label = when (target.uppercase()) {
                    "DIRECT" -> tr("DIRECT (Напрямую)", "DIRECT")
                    "REJECT" -> tr("REJECT (Блок)", "REJECT")
                    else -> target
                }
                QzyriumFocusableChip(
                    label = label,
                    active = selectedTarget.equals(target, ignoreCase = true),
                    accentColor = accent,
                    onClick = { selectedTarget = target },
                )
            }
        }

        QzyriumSectionLabel(title = tr("ПОЗИЦИЯ", "POSITION"))
        QzyriumSegmentedControl(
            options = listOf(
                tr("Сверху (приоритет)", "Top (priority)"),
                tr("Снизу (перед MATCH)", "Bottom (before MATCH)"),
            ),
            selectedIndex = if (selectedPosition == "bottom") 1 else 0,
            onSelect = { idx -> selectedPosition = if (idx == 1) "bottom" else "top" },
            accentSelected = true,
        )

        if (selectedType == "AUTO" || selectedType == "DOMAIN-SUFFIX") {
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
        title = tr("Переопределить правило профиля", "Override Base Rule"),
        onDismiss = onDismiss,
        primaryActionLabel = tr("Применить", "Apply"),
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
            title = tr("Правило активно", "Rule enabled"),
            description = tr(
                "Отключённые правила пропускаются при сборке конфига",
                "Disabled rules are excluded when building the active config",
            ),
            checked = enabled,
            onToggle = { enabled = !enabled },
            horizontalPadding = 4.dp,
            verticalPadding = 4.dp,
        )

        QzyriumSectionLabel(title = tr("ЦЕЛЕВАЯ ГРУППА", "TARGET GROUP"))
        LazyRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            items(targetOptions, key = { it }) { target ->
                val accent = when (target.uppercase()) {
                    "DIRECT" -> c.success
                    "REJECT", "REJECT-DROP" -> c.destructive
                    else -> c.primary
                }
                QzyriumFocusableChip(
                    label = target,
                    active = selectedTarget.equals(target, ignoreCase = true),
                    accentColor = accent,
                    onClick = { selectedTarget = target },
                )
            }
        }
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
    onTogglePackage: (String) -> Unit,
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
    // Snapshot initial selection order on open so toggling checkboxes never jumps rows mid-interaction.
    val initialSelected = remember { selectedPackages }
    // Snapshot selection when switching into the SELECTED tab so unchecked rows stay visible
    // during the current visit and can be re-checked cleanly.
    var tabSelected by remember { mutableStateOf(selectedPackages) }

    // Automatically reload if list was evicted by onTrimMemory while dialog remained open
    LaunchedEffect(installedApps.isEmpty()) {
        if (installedApps.isEmpty() && !loadingInstalledApps) {
            onReloadApps()
        }
    }

    val visibleApps = remember(installedApps, appSearch, activeFilter, selectedPackages, initialSelected, tabSelected) {
        filterSplitTunnelApps(
            installedApps = installedApps,
            query = appSearch,
            filter = activeFilter,
            selectedPackages = selectedPackages,
            initialSelected = initialSelected,
            tabSelected = tabSelected,
        )
    }

    val stalePackages = remember(installedApps, selectedPackages) {
        findStaleSplitTunnelPackages(installedApps, selectedPackages)
    }

    val visibleStaleInSelected = remember(installedApps, selectedPackages, tabSelected, activeFilter, appSearch) {
        if (activeFilter != SplitAppFilter.SELECTED || installedApps.isEmpty()) {
            emptyList()
        } else {
            val installedSet = installedApps.mapTo(HashSet(installedApps.size)) { it.packageName }
            val q = appSearch.trim().lowercase()
            (selectedPackages + tabSelected)
                .filter { pkg -> pkg !in installedSet && (q.isEmpty() || pkg.lowercase().contains(q)) }
                .sorted()
        }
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
        val filterChips = listOf(
            SplitAppFilter.USER to tr("Пользовательские", "User"),
            SplitAppFilter.ALL to tr("Все", "All"),
            SplitAppFilter.SELECTED to "${tr("Выбранные", "Selected")} (${selectedPackages.size})",
            SplitAppFilter.SYSTEM to tr("Системные", "System"),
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
                            tabSelected = selectedPackages
                        }
                        activeFilter = chipFilter
                    },
                )
            }
        }

        if (stalePackages.isNotEmpty()) {
            QzyriumFocusableChip(
                label = tr(
                    "Очистить удалённые (${stalePackages.size})",
                    "Clear ${stalePackages.size} uninstalled",
                ),
                active = false,
                accentColor = c.destructive,
                onClick = {
                    stalePackages.forEach(onTogglePackage)
                },
            )
        }

        if (loadingInstalledApps && installedApps.isEmpty()) {
            Text(
                text = tr("Список приложений загружается…", "Loading installed apps…"),
                fontSize = 14.sp,
                color = c.mutedForeground,
            )
        } else if (visibleApps.isEmpty() && visibleStaleInSelected.isEmpty()) {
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
                    val checked = app.packageName in selectedPackages
                    Row(
                        modifier = Modifier
                            .tvFocusableListRow(
                                onClick = { onTogglePackage(app.packageName) },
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
                    val checked = pkg in selectedPackages
                    Row(
                        modifier = Modifier
                            .tvFocusableListRow(
                                onClick = { onTogglePackage(pkg) },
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
                                text = tr("Удалено с устройства", "Uninstalled"),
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
