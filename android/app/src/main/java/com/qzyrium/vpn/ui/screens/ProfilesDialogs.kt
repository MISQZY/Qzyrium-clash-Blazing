package com.qzyrium.vpn.ui.screens

import android.content.Intent
import android.net.Uri
import android.widget.Toast
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.OpenInNew
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Code
import androidx.compose.material.icons.rounded.DeleteOutline
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material.icons.rounded.QrCode2
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.qzyrium.vpn.NativeCore
import com.qzyrium.vpn.core.SafeImageLoader
import com.qzyrium.vpn.data.ProfileItem
import com.qzyrium.vpn.data.SubscriptionUsage
import com.qzyrium.vpn.data.formatBytes
import com.qzyrium.vpn.tv.TvWebImportServer
import com.qzyrium.vpn.ui.components.DesktopTextField
import com.qzyrium.vpn.ui.components.QrCodeCanvas
import com.qzyrium.vpn.ui.components.QrScannerDialog
import com.qzyrium.vpn.ui.components.QzyriumFocusableCard
import com.qzyrium.vpn.ui.components.QzyriumFocusableChip
import com.qzyrium.vpn.ui.components.QzyriumModalDialog
import com.qzyrium.vpn.ui.components.QzyriumSegmentedControl
import com.qzyrium.vpn.ui.components.QzyriumToggleRow
import com.qzyrium.vpn.ui.components.UsageProgressBar
import com.qzyrium.vpn.ui.theme.LocalIsRussian
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.tr
import kotlinx.coroutines.launch

private val LAN_IMPORT_URL_REGEX = Regex(
    """^http://((?:192\.168|10\.(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)|172\.(?:1[6-9]|2\d|3[01]))(?:\.(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)){2}):(\d{1,5})/?(?:\?[^\s#]*)?$""",
)

private fun isValidLanImportUrl(raw: String): Boolean {
    val match = LAN_IMPORT_URL_REGEX.matchEntire(raw) ?: return false
    val host = match.groupValues[1]
    val port = match.groupValues[2].toIntOrNull() ?: return false
    if (port !in 1..65535) return false
    val octets = host.split('.')
    if (octets.size != 4) return false
    return octets.all { o ->
        o.isNotEmpty() && (o.length == 1 || o[0] != '0') && (o.toIntOrNull() in 0..255)
    }
}

@Composable
internal fun TvWebImportCard(
    lanUrl: String,
    isPhone: Boolean,
    isTv: Boolean,
    onStopTvImport: () -> Unit,
) {
    val c = LocalQzyriumColors.current
    QzyriumFocusableCard(modifier = Modifier.fillMaxWidth(), cornerRadius = 16.dp, contentPadding = 16.dp) {
        if (isPhone) {
            Column(
                modifier = Modifier.fillMaxWidth(),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                QrCodeCanvas(content = lanUrl, size = 160.dp)
                Text(
                    text = tr("Импорт по Wi-Fi", "Import over Wi-Fi"),
                    fontSize = 16.sp,
                    fontWeight = FontWeight.SemiBold,
                    color = c.foreground,
                )
                Text(
                    text = lanUrl,
                    fontSize = 15.sp,
                    fontFamily = FontFamily.Monospace,
                    color = c.primary,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                QzyriumFocusableChip(
                    label = tr("Остановить", "Stop"),
                    active = false,
                    onClick = onStopTvImport,
                )
            }
        } else {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(18.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                QrCodeCanvas(content = lanUrl, size = if (isTv) 168.dp else 136.dp)
                Column(
                    modifier = Modifier.weight(1f),
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Text(
                        text = tr("Импорт по Wi-Fi", "Import over Wi-Fi"),
                        fontSize = 18.sp,
                        fontWeight = FontWeight.SemiBold,
                        color = c.foreground,
                    )
                    Text(
                        text = tr(
                            "Отсканируйте QR-код с телефона или откройте адрес в той же сети Wi-Fi:",
                            "Scan this QR code from your phone or open the address on the same Wi-Fi:",
                        ),
                        fontSize = 15.sp,
                        color = c.mutedForeground,
                    )
                    Text(
                        text = lanUrl,
                        fontSize = 16.sp,
                        fontFamily = FontFamily.Monospace,
                        fontWeight = FontWeight.SemiBold,
                        color = c.primary,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Spacer(Modifier.height(4.dp))
                    QzyriumFocusableChip(
                        label = tr("Остановить", "Stop"),
                        active = false,
                        onClick = onStopTvImport,
                    )
                }
            }
        }
    }
}

@Composable
internal fun TvProfileActionsDialog(
    profile: ProfileItem,
    isActive: Boolean,
    onSelect: () -> Unit,
    onRefresh: () -> Unit,
    onEditProfile: () -> Unit,
    onOpenSupportUrl: (String) -> Unit,
    onEditYaml: () -> Unit,
    onDelete: () -> Unit,
    onDismiss: () -> Unit,
    onShowQr: (() -> Unit)? = null,
) {
    val c = LocalQzyriumColors.current
    QzyriumModalDialog(
        title = profile.name,
        onDismiss = onDismiss,
    ) {
        if (!isActive) {
            QzyriumFocusableChip(
                label = tr("Выбрать профиль", "Select Profile"),
                icon = Icons.Rounded.Check,
                active = true,
                onClick = {
                    onSelect()
                    onDismiss()
                },
                modifier = Modifier.fillMaxWidth(),
            )
        }
        if (!profile.url.isNullOrBlank()) {
            QzyriumFocusableChip(
                label = tr("Обновить подписку", "Update Subscription"),
                icon = Icons.Rounded.Refresh,
                active = false,
                onClick = {
                    onRefresh()
                    onDismiss()
                },
                modifier = Modifier.fillMaxWidth(),
            )
            if (onShowQr != null) {
                QzyriumFocusableChip(
                    label = tr("Показать QR", "Show QR"),
                    icon = Icons.Rounded.QrCode2,
                    active = false,
                    onClick = {
                        onDismiss()
                        onShowQr()
                    },
                    modifier = Modifier.fillMaxWidth(),
                )
            }
        }
        QzyriumFocusableChip(
            label = tr("Редактировать профиль", "Edit Profile"),
            icon = Icons.Rounded.Edit,
            active = false,
            onClick = {
                onDismiss()
                onEditProfile()
            },
            modifier = Modifier.fillMaxWidth(),
        )
        val validSupportUrl = profile.supportUrl?.trim()?.takeIf { SafeImageLoader.isValidHttpsExternalUrl(it) }
        if (validSupportUrl != null) {
            QzyriumFocusableChip(
                label = tr("Поддержка", "Support"),
                icon = Icons.AutoMirrored.Rounded.OpenInNew,
                active = false,
                onClick = {
                    onOpenSupportUrl(validSupportUrl)
                    onDismiss()
                },
                modifier = Modifier.fillMaxWidth(),
            )
        }
        QzyriumFocusableChip(
            label = tr("Редактировать YAML", "Edit YAML"),
            icon = Icons.Rounded.Code,
            active = false,
            onClick = {
                onDismiss()
                onEditYaml()
            },
            modifier = Modifier.fillMaxWidth(),
        )
        QzyriumFocusableChip(
            label = tr("Удалить профиль", "Delete Profile"),
            icon = Icons.Rounded.DeleteOutline,
            active = false,
            accentColor = c.destructive,
            onClick = {
                onDelete()
                onDismiss()
            },
            modifier = Modifier.fillMaxWidth(),
        )
    }
}

@Composable
internal fun ProfileQrDialog(
    profileName: String,
    url: String,
    onCopyUrl: () -> Unit,
    onDismiss: () -> Unit,
) {
    val c = LocalQzyriumColors.current
    QzyriumModalDialog(
        title = profileName,
        onDismiss = onDismiss,
        primaryActionLabel = tr("Копировать URL", "Copy URL"),
        onPrimaryAction = onCopyUrl,
    ) {
        Column(
            modifier = Modifier.fillMaxWidth(),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            QrCodeCanvas(content = url, size = 200.dp)
            Text(
                text = url,
                fontSize = 12.sp,
                fontFamily = FontFamily.Monospace,
                color = c.mutedForeground,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

@Composable
internal fun AddProfileDialog(
    isLocalYamlMode: Boolean,
    onModeChange: (Boolean) -> Unit,
    nameInput: String,
    onNameChange: (String) -> Unit,
    urlInput: String,
    onUrlChange: (String) -> Unit,
    yamlInput: String,
    onYamlChange: (String) -> Unit,
    sendHwid: Boolean,
    onToggleSendHwid: () -> Unit,
    includeAutoGroup: Boolean,
    onToggleIncludeAutoGroup: () -> Unit,
    errorText: String?,
    onErrorChange: (String?) -> Unit,
    onImportUrl: (url: String, name: String?, sendHwid: Boolean, includeAutoGroup: Boolean) -> Unit,
    onImportYaml: (name: String, yaml: String, includeAutoGroup: Boolean) -> Unit,
    onDismiss: () -> Unit,
) {
    val c = LocalQzyriumColors.current
    val emptyUrlMsg = tr("Введите URL подписки (https://...)", "Enter a subscription URL (https://...)")
    val invalidUrlMsg = tr("URL подписки должен начинаться с https://", "Subscription URL must start with https://")
    val emptyYamlMsg = tr("Вставьте YAML или ссылки узлов", "Paste YAML or proxy share links")
    val localDefaultName = tr("Локальный профиль", "Local Profile")

    QzyriumModalDialog(
        title = tr("Добавить профиль", "Add Profile"),
        onDismiss = onDismiss,
        primaryActionLabel = tr("Импортировать", "Import"),
        onPrimaryAction = {
            if (!isLocalYamlMode) {
                val trimmedUrl = urlInput.trim()
                if (trimmedUrl.isBlank()) {
                    onErrorChange(emptyUrlMsg)
                } else if (!trimmedUrl.startsWith("https://", ignoreCase = true)) {
                    onErrorChange(invalidUrlMsg)
                } else {
                    onImportUrl(trimmedUrl, nameInput.trim().ifBlank { null }, sendHwid, includeAutoGroup)
                    onUrlChange("")
                    onNameChange("")
                    onDismiss()
                }
            } else {
                if (yamlInput.isBlank()) {
                    onErrorChange(emptyYamlMsg)
                } else {
                    onImportYaml(nameInput.trim().ifBlank { localDefaultName }, yamlInput, includeAutoGroup)
                    onYamlChange("")
                    onNameChange("")
                    onDismiss()
                }
            }
        },
    ) {
        QzyriumSegmentedControl(
            options = listOf(tr("URL подписки", "Subscription URL"), "YAML / URI"),
            selectedIndex = if (isLocalYamlMode) 1 else 0,
            onSelect = {
                onModeChange(it == 1)
                onErrorChange(null)
            },
        )
        DesktopTextField(
            value = nameInput,
            onValueChange = onNameChange,
            label = tr("Название (необязательно)", "Name (optional)"),
            modifier = Modifier.fillMaxWidth(),
        )
        if (!isLocalYamlMode) {
            DesktopTextField(
                value = urlInput,
                onValueChange = {
                    onUrlChange(it)
                    onErrorChange(null)
                },
                label = "https://...",
                modifier = Modifier.fillMaxWidth(),
            )
            QzyriumToggleRow(
                title = tr("Отправлять HWID устройства", "Send device HWID"),
                checked = sendHwid,
                onToggle = onToggleSendHwid,
                titleColor = c.mutedForeground,
                titleFontWeight = FontWeight.Normal,
                horizontalPadding = 4.dp,
                verticalPadding = 4.dp,
            )
        } else {
            DesktopTextField(
                value = yamlInput,
                onValueChange = {
                    onYamlChange(it)
                    onErrorChange(null)
                },
                singleLine = false,
                minLines = 5,
                maxLines = 8,
                monospace = true,
                label = tr("YAML или ссылки vless:// / ss://", "YAML or vless:// / ss:// links"),
                modifier = Modifier.fillMaxWidth(),
            )
        }
        QzyriumToggleRow(
            title = tr("Автовыбор сервера (AUTO)", "Auto server selection (AUTO)"),
            description = tr(
                "Только для списков URI. Выключите для ручного выбора без фоновых проверок (готовый Clash YAML не изменяется).",
                "For URI lists only. Disable for manual selection without background checks (Clash YAML is kept as-is).",
            ),
            checked = includeAutoGroup,
            onToggle = onToggleIncludeAutoGroup,
            titleColor = c.mutedForeground,
            titleFontWeight = FontWeight.Normal,
            horizontalPadding = 4.dp,
            verticalPadding = 4.dp,
        )
        errorText?.let { errText ->
            Text(
                text = errText,
                fontSize = 14.sp,
                color = c.destructive,
            )
        }
    }
}

@Composable
internal fun EditProfileYamlDialog(
    profile: ProfileItem,
    initialYaml: String,
    onSave: suspend (id: String, yaml: String) -> String?,
    onDismiss: () -> Unit,
) {
    val c = LocalQzyriumColors.current
    val scope = rememberCoroutineScope()
    val customRulesCount = profile.customRules.size

    var yamlText by remember(profile.id, initialYaml) { mutableStateOf(initialYaml) }
    var errorText by remember(profile.id, initialYaml) { mutableStateOf<String?>(null) }
    var saving by remember(profile.id, initialYaml) { mutableStateOf(false) }

    QzyriumModalDialog(
        title = "${tr("Редактор YAML", "YAML Editor")}: ${profile.name}",
        onDismiss = {
            if (!saving) {
                onDismiss()
            }
        },
        primaryActionLabel = if (saving) {
            tr("Проверка…", "Validating…")
        } else {
            tr("Сохранить", "Save & Apply")
        },
        onPrimaryAction = {
            if (!saving) {
                saving = true
                errorText = null
                scope.launch {
                    val err = onSave(profile.id, yamlText)
                    saving = false
                    if (err == null) {
                        onDismiss()
                    } else {
                        errorText = err
                    }
                }
            }
        },
        maxWidth = 560.dp,
    ) {
        if (customRulesCount > 0) {
            Text(
                text = tr(
                    "Примечание: поверх этого файла применяются пользовательские правила ($customRulesCount).",
                    "Note: $customRulesCount custom rule override(s) are applied on top of this file.",
                ),
                fontSize = 13.sp,
                color = c.mutedForeground,
            )
        }
        DesktopTextField(
            value = yamlText,
            onValueChange = {
                yamlText = it
                errorText = null
            },
            singleLine = false,
            minLines = 10,
            maxLines = 16,
            monospace = true,
            modifier = Modifier.fillMaxWidth(),
        )
        errorText?.let { errText ->
            Text(
                text = errText,
                fontSize = 14.sp,
                color = c.destructive,
            )
        }
    }
}

@Composable
internal fun ProfilesQrImportDialog(
    onScannedUrl: (url: String, name: String) -> Unit,
    onScannedYaml: (yaml: String, defaultName: String) -> Unit,
    onDismiss: () -> Unit,
) {
    val context = LocalContext.current
    val c = LocalQzyriumColors.current
    var pendingLanUrl by remember { mutableStateOf<String?>(null) }
    val qrDefaultName = tr("QR-импорт", "QR Import")
    val httpRejectedMsg = tr(
        "Небезопасные ссылки http:// не поддерживаются. Используйте https://",
        "Insecure http:// URLs are not supported. Use https://",
    )
    val invalidQrYamlMsg = tr(
        "QR-код не содержит допустимую конфигурацию или превышает лимит размера",
        "QR code does not contain valid configuration or exceeds size limit",
    )
    val pendingLan = pendingLanUrl
    if (pendingLan != null) {
        QzyriumModalDialog(
            title = tr("Открыть локальную ссылку?", "Open local LAN link?"),
            onDismiss = {
                pendingLanUrl = null
                onDismiss()
            },
            primaryActionLabel = tr("Открыть", "Open"),
            onPrimaryAction = {
                pendingLanUrl = null
                onDismiss()
                runCatching {
                    context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(pendingLan)))
                }
            },
        ) {
            Text(
                text = tr(
                    "Открыть этот незашифрованный адрес в локальной сети через браузер?",
                    "Open this unencrypted local network address in your browser?",
                ),
                fontSize = 14.sp,
                color = c.mutedForeground,
            )
            Text(
                text = pendingLan,
                fontSize = 13.sp,
                fontFamily = FontFamily.Monospace,
                color = c.foreground,
            )
        }
        return
    }
    QrScannerDialog(
        onScanned = { scanned ->
            val trimmed = scanned.trim()
            val deepLink = NativeCore.safeParseDeepLink(trimmed)
            when {
                deepLink != null -> {
                    onDismiss()
                    onScannedUrl(deepLink.first, deepLink.second.orEmpty())
                }
                isValidLanImportUrl(trimmed) -> {
                    pendingLanUrl = trimmed
                }
                trimmed.startsWith("https://", ignoreCase = true) -> {
                    onDismiss()
                    onScannedUrl(trimmed, "")
                }
                trimmed.startsWith("http://", ignoreCase = true) -> {
                    onDismiss()
                    Toast.makeText(context, httpRejectedMsg, Toast.LENGTH_LONG).show()
                }
                TvWebImportServer.isValidImportYaml(trimmed) -> {
                    onDismiss()
                    onScannedYaml(trimmed, qrDefaultName)
                }
                else -> {
                    onDismiss()
                    Toast.makeText(context, invalidQrYamlMsg, Toast.LENGTH_LONG).show()
                }
            }
        },
        onDismiss = onDismiss,
    )
}

@Composable
internal fun ProfileSubscriptionMetrics(
    usage: SubscriptionUsage?,
    updatedAt: Long = 0L,
) {
    val c = LocalQzyriumColors.current
    val isRu = LocalIsRussian.current
    val hasTotal = usage != null && usage.total > 0L
    val remainingBytes = if (hasTotal) (usage!!.total - usage.used).coerceAtLeast(0L) else 0L
    val ratio = usage?.ratio ?: 0f

    val expireSec = usage?.expire?.takeIf { it > 0L }
    val nowSec = remember(updatedAt, expireSec) { System.currentTimeMillis() / 1000L }
    val (daysText, daysColor) = when {
        expireSec == null -> tr("Бессрочно", "No expiry") to c.foreground
        expireSec <= nowSec -> tr("Истёк", "Expired") to c.destructive
        else -> {
            val daysLeft = ((expireSec - nowSec) / 86400L).coerceAtLeast(1L)
            val color = if (daysLeft <= 7L) c.warning else c.foreground
            tr("$daysLeft дн.", "$daysLeft d") to color
        }
    }

    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Column(
                modifier = Modifier.weight(1f),
                verticalArrangement = Arrangement.spacedBy(3.dp),
            ) {
                Text(
                    text = tr("Осталось", "Remaining"),
                    fontSize = 13.sp,
                    color = c.mutedForeground,
                    maxLines = 1,
                    softWrap = false,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    text = if (hasTotal) formatBytes(remainingBytes, isRu = isRu) else tr("Безлимит", "Unlimited"),
                    fontSize = 16.sp,
                    fontWeight = FontWeight.SemiBold,
                    color = if (hasTotal) c.foreground else c.primary,
                    maxLines = 1,
                    softWrap = false,
                    overflow = TextOverflow.Ellipsis,
                )
            }

            Column(
                modifier = Modifier.weight(1f),
                verticalArrangement = Arrangement.spacedBy(3.dp),
            ) {
                Text(
                    text = tr("Срок", "Expires"),
                    fontSize = 13.sp,
                    color = c.mutedForeground,
                    maxLines = 1,
                    softWrap = false,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    text = daysText,
                    fontSize = 16.sp,
                    fontWeight = FontWeight.SemiBold,
                    color = daysColor,
                    maxLines = 1,
                    softWrap = false,
                    overflow = TextOverflow.Ellipsis,
                )
            }

            Column(
                modifier = Modifier.weight(1f),
                horizontalAlignment = Alignment.End,
                verticalArrangement = Arrangement.spacedBy(3.dp),
            ) {
                Text(
                    text = tr("Использовано", "Used"),
                    fontSize = 13.sp,
                    color = c.mutedForeground,
                    maxLines = 1,
                    softWrap = false,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    text = if (usage != null && usage.used > 0L) {
                        formatBytes(usage.used, isRu = isRu)
                    } else {
                        formatBytes(0L, isRu = isRu)
                    },
                    fontSize = 16.sp,
                    fontFamily = FontFamily.Monospace,
                    fontWeight = FontWeight.Medium,
                    color = c.foreground,
                    maxLines = 1,
                    softWrap = false,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }

        if (hasTotal) {
            UsageProgressBar(ratio = ratio)
        }
    }
}

@Composable
internal fun EditProfileDialog(
    profile: ProfileItem,
    onSave: suspend (name: String, url: String?, updateIntervalHours: Int?, sendHwid: Boolean) -> String?,
    onDismiss: () -> Unit,
) {
    val c = LocalQzyriumColors.current
    val scope = rememberCoroutineScope()
    val isRemote = !profile.url.isNullOrBlank()

    var nameInput by remember(profile.id) { mutableStateOf(profile.name) }
    var urlInput by remember(profile.id) { mutableStateOf(profile.url.orEmpty()) }
    var intervalInput by remember(profile.id) {
        mutableStateOf(profile.updateIntervalHours?.toString().orEmpty())
    }
    var sendHwid by remember(profile.id) { mutableStateOf(profile.sendHwid) }
    var saving by remember(profile.id) { mutableStateOf(false) }
    var errorText by remember(profile.id) { mutableStateOf<String?>(null) }

    val emptyNameMsg = tr("Введите название профиля", "Enter a profile name")
    val invalidUrlMsg = tr("URL подписки должен начинаться с https://", "Subscription URL must start with https://")
    val invalidIntervalMsg = tr("Интервал должен быть от 1 до 8760 часов", "Interval must be between 1 and 8760 hours")

    QzyriumModalDialog(
        title = tr("Редактировать профиль", "Edit Profile"),
        onDismiss = { if (!saving) onDismiss() },
        primaryActionLabel = if (saving) tr("Сохранение…", "Saving…") else tr("Сохранить", "Save"),
        onPrimaryAction = {
            if (saving) return@QzyriumModalDialog
            val cleanName = nameInput.trim()
            if (cleanName.isEmpty()) {
                errorText = emptyNameMsg
                return@QzyriumModalDialog
            }
            val cleanUrl = if (isRemote) urlInput.trim() else null
            if (isRemote && (cleanUrl.isNullOrEmpty() || !cleanUrl.startsWith("https://", ignoreCase = true))) {
                errorText = invalidUrlMsg
                return@QzyriumModalDialog
            }
            val trimmedInterval = intervalInput.trim()
            val parsedInterval: Int? = if (!isRemote || trimmedInterval.isEmpty()) {
                null
            } else {
                val h = trimmedInterval.toIntOrNull()
                if (h == null || h !in 1..8760) {
                    errorText = invalidIntervalMsg
                    return@QzyriumModalDialog
                }
                h
            }
            saving = true
            errorText = null
            scope.launch {
                val err = onSave(cleanName, cleanUrl, parsedInterval, sendHwid)
                saving = false
                if (err == null) {
                    onDismiss()
                } else {
                    errorText = err
                }
            }
        },
    ) {
        DesktopTextField(
            value = nameInput,
            onValueChange = {
                nameInput = it
                errorText = null
            },
            label = tr("Название", "Name"),
            modifier = Modifier.fillMaxWidth(),
        )
        if (isRemote) {
            DesktopTextField(
                value = urlInput,
                onValueChange = {
                    urlInput = it
                    errorText = null
                },
                label = "https://...",
                modifier = Modifier.fillMaxWidth(),
            )
            DesktopTextField(
                value = intervalInput,
                onValueChange = {
                    intervalInput = it.filter(Char::isDigit).take(4)
                    errorText = null
                },
                label = tr("Интервал автообновления (часы)", "Auto-update interval (hours)"),
                placeholder = "24",
                monospace = true,
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                modifier = Modifier.fillMaxWidth(),
            )
            QzyriumToggleRow(
                title = tr("Отправлять HWID устройства", "Send device HWID"),
                checked = sendHwid,
                onToggle = { sendHwid = !sendHwid },
                titleColor = c.mutedForeground,
                titleFontWeight = FontWeight.Normal,
                horizontalPadding = 4.dp,
                verticalPadding = 4.dp,
            )
        }
        errorText?.let { err ->
            Text(
                text = err,
                fontSize = 14.sp,
                color = c.destructive,
            )
        }
    }
}
