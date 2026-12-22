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
import com.qzyrium.vpn.ui.theme.tr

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
        ?: "${tr("Ядро VPN", "VPN Core")} · ${if (hevAvailable) "hev-socks5" else "TUN"}"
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
        title = tr("Ядро и порты", "Core & Ports"),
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
                    text = "${tr("ядро", "core")} ${coreVersion.ifBlank { "…" }} · ${s.userAgent}",
                    fontSize = 12.sp,
                    fontFamily = FontFamily.Monospace,
                    color = c.mutedForeground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            QzyriumBadge(
                text = if (NativeCore.isLoaded) "JNI" else tr("Резерв", "Fallback"),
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
            title = tr("Уровень логов", "Log Level"),
            hint = tr(
                "Детализация логов ядра (info показывает маршрутизацию соединений)",
                "Core log verbosity (info includes connection routing logs)",
            ),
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
            title = tr("Движок TUN", "TUN Engine"),
            hint = tr(
                "Direct Mihomo TUN требует сборку ядра с поддержкой tun.file-descriptor без /data/system/packages.xml; при несовместимости (например, стоковый v1.19.35) автоматически включается HEV.",
                "Direct Mihomo TUN requires a Mihomo build supporting non-root tun.file-descriptor without /data/system/packages.xml; automatically falls back to HEV when unsupported (e.g. stock v1.19.35).",
            ),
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
                title = tr("Стек Direct TUN", "Direct TUN Stack"),
                hint = tr(
                    "gVisor — самый совместимый вариант по умолчанию. Mixed и System передают TCP напрямую в ядро Linux через VpnService.protect() (при ошибке автооткат на gVisor, затем HEV).",
                    "gVisor is the most compatible default. Mixed and System offload TCP to the Linux kernel via VpnService.protect() (auto-falls back to gVisor, then HEV).",
                ),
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
            title = tr("AUTO-группа при импорте URI", "Create AUTO group for URI imports"),
            description = tr(
                "По умолчанию выключено для экономии батареи (ручной выбор сервера, без фоновых проверок).",
                "Off by default to save battery (manual selection without background checks).",
            ),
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
            title = tr("Интервал автопроверок", "AUTO check interval"),
            hint = tr(
                "Минимальная частота фоновых тестов url-test / fallback / load-balance",
                "Minimum interval for lazy url-test / fallback / load-balance checks",
            ),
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
            title = tr("Лимит кандидатов AUTO", "AUTO candidate limit"),
            hint = tr(
                "Ограничивает число тестируемых нод в url-test без внешних провайдеров",
                "Caps inline leaf nodes tested by url-test groups without providers",
            ),
            selectedId = normalizedMaxNodes,
            options = maxNodesOptions,
            onSelect = { raw -> raw.toIntOrNull()?.let(onSetAutoTestMaxNodes) },
        )

        Spacer(Modifier.height(10.dp))

        if (isTv) {
            QzyriumFocusableChip(
                label = tr("Изменить порты и параметры", "Edit Ports & Parameters"),
                active = false,
                onClick = onOpenTvPortsDialog,
                modifier = Modifier.fillMaxWidth(),
            )
            Spacer(Modifier.height(8.dp))
            QzyriumFocusableChip(
                label = tr("Просмотр итоговой конфигурации", "Rendered Config Preview"),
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
                        label = tr("Сохранить параметры", "Save Network Settings"),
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
                        label = tr("Итоговый конфиг", "Config Preview"),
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
                label = tr("Mixed порт", "Mixed Port"),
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
                label = tr("API порт", "Controller Port"),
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
            label = tr("URL теста задержки", "Delay Test URL"),
            modifier = Modifier.fillMaxWidth(),
        )
        DesktopTextField(
            value = delayTimeoutText,
            onValueChange = {
                onDelayTimeoutTextChange(it.filter(Char::isDigit).take(5))
                onAnyFieldChanged()
            },
            label = tr("Таймаут теста задержки (мс)", "Delay Test Timeout (ms)"),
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
    val invalidPortsMsg = tr(
        "Проверьте порты (1024–65535), таймаут (500–30000 мс), URL и User-Agent",
        "Check ports (1024–65535), timeout (500–30000 ms), delay URL, and User-Agent",
    )
    QzyriumModalDialog(
        title = tr("Ядро и порты", "Core & Ports"),
        onDismiss = {
            onMixedPortTextChange(settings.mixedPort.toString())
            onCtrlPortTextChange(settings.controllerPort.toString())
            onDelayUrlTextChange(settings.delayTestUrl)
            onDelayTimeoutTextChange(settings.delayTestTimeoutMs.toString())
            onUaTextChange(settings.userAgent)
            onDismiss()
        },
        primaryActionLabel = tr("Сохранить", "Save"),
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
