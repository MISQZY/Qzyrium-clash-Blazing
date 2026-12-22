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
import kotlinx.coroutines.launch
import com.qzyrium.vpn.R
import com.qzyrium.vpn.ui.theme.resStr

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
                    text = resStr(R.string.profiles_import_over_wi_fi),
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
                    label = resStr(R.string.profiles_stop),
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
                        text = resStr(R.string.profiles_import_over_wi_fi),
                        fontSize = 18.sp,
                        fontWeight = FontWeight.SemiBold,
                        color = c.foreground,
                    )
                    Text(
                        text = resStr(R.string.profiles_scan_this_qr_code_from_your),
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
                        label = resStr(R.string.profiles_stop),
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
                label = resStr(R.string.profiles_select_profile),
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
                label = resStr(R.string.profiles_update_subscription),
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
                    label = resStr(R.string.profile_show_qr),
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
            label = resStr(R.string.profile_edit_profile),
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
                label = resStr(R.string.profile_support),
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
            label = resStr(R.string.profile_edit_yaml),
            icon = Icons.Rounded.Code,
            active = false,
            onClick = {
                onDismiss()
                onEditYaml()
            },
            modifier = Modifier.fillMaxWidth(),
        )
        QzyriumFocusableChip(
            label = resStr(R.string.profiles_delete_profile),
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
        primaryActionLabel = resStr(R.string.profile_copy_url),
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
    val emptyUrlMsg = resStr(R.string.profiles_enter_a_subscription_url_https)
    val invalidUrlMsg = resStr(R.string.profiles_subscription_url_must_start_with_https)
    val emptyYamlMsg = resStr(R.string.profiles_paste_yaml_or_proxy_share_links)
    val localDefaultName = resStr(R.string.profiles_local_profile)

    QzyriumModalDialog(
        title = resStr(R.string.dashboard_cards_add_profile),
        onDismiss = onDismiss,
        primaryActionLabel = resStr(R.string.profiles_import),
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
            options = listOf(resStr(R.string.profiles_subscription_url), "YAML / URI"),
            selectedIndex = if (isLocalYamlMode) 1 else 0,
            onSelect = {
                onModeChange(it == 1)
                onErrorChange(null)
            },
        )
        DesktopTextField(
            value = nameInput,
            onValueChange = onNameChange,
            label = resStr(R.string.profiles_name_optional),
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
                title = resStr(R.string.profiles_send_device_hwid),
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
                label = resStr(R.string.profiles_yaml_or_vless_ss_links),
                modifier = Modifier.fillMaxWidth(),
            )
        }
        QzyriumToggleRow(
            title = resStr(R.string.profiles_auto_server_selection_auto),
            description = resStr(R.string.profiles_for_uri_lists_only_disable_for),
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
        title = "${resStr(R.string.profiles_yaml_editor)}: ${profile.name}",
        onDismiss = {
            if (!saving) {
                onDismiss()
            }
        },
        primaryActionLabel = if (saving) {
            resStr(R.string.profiles_validating)
        } else {
            resStr(R.string.profiles_save_amp_apply)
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
                text = resStr(R.string.profiles_note_custom_rule_override_s_are, customRulesCount),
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
    val qrDefaultName = resStr(R.string.profiles_qr_import)
    val httpRejectedMsg = resStr(R.string.profiles_insecure_http_urls_are_not_supported)
    val invalidQrYamlMsg = resStr(R.string.profiles_qr_code_does_not_contain_valid)
    val pendingLan = pendingLanUrl
    if (pendingLan != null) {
        QzyriumModalDialog(
            title = resStr(R.string.profiles_open_local_lan_link),
            onDismiss = {
                pendingLanUrl = null
                onDismiss()
            },
            primaryActionLabel = resStr(R.string.common_open),
            onPrimaryAction = {
                pendingLanUrl = null
                onDismiss()
                runCatching {
                    context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(pendingLan)))
                }
            },
        ) {
            Text(
                text = resStr(R.string.profiles_open_this_unencrypted_local_network_addres),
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
        expireSec == null -> resStr(R.string.profiles_no_expiry) to c.foreground
        expireSec <= nowSec -> resStr(R.string.profiles_expired) to c.destructive
        else -> {
            val daysLeft = ((expireSec - nowSec) / 86400L).coerceAtLeast(1L)
            val color = if (daysLeft <= 7L) c.warning else c.foreground
            resStr(R.string.profiles_d, daysLeft) to color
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
                    text = resStr(R.string.profiles_remaining),
                    fontSize = 13.sp,
                    color = c.mutedForeground,
                    maxLines = 1,
                    softWrap = false,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    text = if (hasTotal) formatBytes(remainingBytes, isRu = isRu) else resStr(R.string.adaptive_indicators_unlimited),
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
                    text = resStr(R.string.profiles_expires),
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
                    text = resStr(R.string.profiles_used),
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

    val emptyNameMsg = resStr(R.string.profiles_enter_a_profile_name)
    val invalidUrlMsg = resStr(R.string.profiles_subscription_url_must_start_with_https)
    val invalidIntervalMsg = resStr(R.string.profiles_interval_must_be_between_1_and)

    QzyriumModalDialog(
        title = resStr(R.string.profile_edit_profile),
        onDismiss = { if (!saving) onDismiss() },
        primaryActionLabel = if (saving) resStr(R.string.profiles_saving) else resStr(R.string.common_save),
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
            label = resStr(R.string.profiles_name),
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
                label = resStr(R.string.profiles_auto_update_interval_hours),
                placeholder = "24",
                monospace = true,
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                modifier = Modifier.fillMaxWidth(),
            )
            QzyriumToggleRow(
                title = resStr(R.string.profiles_send_device_hwid),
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
