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
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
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
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.qzyrium.vpn.core.SafeImageLoader
import com.qzyrium.vpn.data.ProfileItem
import com.qzyrium.vpn.data.VpnConnectionState
import com.qzyrium.vpn.ui.QzyriumUiState
import com.qzyrium.vpn.ui.components.ProfileAvatar
import com.qzyrium.vpn.ui.components.QzyriumEmptyState
import com.qzyrium.vpn.ui.components.QzyriumFocusableCard
import com.qzyrium.vpn.ui.components.QzyriumFocusableChip
import com.qzyrium.vpn.ui.components.QzyriumIconButton
import com.qzyrium.vpn.ui.components.SectionTitle
import com.qzyrium.vpn.ui.theme.LocalDeviceClass
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.UiDeviceClass
import com.qzyrium.vpn.ui.theme.tr
import com.qzyrium.vpn.ui.theme.trCount
import kotlinx.coroutines.launch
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
    var editingYamlTarget by remember { mutableStateOf<Pair<ProfileItem, String>?>(null) }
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

    val openYamlEditor = remember(scope, onReadProfileYaml) {
        { target: ProfileItem ->
            scope.launch {
                val yaml = onReadProfileYaml(target.id)
                editingYamlTarget = target to yaml
            }
            Unit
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
                    TvWebImportCard(
                        lanUrl = lanUrl,
                        isPhone = isPhone,
                        isTv = isTv,
                        onStopTvImport = onStopTvImport,
                    )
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
                        onEditYaml = { openYamlEditor(profile) },
                        onDelete = { onDeleteProfile(profile.id) },
                        onOpenSupportUrl = openSafeSupportUrl,
                        onOpenTvActions = { tvActionsProfile = profile },
                    )
                }
            }
        }
    }

    tvActionsProfile?.let { prof ->
        TvProfileActionsDialog(
            profile = prof,
            isActive = prof.id == activeProfileId,
            onSelect = { onSelectProfile(prof.id) },
            onRefresh = { onRefreshProfile(prof) },
            onEditProfile = { editingMetadataProfile = prof },
            onOpenSupportUrl = openSafeSupportUrl,
            onEditYaml = { openYamlEditor(prof) },
            onDelete = { onDeleteProfile(prof.id) },
            onDismiss = { tvActionsProfile = null },
        )
    }

    if (showAddDialog) {
        AddProfileDialog(
            isLocalYamlMode = isLocalYamlMode,
            onModeChange = { isLocalYamlMode = it },
            nameInput = nameInput,
            onNameChange = { nameInput = it },
            urlInput = urlInput,
            onUrlChange = { urlInput = it },
            yamlInput = yamlInput,
            onYamlChange = { yamlInput = it },
            sendHwid = sendHwid,
            onToggleSendHwid = { sendHwid = !sendHwid },
            errorText = addDialogError,
            onErrorChange = { addDialogError = it },
            onImportUrl = onImportUrl,
            onImportYaml = onImportYaml,
            onDismiss = {
                showAddDialog = false
                addDialogError = null
                onDismissDeepLink()
            },
        )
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

    editingYamlTarget?.let { (targetProf, initialYaml) ->
        EditProfileYamlDialog(
            profile = targetProf,
            initialYaml = initialYaml,
            onSave = onSaveProfileYaml,
            onDismiss = { editingYamlTarget = null },
        )
    }

    if (showQrScanner) {
        ProfilesQrImportDialog(
            onScannedUrl = { url, name ->
                urlInput = url
                nameInput = name
                isLocalYamlMode = false
                showAddDialog = true
            },
            onScannedYaml = { yaml, defaultName ->
                yamlInput = yaml
                nameInput = defaultName
                isLocalYamlMode = true
                showAddDialog = true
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
