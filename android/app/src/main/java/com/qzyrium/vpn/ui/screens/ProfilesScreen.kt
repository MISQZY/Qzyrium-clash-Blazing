package com.qzyrium.vpn.ui.screens

import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.OpenInNew
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Campaign
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Code
import androidx.compose.material.icons.rounded.DeleteOutline
import androidx.compose.material.icons.rounded.Description
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material.icons.rounded.QrCode2
import androidx.compose.material.icons.rounded.QrCodeScanner
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.WarningAmber
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import kotlinx.coroutines.launch
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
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
import com.qzyrium.vpn.data.VpnConnectionState
import com.qzyrium.vpn.data.formatBytes
import com.qzyrium.vpn.ui.QzyriumUiState
import com.qzyrium.vpn.ui.components.DesktopTextField
import com.qzyrium.vpn.ui.components.ProfileAvatar
import com.qzyrium.vpn.ui.components.QrCodeCanvas
import com.qzyrium.vpn.ui.components.QrScannerDialog
import com.qzyrium.vpn.ui.components.QzyriumEmptyState
import com.qzyrium.vpn.ui.components.QzyriumFocusableCard
import com.qzyrium.vpn.ui.components.QzyriumFocusableChip
import com.qzyrium.vpn.ui.components.QzyriumIconButton
import com.qzyrium.vpn.ui.components.QzyriumModalDialog
import com.qzyrium.vpn.ui.components.QzyriumSegmentedControl
import com.qzyrium.vpn.ui.components.QzyriumToggleRow
import com.qzyrium.vpn.ui.components.SectionTitle
import com.qzyrium.vpn.ui.components.UsageProgressBar
import com.qzyrium.vpn.ui.theme.LocalDeviceClass
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.UiDeviceClass
import com.qzyrium.vpn.ui.theme.tr
import com.qzyrium.vpn.ui.theme.trCount
import java.net.URI
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

private fun extractProfileHost(url: String?): String? {
    if (url.isNullOrBlank()) return null
    return runCatching {
        URI(url.trim()).host?.takeIf { it.isNotBlank() }
    }.getOrNull() ?: url.trim()
}

private fun formatUpdatedTimestamp(millis: Long): String {
    if (millis <= 0L) return "—"
    return runCatching {
        SimpleDateFormat("dd.MM.yyyy HH:mm", Locale.getDefault()).format(Date(millis))
    }.getOrDefault("—")
}

private val LAN_IMPORT_URL_REGEX = Regex(
    """^http://(?:192\.168\.\d{1,3}\.\d{1,3}|10\.\d{1,3}\.\d{1,3}\.\d{1,3}|172\.(?:1[6-9]|2\d|3[01])\.\d{1,3}\.\d{1,3}):\d+/?(?:\?.*)?$""",
)

@Immutable
private data class ProfilesUiSlice(
    val isConnected: Boolean,
    val profiles: List<ProfileItem>,
    val activeProfileId: String?,
    val importingProfile: Boolean,
    val tvImportUrl: String?,
    val pendingDeepLinkUrl: String?,
    val pendingDeepLinkName: String?,
    val mixedPort: Int,
) {
    val activeProfile: ProfileItem?
        get() = profiles.firstOrNull { it.id == activeProfileId } ?: profiles.firstOrNull()
}

@Composable
fun ProfilesScreen(
    state: QzyriumUiState,
    onSelectProfile: (String) -> Unit,
    onRefreshProfile: (ProfileItem) -> Unit,
    onUpdateProfile: suspend (profileId: String, name: String, url: String?, updateIntervalHours: Int?, sendHwid: Boolean) -> String?,
    onDeleteProfile: (String) -> Unit,
    onReadProfileYaml: suspend (String) -> String,
    onSaveProfileYaml: suspend (id: String, yaml: String) -> String?,
    onImportUrl: (url: String, name: String?, sendHwid: Boolean) -> Unit,
    onImportYaml: (name: String, yaml: String) -> Unit,
    onDismissDeepLink: () -> Unit,
    onStartTvImport: () -> Unit,
    onStopTvImport: () -> Unit,
) {
    // Isolate ProfilesScreenContent from 1-second VPN traffic/connection/log ticks in QzyriumUiState.
    val isConnected = state.vpn.state == VpnConnectionState.CONNECTED
    val slice = remember(
        isConnected,
        state.profiles,
        state.activeProfileId,
        state.importingProfile,
        state.tvImportUrl,
        state.pendingDeepLinkUrl,
        state.pendingDeepLinkName,
        state.settings.mixedPort,
    ) {
        ProfilesUiSlice(
            isConnected = isConnected,
            profiles = state.profiles,
            activeProfileId = state.activeProfileId,
            importingProfile = state.importingProfile,
            tvImportUrl = state.tvImportUrl,
            pendingDeepLinkUrl = state.pendingDeepLinkUrl,
            pendingDeepLinkName = state.pendingDeepLinkName,
            mixedPort = state.settings.mixedPort,
        )
    }

    ProfilesScreenContent(
        slice = slice,
        onSelectProfile = onSelectProfile,
        onRefreshProfile = onRefreshProfile,
        onUpdateProfile = onUpdateProfile,
        onDeleteProfile = onDeleteProfile,
        onReadProfileYaml = onReadProfileYaml,
        onSaveProfileYaml = onSaveProfileYaml,
        onImportUrl = onImportUrl,
        onImportYaml = onImportYaml,
        onDismissDeepLink = onDismissDeepLink,
        onStartTvImport = onStartTvImport,
        onStopTvImport = onStopTvImport,
    )
}

@Composable
private fun ProfilesScreenContent(
    slice: ProfilesUiSlice,
    onSelectProfile: (String) -> Unit,
    onRefreshProfile: (ProfileItem) -> Unit,
    onUpdateProfile: suspend (profileId: String, name: String, url: String?, updateIntervalHours: Int?, sendHwid: Boolean) -> String?,
    onDeleteProfile: (String) -> Unit,
    onReadProfileYaml: suspend (String) -> String,
    onSaveProfileYaml: suspend (id: String, yaml: String) -> String?,
    onImportUrl: (url: String, name: String?, sendHwid: Boolean) -> Unit,
    onImportYaml: (name: String, yaml: String) -> Unit,
    onDismissDeepLink: () -> Unit,
    onStartTvImport: () -> Unit,
    onStopTvImport: () -> Unit,
) {
    val c = LocalQzyriumColors.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val deviceClass = LocalDeviceClass.current
    val isTv = deviceClass == UiDeviceClass.TV
    val isPhone = deviceClass == UiDeviceClass.PHONE
    val hasCamera = remember(context) {
        context.packageManager.hasSystemFeature(PackageManager.FEATURE_CAMERA_ANY)
    }

    var showAddDialog by remember { mutableStateOf(false) }
    var showQrScanner by remember { mutableStateOf(false) }
    var editingMetadataProfile by remember { mutableStateOf<ProfileItem?>(null) }
    var editingProfile by remember { mutableStateOf<ProfileItem?>(null) }
    var editingYamlText by remember { mutableStateOf("") }
    var editingYamlError by remember { mutableStateOf<String?>(null) }
    var savingYaml by remember { mutableStateOf(false) }
    var addDialogError by remember { mutableStateOf<String?>(null) }
    var tvActionsProfile by remember { mutableStateOf<ProfileItem?>(null) }
    var isLocalYamlMode by remember { mutableStateOf(false) }
    var urlInput by remember { mutableStateOf("") }
    var nameInput by remember { mutableStateOf("") }
    var yamlInput by remember { mutableStateOf("") }
    var sendHwid by remember { mutableStateOf(false) }

    val openSafeSupportUrl = remember(context) {
        { rawUrl: String ->
            val clean = rawUrl.trim()
            if (SafeImageLoader.isValidHttpsExternalUrl(clean)) {
                runCatching {
                    context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(clean)))
                }
            }
        }
    }

    LaunchedEffect(slice.pendingDeepLinkUrl) {
        val dl = slice.pendingDeepLinkUrl
        if (!dl.isNullOrBlank()) {
            urlInput = dl
            nameInput = slice.pendingDeepLinkName.orEmpty()
            isLocalYamlMode = false
            showAddDialog = true
        }
    }

    val activeProfileId = slice.activeProfile?.id
    val subtitle = trCount(slice.profiles.size, "профиль", "профиля", "профилей", "profile", "profiles")

    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(horizontal = if (isTv) 28.dp else 16.dp, vertical = 14.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        // Clean header: clear hierarchy (primary Add CTA + secondary tonal QR / Wi-Fi)
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            SectionTitle(
                title = tr("Профили", "Profiles"),
                subtitle = subtitle,
                modifier = Modifier.weight(1f).padding(end = 10.dp),
            )
            Row(
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                if (isPhone && hasCamera) {
                    QzyriumIconButton(
                        icon = Icons.Rounded.QrCodeScanner,
                        contentDescription = "QR",
                        onClick = { showQrScanner = true },
                    )
                }
                if (isPhone) {
                    QzyriumIconButton(
                        icon = Icons.Rounded.QrCode2,
                        contentDescription = "Wi-Fi",
                        active = slice.tvImportUrl != null,
                        onClick = {
                            if (slice.tvImportUrl == null) onStartTvImport() else onStopTvImport()
                        },
                    )
                } else {
                    if (!isTv && hasCamera) {
                        QzyriumFocusableChip(
                            label = "QR",
                            icon = Icons.Rounded.QrCodeScanner,
                            active = false,
                            onClick = { showQrScanner = true },
                        )
                    }
                    QzyriumFocusableChip(
                        label = tr("Wi-Fi импорт", "Wi-Fi Import"),
                        icon = Icons.Rounded.QrCode2,
                        active = slice.tvImportUrl != null,
                        onClick = {
                            if (slice.tvImportUrl == null) onStartTvImport() else onStopTvImport()
                        },
                    )
                }
                QzyriumFocusableChip(
                    label = if (slice.importingProfile) tr("Загрузка…", "Importing…") else tr("Добавить", "Add"),
                    icon = Icons.Rounded.Add,
                    active = true,
                    onClick = { showAddDialog = true },
                )
            }
        }

        LazyColumn(
            modifier = Modifier.fillMaxSize(),
            contentPadding = PaddingValues(bottom = 20.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            // Android TV & LAN QR Web Import Card (scrollable with the list so phones never lose list space)
            slice.tvImportUrl?.let { lanUrl ->
                item(key = "tv-web-import-card", contentType = "tv-web-import-card") {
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
            }

            if (slice.profiles.isEmpty()) {
                item(key = "profiles-empty", contentType = "profiles-empty") {
                    QzyriumEmptyState(
                        icon = Icons.Rounded.Description,
                        title = tr("Нет профилей", "No profiles yet"),
                        subtitle = tr(
                            "Нажмите «Добавить» или используйте импорт по Wi-Fi.",
                            "Tap 'Add' or use Wi-Fi QR import to add a subscription.",
                        ),
                    )
                }
            } else {
                items(
                    items = slice.profiles,
                    key = { it.id },
                    contentType = { "profile-card" },
                ) { profile ->
                    val isActive = profile.id == activeProfileId
                    val proxyPort = if (slice.isConnected) slice.mixedPort else null
                    CleanProfileCard(
                        profile = profile,
                        isActive = isActive,
                        isTv = isTv,
                        isBusy = slice.importingProfile,
                        proxyPort = proxyPort,
                        onSelect = { onSelectProfile(profile.id) },
                        onRefresh = { onRefreshProfile(profile) },
                        onEditProfile = { editingMetadataProfile = profile },
                        onEditYaml = {
                            scope.launch {
                                editingYamlText = onReadProfileYaml(profile.id)
                                editingYamlError = null
                                savingYaml = false
                                editingProfile = profile
                            }
                        },
                        onDelete = { onDeleteProfile(profile.id) },
                        onOpenSupportUrl = openSafeSupportUrl,
                        onOpenTvActions = { tvActionsProfile = profile },
                    )
                }
            }
        }
    }

    // Android TV D-pad Profile Actions Modal
    tvActionsProfile?.let { prof ->
        val isActive = prof.id == activeProfileId
        QzyriumModalDialog(
            title = prof.name,
            onDismiss = { tvActionsProfile = null },
        ) {
            if (!isActive) {
                QzyriumFocusableChip(
                    label = tr("Выбрать профиль", "Select Profile"),
                    icon = Icons.Rounded.Check,
                    active = true,
                    onClick = {
                        onSelectProfile(prof.id)
                        tvActionsProfile = null
                    },
                    modifier = Modifier.fillMaxWidth(),
                )
            }
            if (!prof.url.isNullOrBlank()) {
                QzyriumFocusableChip(
                    label = tr("Обновить подписку", "Update Subscription"),
                    icon = Icons.Rounded.Refresh,
                    active = false,
                    onClick = {
                        onRefreshProfile(prof)
                        tvActionsProfile = null
                    },
                    modifier = Modifier.fillMaxWidth(),
                )
            }
            QzyriumFocusableChip(
                label = tr("Редактировать профиль", "Edit Profile"),
                icon = Icons.Rounded.Edit,
                active = false,
                onClick = {
                    val target = prof
                    tvActionsProfile = null
                    editingMetadataProfile = target
                },
                modifier = Modifier.fillMaxWidth(),
            )
            val validSupportUrl = prof.supportUrl?.trim()?.takeIf { SafeImageLoader.isValidHttpsExternalUrl(it) }
            if (validSupportUrl != null) {
                QzyriumFocusableChip(
                    label = tr("Поддержка", "Support"),
                    icon = Icons.AutoMirrored.Rounded.OpenInNew,
                    active = false,
                    onClick = {
                        openSafeSupportUrl(validSupportUrl)
                        tvActionsProfile = null
                    },
                    modifier = Modifier.fillMaxWidth(),
                )
            }
            QzyriumFocusableChip(
                label = tr("Редактировать YAML", "Edit YAML"),
                icon = Icons.Rounded.Code,
                active = false,
                onClick = {
                    val target = prof
                    tvActionsProfile = null
                    scope.launch {
                        editingYamlText = onReadProfileYaml(target.id)
                        editingYamlError = null
                        savingYaml = false
                        editingProfile = target
                    }
                },
                modifier = Modifier.fillMaxWidth(),
            )
            QzyriumFocusableChip(
                label = tr("Удалить профиль", "Delete Profile"),
                icon = Icons.Rounded.DeleteOutline,
                active = false,
                accentColor = c.destructive,
                onClick = {
                    onDeleteProfile(prof.id)
                    tvActionsProfile = null
                },
                modifier = Modifier.fillMaxWidth(),
            )
        }
    }

    if (showAddDialog) {
        val emptyUrlMsg = tr("Введите URL подписки (https://...)", "Enter a subscription URL (https://...)")
        val invalidUrlMsg = tr("URL подписки должен начинаться с https://", "Subscription URL must start with https://")
        val emptyYamlMsg = tr("Вставьте YAML или ссылки узлов", "Paste YAML or proxy share links")
        val localDefaultName = tr("Локальный профиль", "Local Profile")
        QzyriumModalDialog(
            title = tr("Добавить профиль", "Add Profile"),
            onDismiss = {
                showAddDialog = false
                addDialogError = null
                onDismissDeepLink()
            },
            primaryActionLabel = tr("Импортировать", "Import"),
            onPrimaryAction = {
                if (!isLocalYamlMode) {
                    val trimmedUrl = urlInput.trim()
                    if (trimmedUrl.isBlank()) {
                        addDialogError = emptyUrlMsg
                    } else if (!trimmedUrl.startsWith("https://", ignoreCase = true)) {
                        addDialogError = invalidUrlMsg
                    } else {
                        onImportUrl(trimmedUrl, nameInput.trim().ifBlank { null }, sendHwid)
                        urlInput = ""
                        nameInput = ""
                        addDialogError = null
                        showAddDialog = false
                        onDismissDeepLink()
                    }
                } else {
                    if (yamlInput.isBlank()) {
                        addDialogError = emptyYamlMsg
                    } else {
                        onImportYaml(nameInput.trim().ifBlank { localDefaultName }, yamlInput)
                        yamlInput = ""
                        nameInput = ""
                        addDialogError = null
                        showAddDialog = false
                        onDismissDeepLink()
                    }
                }
            },
        ) {
            val modeTabs = remember { listOf("URL", "YAML / URI") }
            QzyriumSegmentedControl(
                options = listOf(tr("URL подписки", "Subscription URL"), modeTabs[1]),
                selectedIndex = if (isLocalYamlMode) 1 else 0,
                onSelect = {
                    isLocalYamlMode = it == 1
                    addDialogError = null
                },
            )
            DesktopTextField(
                value = nameInput,
                onValueChange = { nameInput = it },
                label = tr("Название (необязательно)", "Name (optional)"),
                modifier = Modifier.fillMaxWidth(),
            )
            if (!isLocalYamlMode) {
                DesktopTextField(
                    value = urlInput,
                    onValueChange = {
                        urlInput = it
                        addDialogError = null
                    },
                    label = "https://...",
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
            } else {
                DesktopTextField(
                    value = yamlInput,
                    onValueChange = {
                        yamlInput = it
                        addDialogError = null
                    },
                    singleLine = false,
                    minLines = 5,
                    maxLines = 8,
                    monospace = true,
                    label = tr("YAML или ссылки vless:// / ss://", "YAML or vless:// / ss:// links"),
                    modifier = Modifier.fillMaxWidth(),
                )
            }
            addDialogError?.let { errText ->
                Text(
                    text = errText,
                    fontSize = 14.sp,
                    color = c.destructive,
                )
            }
        }
    }

    editingMetadataProfile?.let { targetProf ->
        EditProfileDialog(
            profile = targetProf,
            onSave = { name, url, intervalHours, hwid ->
                onUpdateProfile(targetProf.id, name, url, intervalHours, hwid)
            },
            onDismiss = { editingMetadataProfile = null },
        )
    }

    editingProfile?.let { targetProf ->
        val customRulesCount = targetProf.customRules.size
        QzyriumModalDialog(
            title = "${tr("Редактор YAML", "YAML Editor")}: ${targetProf.name}",
            onDismiss = {
                if (!savingYaml) {
                    editingProfile = null
                    editingYamlError = null
                }
            },
            primaryActionLabel = if (savingYaml) {
                tr("Проверка…", "Validating…")
            } else {
                tr("Сохранить", "Save & Apply")
            },
            onPrimaryAction = {
                if (!savingYaml) {
                    savingYaml = true
                    editingYamlError = null
                    scope.launch {
                        val err = onSaveProfileYaml(targetProf.id, editingYamlText)
                        savingYaml = false
                        if (err == null) {
                            editingProfile = null
                            editingYamlError = null
                        } else {
                            editingYamlError = err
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
                value = editingYamlText,
                onValueChange = {
                    editingYamlText = it
                    editingYamlError = null
                },
                singleLine = false,
                minLines = 10,
                maxLines = 16,
                monospace = true,
                modifier = Modifier.fillMaxWidth(),
            )
            editingYamlError?.let { errText ->
                Text(
                    text = errText,
                    fontSize = 14.sp,
                    color = c.destructive,
                )
            }
        }
    }

    if (showQrScanner) {
        val qrDefaultName = tr("QR-импорт", "QR Import")
        QrScannerDialog(
            onScanned = { scanned ->
                showQrScanner = false
                val trimmed = scanned.trim()
                val deepLink = NativeCore.safeParseDeepLink(trimmed)
                when {
                    deepLink != null -> {
                        urlInput = deepLink.first
                        nameInput = deepLink.second.orEmpty()
                        isLocalYamlMode = false
                        showAddDialog = true
                    }
                    LAN_IMPORT_URL_REGEX.matches(trimmed) -> {
                        runCatching {
                            context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(trimmed)))
                        }
                    }
                    trimmed.startsWith("https://", ignoreCase = true) -> {
                        urlInput = trimmed
                        nameInput = ""
                        isLocalYamlMode = false
                        showAddDialog = true
                    }
                    else -> {
                        yamlInput = trimmed
                        nameInput = qrDefaultName
                        isLocalYamlMode = true
                        showAddDialog = true
                    }
                }
            },
            onDismiss = { showQrScanner = false },
        )
    }
}

/**
 * Single-layer Desktop-inspired Profile card:
 * No nested bordered inner box, no bordered icon squares, no boxed active badge.
 * Clean typographic hierarchy + hairline separation + borderless ghost utility icons.
 */
@Composable
private fun CleanProfileCard(
    profile: ProfileItem,
    isActive: Boolean,
    isTv: Boolean,
    isBusy: Boolean,
    proxyPort: Int?,
    onSelect: () -> Unit,
    onRefresh: () -> Unit,
    onEditProfile: () -> Unit,
    onEditYaml: () -> Unit,
    onDelete: () -> Unit,
    onOpenSupportUrl: (String) -> Unit,
    onOpenTvActions: () -> Unit,
) {
    val c = LocalQzyriumColors.current
    val isRemote = !profile.url.isNullOrBlank()
    val hostSubtitle = remember(profile.url) { extractProfileHost(profile.url) }
    val updatedLabel = remember(profile.updatedAt) { formatUpdatedTimestamp(profile.updatedAt) }
    val validSupportUrl = remember(profile.supportUrl) {
        profile.supportUrl?.trim()?.takeIf { SafeImageLoader.isValidHttpsExternalUrl(it) }
    }
    var menuExpanded by remember { mutableStateOf(false) }

    // On Android TV, keep the entire card as a single focus target opening the TV actions dialog
    // so selecting a profile never ejects D-Pad focus and avoids nested focus clutter.
    QzyriumFocusableCard(
        modifier = Modifier.fillMaxWidth(),
        selected = isActive,
        cornerRadius = 16.dp,
        contentPadding = 16.dp,
        onClick = if (isTv) onOpenTvActions else if (!isActive) onSelect else null,
    ) {
        Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
            // Top Row: Clean icon + Name & host + borderless ghost utility icons
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(12.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                ProfileAvatar(
                    logo = profile.logo,
                    isRemote = isRemote,
                    size = 38.dp,
                    showBadgeBackground = true,
                    proxyPort = proxyPort,
                )

                Column(
                    modifier = Modifier.weight(1f),
                    verticalArrangement = Arrangement.spacedBy(2.dp),
                ) {
                    Text(
                        text = profile.name,
                        fontSize = if (isTv) 19.sp else 18.sp,
                        fontWeight = FontWeight.SemiBold,
                        color = c.foreground,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        text = hostSubtitle ?: tr("Локальный файл", "Local file"),
                        fontSize = 14.sp,
                        color = c.mutedForeground,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }

                if (!isTv) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        if (isRemote) {
                            QzyriumIconButton(
                                icon = Icons.Rounded.Refresh,
                                contentDescription = tr("Обновить", "Update"),
                                enabled = !isBusy,
                                onClick = onRefresh,
                            )
                        }
                        QzyriumIconButton(
                            icon = Icons.Rounded.Edit,
                            contentDescription = tr("Редактировать", "Edit"),
                            onClick = onEditProfile,
                        )
                        Box {
                            QzyriumIconButton(
                                icon = Icons.Rounded.MoreVert,
                                contentDescription = tr("Действия", "Actions"),
                                onClick = { menuExpanded = true },
                            )
                            DropdownMenu(
                                expanded = menuExpanded,
                                onDismissRequest = { menuExpanded = false },
                                containerColor = c.popover,
                            ) {
                                if (!isActive) {
                                    DropdownMenuItem(
                                        text = { Text(tr("Выбрать", "Select"), color = c.foreground, fontSize = 15.sp) },
                                        leadingIcon = {
                                            Icon(Icons.Rounded.Check, contentDescription = null, tint = c.primary, modifier = Modifier.size(18.dp))
                                        },
                                        onClick = {
                                            menuExpanded = false
                                            onSelect()
                                        },
                                    )
                                }
                                if (isRemote) {
                                    DropdownMenuItem(
                                        text = { Text(tr("Обновить", "Update"), color = c.foreground, fontSize = 15.sp) },
                                        leadingIcon = {
                                            Icon(Icons.Rounded.Refresh, contentDescription = null, tint = c.mutedForeground, modifier = Modifier.size(18.dp))
                                        },
                                        onClick = {
                                            menuExpanded = false
                                            onRefresh()
                                        },
                                    )
                                }
                                DropdownMenuItem(
                                    text = { Text(tr("Редактировать профиль", "Edit Profile"), color = c.foreground, fontSize = 15.sp) },
                                    leadingIcon = {
                                        Icon(Icons.Rounded.Edit, contentDescription = null, tint = c.mutedForeground, modifier = Modifier.size(18.dp))
                                    },
                                    onClick = {
                                        menuExpanded = false
                                        onEditProfile()
                                    },
                                )
                                DropdownMenuItem(
                                    text = { Text(tr("Редактировать YAML", "Edit YAML"), color = c.foreground, fontSize = 15.sp) },
                                    leadingIcon = {
                                        Icon(Icons.Rounded.Code, contentDescription = null, tint = c.mutedForeground, modifier = Modifier.size(18.dp))
                                    },
                                    onClick = {
                                        menuExpanded = false
                                        onEditYaml()
                                    },
                                )
                                DropdownMenuItem(
                                    text = { Text(tr("Удалить", "Delete"), color = c.destructive, fontSize = 15.sp) },
                                    leadingIcon = {
                                        Icon(Icons.Rounded.DeleteOutline, contentDescription = null, tint = c.destructive, modifier = Modifier.size(18.dp))
                                    },
                                    onClick = {
                                        menuExpanded = false
                                        onDelete()
                                    },
                                )
                            }
                        }
                    }
                }
            }

            // Optional provider device limit / warning banner (`device-status` header)
            val deviceStatusText = profile.deviceStatus?.trim()?.takeIf { it.isNotEmpty() }
            if (deviceStatusText != null) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(10.dp))
                        .background(c.warning.copy(alpha = 0.14f))
                        .padding(horizontal = 10.dp, vertical = 8.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.Top,
                ) {
                    Icon(
                        imageVector = Icons.Rounded.WarningAmber,
                        contentDescription = tr("Статус устройства", "Device Status"),
                        tint = c.warning,
                        modifier = Modifier.padding(top = 1.dp).size(16.dp),
                    )
                    Text(
                        text = deviceStatusText,
                        fontSize = 13.sp,
                        lineHeight = 18.sp,
                        color = c.foreground,
                        maxLines = 4,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }

            // Optional provider announcement banner (`announce` / `profile-announce` header)
            val announcementText = profile.announcement?.trim()?.takeIf { it.isNotEmpty() }
            if (announcementText != null) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(10.dp))
                        .background(c.primary.copy(alpha = 0.10f))
                        .padding(horizontal = 10.dp, vertical = 8.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.Top,
                ) {
                    Icon(
                        imageVector = Icons.Rounded.Campaign,
                        contentDescription = tr("Объявление", "Announcement"),
                        tint = c.primary,
                        modifier = Modifier.padding(top = 1.dp).size(16.dp),
                    )
                    Text(
                        text = announcementText,
                        fontSize = 13.sp,
                        lineHeight = 18.sp,
                        color = c.foreground,
                        maxLines = 4,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }

            // Middle: Direct clean metrics (no nested box, no horizontal stripes)
            if (isRemote) {
                ProfileSubscriptionMetrics(usage = profile.usage)
            }

            // Footer: Quiet active indicator or clean Select action + optional Support link + updated date
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    modifier = Modifier.weight(1f).padding(end = 8.dp),
                ) {
                    if (isActive) {
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(7.dp),
                        ) {
                            Box(
                                modifier = Modifier
                                    .size(7.dp)
                                    .clip(CircleShape)
                                    .background(c.primary),
                            )
                            Text(
                                text = tr("Активный", "Active"),
                                fontSize = 15.sp,
                                fontWeight = FontWeight.SemiBold,
                                color = c.primary,
                                maxLines = 1,
                                softWrap = false,
                            )
                        }
                    } else if (!isTv) {
                        QzyriumFocusableChip(
                            label = tr("Выбрать", "Select"),
                            active = false,
                            onClick = onSelect,
                        )
                    } else {
                        Text(
                            text = tr("Нажмите OK для действий", "Press OK for actions"),
                            fontSize = 14.sp,
                            color = c.mutedForeground,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                    if (!isTv && validSupportUrl != null) {
                        QzyriumFocusableChip(
                            label = tr("Поддержка", "Support"),
                            icon = Icons.AutoMirrored.Rounded.OpenInNew,
                            active = false,
                            ghost = true,
                            onClick = { onOpenSupportUrl(validSupportUrl) },
                        )
                    }
                }

                Text(
                    text = updatedLabel,
                    fontSize = 13.sp,
                    fontFamily = FontFamily.Monospace,
                    color = c.mutedForeground,
                    maxLines = 1,
                )
            }
        }
    }
}

@Composable
private fun ProfileSubscriptionMetrics(usage: SubscriptionUsage?) {
    val c = LocalQzyriumColors.current
    val hasTotal = usage != null && usage.total > 0L
    val remainingBytes = if (hasTotal) (usage!!.total - usage.used).coerceAtLeast(0L) else 0L
    val ratio = usage?.ratio ?: 0f

    val expireSec = usage?.expire?.takeIf { it > 0L }
    val nowSec = System.currentTimeMillis() / 1000L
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
                    text = if (hasTotal) formatBytes(remainingBytes) else tr("Безлимит", "Unlimited"),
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
                        formatBytes(usage.used)
                    } else {
                        "0 B"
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
private fun EditProfileDialog(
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
