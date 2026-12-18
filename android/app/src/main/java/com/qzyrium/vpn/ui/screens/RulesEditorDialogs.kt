package com.qzyrium.vpn.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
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
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.qzyrium.vpn.NativeCore
import com.qzyrium.vpn.data.InstalledAppItem
import com.qzyrium.vpn.data.SplitTunnelMode
import com.qzyrium.vpn.ui.QzyriumUiState
import com.qzyrium.vpn.ui.components.DesktopSwitch
import com.qzyrium.vpn.ui.components.DesktopTextField
import com.qzyrium.vpn.ui.components.QzyriumModalDialog
import com.qzyrium.vpn.ui.components.QzyriumSearchBar
import com.qzyrium.vpn.ui.components.QzyriumSectionLabel
import com.qzyrium.vpn.ui.components.QzyriumSegmentedControl
import com.qzyrium.vpn.ui.components.dpadClickable
import com.qzyrium.vpn.ui.theme.LocalDeviceClass
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.UiDeviceClass
import com.qzyrium.vpn.ui.theme.mixColor
import com.qzyrium.vpn.ui.theme.tr

@Composable
internal fun AddSiteRuleDialog(
    state: QzyriumUiState,
    primaryProxyTarget: String,
    siteInput: String,
    siteError: String?,
    siteAction: RuleActionChoice,
    onSiteInputChange: (String) -> Unit,
    onSiteErrorChange: (String?) -> Unit,
    onSiteActionChange: (RuleActionChoice) -> Unit,
    onAddRule: (action: String, ruleType: String, payload: String, target: String) -> Boolean,
    onDismiss: () -> Unit,
) {
    val c = LocalQzyriumColors.current
    val emptyMsg = tr("Введите домен или IP/подсеть", "Enter a domain or IP/CIDR")
    val invalidMsg = tr("Некорректное значение правила", "Invalid domain or IP/CIDR")
    val noProfileMsg = tr("Сначала добавьте профиль подписки", "Add a subscription profile first")

    QzyriumModalDialog(
        title = tr("Добавить сайт", "Add Site Rule"),
        onDismiss = onDismiss,
        primaryActionLabel = tr("Сохранить", "Save"),
        onPrimaryAction = {
            val (ruleType, cleanedPayload) = parseSimpleDomainOrIp(siteInput)
            if (cleanedPayload.isBlank()) {
                onSiteErrorChange(emptyMsg)
            } else if (state.activeProfile == null) {
                onSiteErrorChange(noProfileMsg)
            } else {
                val target = when (siteAction) {
                    RuleActionChoice.VPN -> primaryProxyTarget
                    RuleActionChoice.DIRECT -> "DIRECT"
                    RuleActionChoice.BLOCK -> "REJECT"
                }
                if (onAddRule("prepend", ruleType, cleanedPayload, target)) {
                    onDismiss()
                } else {
                    val (_, nativeErr) = NativeCore.safeValidateRule(ruleType, cleanedPayload)
                    val isRu = state.settings.language.equals("ru", ignoreCase = true)
                    onSiteErrorChange(nativeErr?.let { NativeCore.localizeCoreError(it, isRu) } ?: invalidMsg)
                }
            }
        },
    ) {
        DesktopTextField(
            value = siteInput,
            onValueChange = {
                onSiteInputChange(it)
                onSiteErrorChange(null)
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
                onSiteActionChange(
                    when (idx) {
                        0 -> RuleActionChoice.VPN
                        1 -> RuleActionChoice.DIRECT
                        else -> RuleActionChoice.BLOCK
                    },
                )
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
    LaunchedEffect(state.installedApps.isEmpty()) {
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
            compareByDescending<InstalledAppItem> {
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
