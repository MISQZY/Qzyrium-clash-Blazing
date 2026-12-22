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
import androidx.compose.material.icons.rounded.Refresh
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
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.qzyrium.vpn.R
import com.qzyrium.vpn.core.GeoDatabaseKind
import com.qzyrium.vpn.data.formatBytes
import com.qzyrium.vpn.ui.components.DesktopTextField
import com.qzyrium.vpn.ui.components.QzyriumFocusableChip
import com.qzyrium.vpn.ui.components.QzyriumModalDialog
import com.qzyrium.vpn.ui.theme.LocalIsRussian
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.tonalWellBg
import com.qzyrium.vpn.ui.theme.tr

@Composable
internal fun GeoDatabasesSection(
    geoFileSizes: Map<GeoDatabaseKind, Long>,
    geoUpdatingKinds: Set<GeoDatabaseKind>,
    onUpdateGeoDatabase: (GeoDatabaseKind) -> Unit,
    modifier: Modifier = Modifier,
) {
    val c = LocalQzyriumColors.current
    val isRu = LocalIsRussian.current
    Column(
        modifier = modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(
            text = tr("Базы GeoIP / GeoSite", "GeoIP / GeoSite Databases"),
            fontSize = 13.sp,
            fontWeight = FontWeight.SemiBold,
            color = c.mutedForeground,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        for (kind in GeoDatabaseKind.entries) {
            val sizeBytes = geoFileSizes[kind] ?: 0L
            val updating = kind in geoUpdatingKinds
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(10.dp))
                    .background(tonalWellBg(c))
                    .padding(horizontal = 12.dp, vertical = 8.dp),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(
                    modifier = Modifier.weight(1f).padding(end = 8.dp),
                    verticalArrangement = Arrangement.spacedBy(2.dp),
                ) {
                    Text(
                        text = kind.displayName,
                        fontSize = 14.sp,
                        fontFamily = FontFamily.Monospace,
                        color = c.foreground,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        text = if (sizeBytes > 0L) formatBytes(sizeBytes, isRu = isRu) else "—",
                        fontSize = 12.sp,
                        fontFamily = FontFamily.Monospace,
                        color = c.mutedForeground,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                QzyriumFocusableChip(
                    label = if (updating) tr("Обновление…", "Updating…") else tr("Обновить", "Update"),
                    icon = Icons.Rounded.Refresh,
                    active = false,
                    accentColor = if (updating) c.primary else null,
                    loading = updating,
                    onClick = { onUpdateGeoDatabase(kind) },
                )
            }
        }
    }
}


@Composable
internal fun SettingsResourcesBackupCard(
    geoDownloadMirror: String,
    geoMirrorText: String,
    onGeoMirrorTextChange: (String) -> Unit,
    onSaveGeoMirror: (String) -> Boolean,
    onOpenTvGeoMirrorDialog: () -> Unit,
    geoFileSizes: Map<GeoDatabaseKind, Long>,
    geoUpdatingKinds: Set<GeoDatabaseKind>,
    isTv: Boolean,
    expanded: Boolean,
    onToggleExpanded: () -> Unit,
    onUpdateGeoDatabase: (GeoDatabaseKind) -> Unit,
    onExportBackup: (String) -> Unit,
    onImportBackup: (String) -> Unit,
) {
    var backupPassword by remember { mutableStateOf("") }
    var showBackupPassword by remember { mutableStateOf(false) }
    LaunchedEffect(expanded) {
        if (!expanded) {
            backupPassword = ""
            showBackupPassword = false
        }
    }
    CollapsibleSettingsGroupCard(
        iconRes = R.drawable.ic_tabler_database,
        title = tr("Ресурсы и резервные копии", "Resources & Backup"),
        summary = if (isTv) "GeoIP · GeoSite" else tr("GeoIP / GeoSite · Бэкап", "GeoIP / GeoSite · Backup"),
        expanded = expanded,
        onToggle = onToggleExpanded,
    ) {
        GeoDatabasesSection(
            geoFileSizes = geoFileSizes,
            geoUpdatingKinds = geoUpdatingKinds,
            onUpdateGeoDatabase = onUpdateGeoDatabase,
        )
        Spacer(Modifier.height(10.dp))
        if (isTv) {
            val mirrorSummary = geoDownloadMirror.ifBlank { tr("По умолчанию (GitHub)", "Default (GitHub)") }
            QzyriumFocusableChip(
                label = "${tr("Зеркало Geo", "Geo Mirror")}: $mirrorSummary",
                active = geoDownloadMirror.isNotBlank(),
                onClick = onOpenTvGeoMirrorDialog,
                modifier = Modifier.fillMaxWidth(),
            )
        } else {
            DesktopTextField(
                value = geoMirrorText,
                onValueChange = onGeoMirrorTextChange,
                label = tr("Зеркало Geo (необязательно, https://...)", "Geo Mirror URL (optional, https://...)"),
                placeholder = "https://ghproxy.net/",
                modifier = Modifier.fillMaxWidth(),
            )
            Spacer(Modifier.height(8.dp))
            LazyRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                item(key = "geo-mirror-save") {
                    QzyriumFocusableChip(
                        label = tr("Сохранить зеркало", "Save Mirror"),
                        active = geoMirrorText.trim() != geoDownloadMirror,
                        onClick = { onSaveGeoMirror(geoMirrorText) },
                    )
                }
                if (geoDownloadMirror.isNotBlank() || geoMirrorText.isNotBlank()) {
                    item(key = "geo-mirror-clear") {
                        QzyriumFocusableChip(
                            label = tr("Сбросить", "Clear"),
                            active = false,
                            onClick = {
                                onGeoMirrorTextChange("")
                                onSaveGeoMirror("")
                            },
                        )
                    }
                }
            }
            Spacer(Modifier.height(10.dp))
            DesktopTextField(
                value = backupPassword,
                onValueChange = { backupPassword = it },
                label = tr("Пароль шифрования копии (необязательно)", "Backup encryption password (optional)"),
                placeholder = tr("Оставьте пустым для обычного JSON", "Leave empty for plain JSON"),
                keyboardOptions = KeyboardOptions(
                    keyboardType = KeyboardType.Password,
                    autoCorrectEnabled = false,
                ),
                visualTransformation = if (showBackupPassword) VisualTransformation.None else PasswordVisualTransformation(),
                modifier = Modifier.fillMaxWidth(),
            )
            Spacer(Modifier.height(8.dp))
            LazyRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                item(key = "backup-export") {
                    QzyriumFocusableChip(
                        label = tr("Экспорт бэкапа", "Export Backup"),
                        active = true,
                        onClick = {
                            val pw = backupPassword
                            backupPassword = ""
                            showBackupPassword = false
                            onExportBackup(pw)
                        },
                    )
                }
                item(key = "backup-import") {
                    QzyriumFocusableChip(
                        label = tr("Восстановить", "Restore"),
                        active = false,
                        onClick = {
                            val pw = backupPassword
                            backupPassword = ""
                            showBackupPassword = false
                            onImportBackup(pw)
                        },
                    )
                }
                if (backupPassword.isNotEmpty()) {
                    item(key = "backup-pw-vis") {
                        QzyriumFocusableChip(
                            label = if (showBackupPassword) tr("Скрыть", "Hide") else tr("Показать", "Show"),
                            active = showBackupPassword,
                            onClick = { showBackupPassword = !showBackupPassword },
                        )
                    }
                }
            }
        }
    }
}

@Composable
internal fun TvGeoMirrorDialog(
    currentMirror: String,
    geoMirrorText: String,
    onGeoMirrorTextChange: (String) -> Unit,
    onSaveGeoMirror: (String) -> Boolean,
    onDismiss: () -> Unit,
) {
    val c = LocalQzyriumColors.current
    var errorText by remember { mutableStateOf<String?>(null) }
    val invalidMirrorMsg = tr(
        "Укажите внешний https:// URL или оставьте пустым для сброса",
        "Enter a valid external https:// URL or leave blank to reset",
    )
    QzyriumModalDialog(
        title = tr("Зеркало GeoIP / GeoSite", "GeoIP / GeoSite Mirror"),
        onDismiss = {
            onGeoMirrorTextChange(currentMirror)
            onDismiss()
        },
        primaryActionLabel = tr("Сохранить", "Save"),
        onPrimaryAction = {
            if (onSaveGeoMirror(geoMirrorText)) {
                errorText = null
                onDismiss()
            } else {
                errorText = invalidMirrorMsg
            }
        },
    ) {
        DesktopTextField(
            value = geoMirrorText,
            onValueChange = {
                onGeoMirrorTextChange(it)
                errorText = null
            },
            label = tr("Зеркало Geo (https://... или с {url})", "Geo Mirror (https://... or with {url})"),
            placeholder = "https://ghproxy.net/",
            modifier = Modifier.fillMaxWidth(),
        )
        errorText?.let { err ->
            Text(text = err, fontSize = 14.sp, color = c.destructive)
        }
    }
}
