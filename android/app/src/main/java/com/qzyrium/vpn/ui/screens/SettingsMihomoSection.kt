package com.qzyrium.vpn.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Code
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import android.os.Build
import com.qzyrium.vpn.BuildConfig
import com.qzyrium.vpn.NativeCore
import com.qzyrium.vpn.R
import com.qzyrium.vpn.core.ProfileAutoTestSummary
import com.qzyrium.vpn.data.AppSettings
import com.qzyrium.vpn.data.TunEngine
import com.qzyrium.vpn.data.TunStack
import com.qzyrium.vpn.data.VpnDiagnosticsSnapshot
import com.qzyrium.vpn.data.formatDuration
import com.qzyrium.vpn.data.sanitizeLogLevel
import com.qzyrium.vpn.ui.components.DesktopTextField
import com.qzyrium.vpn.ui.components.QzyriumBadge
import com.qzyrium.vpn.ui.components.QzyriumFocusableChip
import com.qzyrium.vpn.ui.components.QzyriumModalDialog
import com.qzyrium.vpn.ui.components.QzyriumToggleRow
import com.qzyrium.vpn.ui.theme.LocalIsRussian
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.tonalWellBg
import com.qzyrium.vpn.ui.theme.resStr

@Composable
internal fun SettingsMihomoCoreCard(
    settings: AppSettings,
    coreVersion: String,
    mihomoVersion: String?,
    hevAvailable: Boolean,
    vpnDiagnostics: VpnDiagnosticsSnapshot,
    manualDelayProbeCount: Long,
    autoTestSummary: ProfileAutoTestSummary,
    isTv: Boolean,
    expanded: Boolean,
    onToggleExpanded: () -> Unit,
    mixedPortText: String,
    ctrlPortText: String,
    delayUrlText: String,
    delayTimeoutText: String,
    uaText: String,
    onMixedPortTextChange: (String) -> Unit,
    onCtrlPortTextChange: (String) -> Unit,
    onDelayUrlTextChange: (String) -> Unit,
    onDelayTimeoutTextChange: (String) -> Unit,
    onUaTextChange: (String) -> Unit,
    onSetLogLevel: (String) -> Unit,
    onSetUriImportAutoGroup: (Boolean) -> Unit,
    onSetAutoTestIntervalSec: (Int) -> Unit,
    onSetAutoTestMaxNodes: (Int) -> Unit,
    onSetTunEngine: (TunEngine) -> Unit,
    onSetTunStack: (TunStack) -> Unit,
    onOpenConfigPreview: () -> Unit,
    onOpenTvPortsDialog: () -> Unit,
    onSaveNetworkPorts: (mixedPort: Int, ctrlPort: Int, delayUrl: String, userAgent: String, delayTimeoutMs: Int) -> Boolean,
) {
    val c = LocalQzyriumColors.current
    val s = settings
    val coreLabel = mihomoVersion?.takeIf { it.isNotBlank() }
        ?: "${resStr(R.string.settings_mihomo_vpn_core)} · ${if (hevAvailable) "hev-socks5" else "TUN"}"
    val currentLogLevel = sanitizeLogLevel(s.logLevel)
    val logLevelOptions = remember {
        listOf(
            "silent" to "Silent",
            "error" to "Error",
            "warning" to "Warning",
            "info" to "Info",
            "debug" to "Debug",
        )
    }

    CollapsibleSettingsGroupCard(
        iconRes = R.drawable.ic_tabler_cpu,
        title = resStr(R.string.settings_mihomo_core_amp_ports),
        summary = "Mixed :${s.mixedPort} · API :${s.controllerPort} · $currentLogLevel",
        expanded = expanded,
        onToggle = onToggleExpanded,
    ) {
        // Technical Core Info badge row (hidden until user expands this technical group)
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(10.dp))
                .background(tonalWellBg(c))
                .padding(horizontal = 12.dp, vertical = 10.dp),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(
                modifier = Modifier.weight(1f).padding(end = 8.dp),
                verticalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                Text(
                    text = coreLabel,
                    fontSize = 14.sp,
                    fontFamily = FontFamily.Monospace,
                    color = c.foreground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    text = "${resStr(R.string.settings_mihomo_core)} ${coreVersion.ifBlank { "…" }} · ${s.userAgent}",
                    fontSize = 12.sp,
                    fontFamily = FontFamily.Monospace,
                    color = c.mutedForeground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            QzyriumBadge(
                text = if (NativeCore.isLoaded) "JNI" else resStr(R.string.settings_mihomo_fallback),
                color = c.primary,
                backgroundColor = c.primarySoft,
            )
        }

        Spacer(Modifier.height(8.dp))

        // Anonymized power diagnostics: versions, ABI, active generator, AUTO summary, session counters.
        val abi = remember { Build.SUPPORTED_ABIS?.firstOrNull().orEmpty().ifBlank { "unknown" } }
        val autoIntervalLabel = autoTestSummary.minIntervalSec?.let { "${it}s" } ?: "off"
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(10.dp))
                .background(tonalWellBg(c))
                .padding(horizontal = 12.dp, vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            Text(
                text = "APK v${BuildConfig.VERSION_NAME} · ABI $abi",
                fontSize = 11.sp,
                fontFamily = FontFamily.Monospace,
                color = c.mutedForeground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                text = "Builder: ${if (NativeCore.isLoaded) "JNI" else "Fallback"} · Engine: ${vpnDiagnostics.activeTunEngine.ifBlank { s.tunEngine.name.lowercase() }} · HEV: ${if (hevAvailable) "on" else "off"} · Mihomo: ${mihomoVersion ?: "—"}",
                fontSize = 11.sp,
                fontFamily = FontFamily.Monospace,
                color = c.mutedForeground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                text = "AUTO: ${autoTestSummary.autoGroupCount} groups · ${autoTestSummary.candidateCount} candidates · min $autoIntervalLabel",
                fontSize = 11.sp,
                fontFamily = FontFamily.Monospace,
                color = c.mutedForeground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                text = "Session: starts=${vpnDiagnostics.coreStarts} · readyProbes=${vpnDiagnostics.readinessProbes} · reloads=${vpnDiagnostics.reloads} · pingProbes=$manualDelayProbeCount · monitor=${formatDuration(vpnDiagnostics.trafficMonitorActiveMs)}",
                fontSize = 11.sp,
                fontFamily = FontFamily.Monospace,
                color = c.mutedForeground,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
        }

        Spacer(Modifier.height(12.dp))

        DesktopSelectSettingRow(
            title = resStr(R.string.settings_mihomo_log_level),
            hint = resStr(R.string.settings_mihomo_core_log_verbosity_info_includes_connectio),
            selectedId = currentLogLevel,
            options = logLevelOptions,
            onSelect = onSetLogLevel,
        )

        Spacer(Modifier.height(10.dp))

        val isRuLocale = LocalIsRussian.current
        val tunEngineOptions = remember(isRuLocale) {
            listOf(
                "hev" to if (isRuLocale) "HEV (Стабильный)" else "HEV (Stable)",
                "direct" to if (isRuLocale) "Direct Mihomo TUN (Рекомендуемый)" else "Direct Mihomo TUN (Recommended)",
            )
        }
        DesktopSelectSettingRow(
            title = resStr(R.string.settings_mihomo_tun_engine),
            hint = resStr(R.string.settings_mihomo_direct_mihomo_tun_requires_a_mihomo),
            selectedId = if (s.tunEngine == TunEngine.MIHOMO_DIRECT) "direct" else "hev",
            options = tunEngineOptions,
            onSelect = { id ->
                onSetTunEngine(if (id == "direct") TunEngine.MIHOMO_DIRECT else TunEngine.HEV)
            },
        )

        if (s.tunEngine == TunEngine.MIHOMO_DIRECT) {
            Spacer(Modifier.height(8.dp))
            val tunStackOptions = remember(isRuLocale) {
                listOf(
                    TunStack.GVISOR.wireValue to if (isRuLocale) "gVisor (Рекомендуемый)" else "gVisor (Recommended)",
                    TunStack.MIXED.wireValue to if (isRuLocale) "Mixed (TCP ядро + UDP gVisor)" else "Mixed (System TCP + gVisor UDP)",
                    TunStack.SYSTEM.wireValue to if (isRuLocale) "System (Ядро ОС)" else "System (OS Kernel)",
                )
            }
            DesktopSelectSettingRow(
                title = resStr(R.string.settings_mihomo_direct_tun_stack),
                hint = resStr(R.string.settings_mihomo_gvisor_is_the_most_compatible_default),
                selectedId = s.tunStack.wireValue,
                options = tunStackOptions,
                onSelect = { id ->
                    val next = TunStack.entries.firstOrNull { it.wireValue == id } ?: TunStack.GVISOR
                    onSetTunStack(next)
                },
            )
        }

        Spacer(Modifier.height(10.dp))

        QzyriumToggleRow(
            title = resStr(R.string.settings_mihomo_create_auto_group_for_uri_imports),
            description = resStr(R.string.settings_mihomo_off_by_default_to_save_battery),
            checked = s.uriImportAutoGroup,
            onToggle = { onSetUriImportAutoGroup(!s.uriImportAutoGroup) },
        )

        Spacer(Modifier.height(8.dp))

        val intervalOptions = remember(isRuLocale) {
            listOf(
                "600" to if (isRuLocale) "10 мин" else "10 min",
                "1800" to if (isRuLocale) "30 мин" else "30 min",
                "3600" to if (isRuLocale) "60 мин" else "60 min",
            )
        }
        val normalizedInterval = when {
            s.autoTestIntervalSec >= 3600 -> "3600"
            s.autoTestIntervalSec >= 1800 -> "1800"
            else -> "600"
        }
        DesktopSelectSettingRow(
            title = resStr(R.string.settings_mihomo_auto_check_interval),
            hint = resStr(R.string.settings_mihomo_minimum_interval_for_lazy_url_test),
            selectedId = normalizedInterval,
            options = intervalOptions,
            onSelect = { raw -> raw.toIntOrNull()?.let(onSetAutoTestIntervalSec) },
        )

        Spacer(Modifier.height(8.dp))

        val maxNodesOptions = remember(isRuLocale) {
            listOf(
                "0" to if (isRuLocale) "Все" else "All",
                "8" to "8",
                "16" to "16",
                "32" to "32",
            )
        }
        val normalizedMaxNodes = when (s.autoTestMaxNodes) {
            8, 16, 32 -> s.autoTestMaxNodes.toString()
            else -> "0"
        }
        DesktopSelectSettingRow(
            title = resStr(R.string.settings_mihomo_auto_candidate_limit),
            hint = resStr(R.string.settings_mihomo_caps_inline_leaf_nodes_tested_by),
            selectedId = normalizedMaxNodes,
            options = maxNodesOptions,
            onSelect = { raw -> raw.toIntOrNull()?.let(onSetAutoTestMaxNodes) },
        )

        Spacer(Modifier.height(10.dp))

        if (isTv) {
            QzyriumFocusableChip(
                label = resStr(R.string.settings_mihomo_edit_ports_amp_parameters),
                active = false,
                onClick = onOpenTvPortsDialog,
                modifier = Modifier.fillMaxWidth(),
            )
            Spacer(Modifier.height(8.dp))
            QzyriumFocusableChip(
                label = resStr(R.string.settings_mihomo_rendered_config_preview),
                icon = Icons.Rounded.Code,
                active = false,
                onClick = onOpenConfigPreview,
                modifier = Modifier.fillMaxWidth(),
            )
        } else {
            NetworkPortsFormFields(
                mixedPortText = mixedPortText,
                ctrlPortText = ctrlPortText,
                delayUrlText = delayUrlText,
                delayTimeoutText = delayTimeoutText,
                uaText = uaText,
                onMixedPortTextChange = onMixedPortTextChange,
                onCtrlPortTextChange = onCtrlPortTextChange,
                onDelayUrlTextChange = onDelayUrlTextChange,
                onDelayTimeoutTextChange = onDelayTimeoutTextChange,
                onUaTextChange = onUaTextChange,
                fieldSpacing = 8.dp,
            )
            Spacer(Modifier.height(10.dp))
            LazyRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                item(key = "save-ports") {
                    QzyriumFocusableChip(
                        label = resStr(R.string.settings_mihomo_save_network_settings),
                        active = true,
                        onClick = {
                            val parsedTimeout = delayTimeoutText.toIntOrNull() ?: -1
                            val saved = onSaveNetworkPorts(
                                mixedPortText.toIntOrNull() ?: -1,
                                ctrlPortText.toIntOrNull() ?: -1,
                                delayUrlText,
                                uaText,
                                parsedTimeout,
                            )
                            if (saved) {
                                if (delayUrlText.isBlank()) onDelayUrlTextChange(s.delayTestUrl)
                                if (uaText.isBlank()) onUaTextChange(s.userAgent)
                            }
                        },
                    )
                }
                item(key = "preview-config") {
                    QzyriumFocusableChip(
                        label = resStr(R.string.settings_mihomo_config_preview),
                        icon = Icons.Rounded.Code,
                        active = false,
                        onClick = onOpenConfigPreview,
                    )
                }
            }
        }
    }
}


@Composable
private fun NetworkPortsFormFields(
    mixedPortText: String,
    ctrlPortText: String,
    delayUrlText: String,
    delayTimeoutText: String,
    uaText: String,
    onMixedPortTextChange: (String) -> Unit,
    onCtrlPortTextChange: (String) -> Unit,
    onDelayUrlTextChange: (String) -> Unit,
    onDelayTimeoutTextChange: (String) -> Unit,
    onUaTextChange: (String) -> Unit,
    fieldSpacing: androidx.compose.ui.unit.Dp = 12.dp,
    onAnyFieldChanged: () -> Unit = {},
) {
    Column(verticalArrangement = Arrangement.spacedBy(fieldSpacing)) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            DesktopTextField(
                value = mixedPortText,
                onValueChange = {
                    onMixedPortTextChange(it.filter(Char::isDigit).take(5))
                    onAnyFieldChanged()
                },
                label = resStr(R.string.settings_mihomo_mixed_port),
                monospace = true,
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                modifier = Modifier.weight(1f),
            )
            DesktopTextField(
                value = ctrlPortText,
                onValueChange = {
                    onCtrlPortTextChange(it.filter(Char::isDigit).take(5))
                    onAnyFieldChanged()
                },
                label = resStr(R.string.settings_mihomo_controller_port),
                monospace = true,
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                modifier = Modifier.weight(1f),
            )
        }
        DesktopTextField(
            value = delayUrlText,
            onValueChange = {
                onDelayUrlTextChange(it)
                onAnyFieldChanged()
            },
            label = resStr(R.string.settings_mihomo_delay_test_url),
            modifier = Modifier.fillMaxWidth(),
        )
        DesktopTextField(
            value = delayTimeoutText,
            onValueChange = {
                onDelayTimeoutTextChange(it.filter(Char::isDigit).take(5))
                onAnyFieldChanged()
            },
            label = resStr(R.string.settings_mihomo_delay_test_timeout_ms),
            placeholder = "5000",
            monospace = true,
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
            modifier = Modifier.fillMaxWidth(),
        )
        DesktopTextField(
            value = uaText,
            onValueChange = {
                onUaTextChange(it)
                onAnyFieldChanged()
            },
            label = "User-Agent",
            modifier = Modifier.fillMaxWidth(),
        )
    }
}

@Composable
internal fun TvPortsEditDialog(
    settings: AppSettings,
    mixedPortText: String,
    ctrlPortText: String,
    delayUrlText: String,
    delayTimeoutText: String,
    uaText: String,
    onMixedPortTextChange: (String) -> Unit,
    onCtrlPortTextChange: (String) -> Unit,
    onDelayUrlTextChange: (String) -> Unit,
    onDelayTimeoutTextChange: (String) -> Unit,
    onUaTextChange: (String) -> Unit,
    onSaveNetworkPorts: (mixedPort: Int, ctrlPort: Int, delayUrl: String, userAgent: String, delayTimeoutMs: Int) -> Boolean,
    onDismiss: () -> Unit,
) {
    val c = LocalQzyriumColors.current
    var tvPortsError by remember { mutableStateOf<String?>(null) }
    val invalidPortsMsg = resStr(R.string.settings_mihomo_check_ports_1024_65535_timeout_500)
    QzyriumModalDialog(
        title = resStr(R.string.settings_mihomo_core_amp_ports),
        onDismiss = {
            onMixedPortTextChange(settings.mixedPort.toString())
            onCtrlPortTextChange(settings.controllerPort.toString())
            onDelayUrlTextChange(settings.delayTestUrl)
            onDelayTimeoutTextChange(settings.delayTestTimeoutMs.toString())
            onUaTextChange(settings.userAgent)
            onDismiss()
        },
        primaryActionLabel = resStr(R.string.common_save),
        onPrimaryAction = {
            val saved = onSaveNetworkPorts(
                mixedPortText.toIntOrNull() ?: -1,
                ctrlPortText.toIntOrNull() ?: -1,
                delayUrlText,
                uaText,
                delayTimeoutText.toIntOrNull() ?: -1,
            )
            if (saved) {
                if (delayUrlText.isBlank()) onDelayUrlTextChange(settings.delayTestUrl)
                if (uaText.isBlank()) onUaTextChange(settings.userAgent)
                tvPortsError = null
                onDismiss()
            } else {
                tvPortsError = invalidPortsMsg
            }
        },
    ) {
        NetworkPortsFormFields(
            mixedPortText = mixedPortText,
            ctrlPortText = ctrlPortText,
            delayUrlText = delayUrlText,
            delayTimeoutText = delayTimeoutText,
            uaText = uaText,
            onMixedPortTextChange = onMixedPortTextChange,
            onCtrlPortTextChange = onCtrlPortTextChange,
            onDelayUrlTextChange = onDelayUrlTextChange,
            onDelayTimeoutTextChange = onDelayTimeoutTextChange,
            onUaTextChange = onUaTextChange,
            onAnyFieldChanged = { tvPortsError = null },
        )
        tvPortsError?.let { err ->
            Text(text = err, fontSize = 14.sp, color = c.destructive)
        }
    }
}
