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
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.qzyrium.vpn.NativeCore
import com.qzyrium.vpn.R
import com.qzyrium.vpn.data.AppSettings
import com.qzyrium.vpn.ui.QzyriumUiState
import com.qzyrium.vpn.ui.components.DesktopTextField
import com.qzyrium.vpn.ui.components.QzyriumFocusableChip
import com.qzyrium.vpn.ui.components.QzyriumModalDialog
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.tr

@Composable
internal fun SettingsMihomoCoreCard(
    state: QzyriumUiState,
    hevAvailable: Boolean,
    isTv: Boolean,
    expanded: Boolean,
    onToggleExpanded: () -> Unit,
    mixedPortText: String,
    ctrlPortText: String,
    delayUrlText: String,
    uaText: String,
    onMixedPortTextChange: (String) -> Unit,
    onCtrlPortTextChange: (String) -> Unit,
    onDelayUrlTextChange: (String) -> Unit,
    onUaTextChange: (String) -> Unit,
    onOpenTvPortsDialog: () -> Unit,
    onSaveNetworkPorts: (mixedPort: Int, ctrlPort: Int, delayUrl: String, userAgent: String) -> Boolean,
) {
    val c = LocalQzyriumColors.current
    val s = state.settings
    val coreLabel = state.mihomoVersion ?: "Mihomo · ${if (hevAvailable) "hev-socks5" else "TUN"}"
    CollapsibleSettingsGroupCard(
        iconRes = R.drawable.ic_tabler_cpu,
        title = tr("Ядро Mihomo и порты", "Mihomo Core & Ports"),
        summary = "Mixed :${s.mixedPort} · API :${s.controllerPort}",
        expanded = expanded,
        onToggle = onToggleExpanded,
    ) {
        // Technical Core Info badge row (hidden until user expands this technical group)
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(10.dp))
                .background(c.muted.copy(alpha = 0.42f))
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
                    text = "${tr("ядро", "core")} ${state.coreVersion.ifBlank { "…" }} · ${s.userAgent}",
                    fontSize = 12.sp,
                    fontFamily = FontFamily.Monospace,
                    color = c.mutedForeground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            Text(
                text = if (NativeCore.isLoaded) "JNI" else tr("Резерв", "Fallback"),
                fontSize = 12.sp,
                fontWeight = FontWeight.Medium,
                color = c.primary,
                modifier = Modifier
                    .clip(RoundedCornerShape(6.dp))
                    .background(c.primarySoft)
                    .padding(horizontal = 7.dp, vertical = 3.dp),
            )
        }

        Spacer(Modifier.height(10.dp))

        if (isTv) {
            QzyriumFocusableChip(
                label = tr("Изменить порты и параметры", "Edit Ports & Parameters"),
                active = false,
                onClick = onOpenTvPortsDialog,
                modifier = Modifier.fillMaxWidth(),
            )
        } else {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                DesktopTextField(
                    value = mixedPortText,
                    onValueChange = { onMixedPortTextChange(it.filter(Char::isDigit).take(5)) },
                    label = tr("Порт прокси (Mixed)", "Mixed Port"),
                    monospace = true,
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                    modifier = Modifier.weight(1f),
                )
                DesktopTextField(
                    value = ctrlPortText,
                    onValueChange = { onCtrlPortTextChange(it.filter(Char::isDigit).take(5)) },
                    label = tr("Порт API (Controller)", "Controller Port"),
                    monospace = true,
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                    modifier = Modifier.weight(1f),
                )
            }
            Spacer(Modifier.height(8.dp))
            DesktopTextField(
                value = delayUrlText,
                onValueChange = onDelayUrlTextChange,
                label = tr("URL теста задержки", "Delay Test URL"),
                modifier = Modifier.fillMaxWidth(),
            )
            Spacer(Modifier.height(8.dp))
            DesktopTextField(
                value = uaText,
                onValueChange = onUaTextChange,
                label = "User-Agent",
                modifier = Modifier.fillMaxWidth(),
            )
            Spacer(Modifier.height(10.dp))
            QzyriumFocusableChip(
                label = tr("Сохранить параметры", "Save Network Settings"),
                active = true,
                onClick = {
                    onSaveNetworkPorts(
                        mixedPortText.toIntOrNull() ?: -1,
                        ctrlPortText.toIntOrNull() ?: -1,
                        delayUrlText,
                        uaText,
                    )
                },
            )
        }
    }
}

@Composable
internal fun TvPortsEditDialog(
    settings: AppSettings,
    mixedPortText: String,
    ctrlPortText: String,
    delayUrlText: String,
    uaText: String,
    onMixedPortTextChange: (String) -> Unit,
    onCtrlPortTextChange: (String) -> Unit,
    onDelayUrlTextChange: (String) -> Unit,
    onUaTextChange: (String) -> Unit,
    onSaveNetworkPorts: (mixedPort: Int, ctrlPort: Int, delayUrl: String, userAgent: String) -> Boolean,
    onDismiss: () -> Unit,
) {
    val c = LocalQzyriumColors.current
    var tvPortsError by remember { mutableStateOf<String?>(null) }
    val invalidPortsMsg = tr(
        "Проверьте порты (1024–65535, не совпадают), URL и User-Agent",
        "Check ports (1024–65535, distinct), delay URL, and User-Agent",
    )
    QzyriumModalDialog(
        title = tr("Ядро Mihomo и порты", "Mihomo Core & Ports"),
        onDismiss = {
            onMixedPortTextChange(settings.mixedPort.toString())
            onCtrlPortTextChange(settings.controllerPort.toString())
            onDelayUrlTextChange(settings.delayTestUrl)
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
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            DesktopTextField(
                value = mixedPortText,
                onValueChange = {
                    onMixedPortTextChange(it.filter(Char::isDigit).take(5))
                    tvPortsError = null
                },
                label = tr("Порт прокси (Mixed)", "Mixed Port"),
                monospace = true,
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                modifier = Modifier.weight(1f),
            )
            DesktopTextField(
                value = ctrlPortText,
                onValueChange = {
                    onCtrlPortTextChange(it.filter(Char::isDigit).take(5))
                    tvPortsError = null
                },
                label = tr("Порт API (Controller)", "Controller Port"),
                monospace = true,
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                modifier = Modifier.weight(1f),
            )
        }
        DesktopTextField(
            value = delayUrlText,
            onValueChange = {
                onDelayUrlTextChange(it)
                tvPortsError = null
            },
            label = tr("URL теста задержки", "Delay Test URL"),
            modifier = Modifier.fillMaxWidth(),
        )
        DesktopTextField(
            value = uaText,
            onValueChange = {
                onUaTextChange(it)
                tvPortsError = null
            },
            label = "User-Agent",
            modifier = Modifier.fillMaxWidth(),
        )
        tvPortsError?.let { err ->
            Text(text = err, fontSize = 14.sp, color = c.destructive)
        }
    }
}

@Composable
internal fun SettingsResourcesBackupCard(
    downloadingGeo: Boolean,
    downloadingGeoTarget: String?,
    isTv: Boolean,
    expanded: Boolean,
    onToggleExpanded: () -> Unit,
    onDownloadGeo: (String) -> Unit,
    onExportBackup: () -> Unit,
    onImportBackup: () -> Unit,
) {
    CollapsibleSettingsGroupCard(
        iconRes = R.drawable.ic_tabler_database,
        title = tr("Ресурсы и резервные копии", "Resources & Backup"),
        summary = if (isTv) "GeoIP · GeoSite" else tr("GeoIP / GeoSite · Бэкап", "GeoIP / GeoSite · Backup"),
        expanded = expanded,
        onToggle = onToggleExpanded,
    ) {
        LazyRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            item(key = "geo-mmdb") {
                QzyriumFocusableChip(
                    label = if (downloadingGeoTarget == "geoip") "Country.mmdb…" else "Country.mmdb",
                    active = downloadingGeoTarget == "geoip",
                    onClick = { if (!downloadingGeo) onDownloadGeo("geoip") },
                )
            }
            item(key = "geo-ip") {
                QzyriumFocusableChip(
                    label = if (downloadingGeoTarget == "geoip-dat") "geoip.dat…" else "geoip.dat",
                    active = downloadingGeoTarget == "geoip-dat",
                    onClick = { if (!downloadingGeo) onDownloadGeo("geoip-dat") },
                )
            }
            item(key = "geo-site") {
                QzyriumFocusableChip(
                    label = if (downloadingGeoTarget == "geosite") "geosite.dat…" else "geosite.dat",
                    active = downloadingGeoTarget == "geosite",
                    onClick = { if (!downloadingGeo) onDownloadGeo("geosite") },
                )
            }
        }
        if (!isTv) {
            Spacer(Modifier.height(8.dp))
            LazyRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                item(key = "backup-export") {
                    QzyriumFocusableChip(
                        label = tr("Экспорт бэкапа", "Export Backup"),
                        active = true,
                        onClick = onExportBackup,
                    )
                }
                item(key = "backup-import") {
                    QzyriumFocusableChip(
                        label = tr("Восстановить", "Restore"),
                        active = false,
                        onClick = onImportBackup,
                    )
                }
            }
        }
    }
}
