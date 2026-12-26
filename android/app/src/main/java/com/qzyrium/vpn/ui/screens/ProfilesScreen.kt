package com.qzyrium.vpn.ui.screens

import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Description
import androidx.compose.material.icons.rounded.QrCode2
import androidx.compose.material.icons.rounded.QrCodeScanner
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
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.qzyrium.vpn.core.ClipboardHelper
import com.qzyrium.vpn.core.SafeImageLoader
import com.qzyrium.vpn.data.ProfileItem
import com.qzyrium.vpn.data.VpnConnectionState
import com.qzyrium.vpn.ui.QzyriumUiState
import com.qzyrium.vpn.ui.components.QzyriumEmptyState
import com.qzyrium.vpn.ui.components.QzyriumFocusableChip
import com.qzyrium.vpn.ui.components.QzyriumIconButton
import com.qzyrium.vpn.ui.components.QzyriumModalDialog
import com.qzyrium.vpn.ui.components.SectionTitle
import com.qzyrium.vpn.ui.components.tourTarget
import com.qzyrium.vpn.ui.theme.LocalDeviceClass
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.UiDeviceClass
import kotlinx.coroutines.launch
import com.qzyrium.vpn.R
import com.qzyrium.vpn.ui.theme.resStr
import com.qzyrium.vpn.ui.theme.resPlural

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
    val defaultUriAutoGroup: Boolean,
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
    onImportUrl: (url: String, name: String?, sendHwid: Boolean, includeAutoGroup: Boolean) -> Unit,
    onImportYaml: (name: String, yaml: String, includeAutoGroup: Boolean) -> Unit,
    onDismissDeepLink: () -> Unit,
    onStartTvImport: () -> Unit,
    onStopTvImport: () -> Unit,
    onNotifyCopied: (String) -> Unit = {},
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
        state.settings.uriImportAutoGroup,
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
            defaultUriAutoGroup = state.settings.uriImportAutoGroup,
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
        onNotifyCopied = onNotifyCopied,
    )
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun ProfilesScreenContent(
    slice: ProfilesUiSlice,
    onSelectProfile: (String) -> Unit,
    onRefreshProfile: (ProfileItem) -> Unit,
    onUpdateProfile: suspend (profileId: String, name: String, url: String?, updateIntervalHours: Int?, sendHwid: Boolean) -> String?,
    onDeleteProfile: (String) -> Unit,
    onReadProfileYaml: suspend (String) -> String,
    onSaveProfileYaml: suspend (id: String, yaml: String) -> String?,
    onImportUrl: (url: String, name: String?, sendHwid: Boolean, includeAutoGroup: Boolean) -> Unit,
    onImportYaml: (name: String, yaml: String, includeAutoGroup: Boolean) -> Unit,
    onDismissDeepLink: () -> Unit,
    onStartTvImport: () -> Unit,
    onStopTvImport: () -> Unit,
    onNotifyCopied: (String) -> Unit,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val copiedMsg = resStr(R.string.common_copied)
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
    var pendingDeleteProfile by remember { mutableStateOf<ProfileItem?>(null) }
    var qrTargetProfile by remember { mutableStateOf<ProfileItem?>(null) }
    var isLocalYamlMode by remember { mutableStateOf(false) }
    var urlInput by remember { mutableStateOf("") }
    var nameInput by remember { mutableStateOf("") }
    var yamlInput by remember { mutableStateOf("") }
    var sendHwid by remember { mutableStateOf(false) }
    var includeAutoGroup by remember(slice.defaultUriAutoGroup) { mutableStateOf(slice.defaultUriAutoGroup) }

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
    val subtitle = resPlural(R.plurals.profiles_profiles_count, slice.profiles.size, slice.profiles.size)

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
                title = resStr(R.string.dashboard_tv_layout_profiles),
                subtitle = subtitle,
                modifier = Modifier.weight(1f, fill = false).padding(end = 10.dp),
            )
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.End),
                verticalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterVertically),
            ) {
                if (isPhone && hasCamera) {
                    QzyriumIconButton(
                        icon = Icons.Rounded.QrCodeScanner,
                        contentDescription = "QR",
                        onClick = { showQrScanner = true },
                        modifier = Modifier.align(Alignment.CenterVertically),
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
                        modifier = Modifier.align(Alignment.CenterVertically),
                    )
                } else {
                    if (!isTv && hasCamera) {
                        QzyriumFocusableChip(
                            label = "QR",
                            icon = Icons.Rounded.QrCodeScanner,
                            active = false,
                            onClick = { showQrScanner = true },
                            modifier = Modifier.align(Alignment.CenterVertically),
                        )
                    }
                    QzyriumFocusableChip(
                        label = resStr(R.string.profiles_wi_fi_import),
                        icon = Icons.Rounded.QrCode2,
                        active = slice.tvImportUrl != null,
                        onClick = {
                            if (slice.tvImportUrl == null) onStartTvImport() else onStopTvImport()
                        },
                        modifier = Modifier.align(Alignment.CenterVertically),
                    )
                }
                QzyriumFocusableChip(
                    label = if (slice.importingProfile) resStr(R.string.profiles_importing) else resStr(R.string.common_add),
                    icon = Icons.Rounded.Add,
                    active = true,
                    onClick = { showAddDialog = true },
                    modifier = Modifier.align(Alignment.CenterVertically).tourTarget("add-profile"),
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
                        title = resStr(R.string.profiles_no_profiles_yet),
                        subtitle = resStr(R.string.profiles_tap_add_or_use_wi_fi),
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
                        onDelete = { pendingDeleteProfile = profile },
                        onOpenSupportUrl = openSafeSupportUrl,
                        onOpenTvActions = { tvActionsProfile = profile },
                        onCopyUrl = { url ->
                            if (ClipboardHelper.copyText(
                                    context = context,
                                    text = url,
                                    label = "Subscription URL",
                                    sensitive = true,
                                )
                            ) {
                                onNotifyCopied(copiedMsg)
                            }
                        },
                        onShowQr = { qrTargetProfile = profile },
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
            onDelete = { pendingDeleteProfile = prof },
            onDismiss = { tvActionsProfile = null },
            onShowQr = if (!prof.url.isNullOrBlank()) ({ qrTargetProfile = prof }) else null,
        )
    }

    qrTargetProfile?.let { prof ->
        val subUrl = prof.url?.trim().orEmpty()
        if (subUrl.isNotEmpty()) {
            ProfileQrDialog(
                profileName = prof.name,
                url = subUrl,
                onCopyUrl = {
                    if (ClipboardHelper.copyText(
                            context = context,
                            text = subUrl,
                            label = "Subscription URL",
                            sensitive = true,
                        )
                    ) {
                        onNotifyCopied(copiedMsg)
                    }
                },
                onDismiss = { qrTargetProfile = null },
            )
        } else {
            qrTargetProfile = null
        }
    }

    pendingDeleteProfile?.let { target ->
        val c = LocalQzyriumColors.current
        QzyriumModalDialog(
            title = resStr(R.string.profiles_delete_profile_2),
            onDismiss = { pendingDeleteProfile = null },
            primaryActionLabel = resStr(R.string.common_delete),
            primaryActionColor = c.destructive,
            onPrimaryAction = {
                onDeleteProfile(target.id)
                pendingDeleteProfile = null
            },
        ) {
            Text(
                text = resStr(R.string.profiles_profile_and_its_custom_rules_will, target.name),
                fontSize = 15.sp,
                color = c.mutedForeground,
            )
        }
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
            includeAutoGroup = includeAutoGroup,
            onToggleIncludeAutoGroup = { includeAutoGroup = !includeAutoGroup },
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
