package com.qzyrium.vpn.ui.screens

import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.qzyrium.vpn.BuildConfig
import com.qzyrium.vpn.R
import com.qzyrium.vpn.data.AppSettings
import com.qzyrium.vpn.ui.components.QzyriumBadge
import com.qzyrium.vpn.ui.components.QzyriumFocusableCard
import com.qzyrium.vpn.ui.components.QzyriumFocusableChip
import com.qzyrium.vpn.ui.components.QzyriumIconButton
import com.qzyrium.vpn.ui.components.QzyriumModalDialog
import com.qzyrium.vpn.ui.components.QzyriumToggleRow
import com.qzyrium.vpn.ui.components.tvFocusableListRow
import com.qzyrium.vpn.ui.theme.LocalDeviceClass
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.UiDeviceClass
import com.qzyrium.vpn.ui.theme.resStr

@Composable
internal fun SettingsStartupCard(
    settings: AppSettings,
    isTv: Boolean,
    onSetAutoConnectBoot: (Boolean) -> Unit,
    onSetAutoUpdateProfiles: (Boolean) -> Unit,
    onSetTvOverscan: (Boolean) -> Unit,
) {
    QzyriumFocusableCard(modifier = Modifier.fillMaxWidth()) {
        SettingsSectionHeader(
            iconRes = R.drawable.ic_tabler_device_desktop_cog,
            title = resStr(R.string.settings_system_startup_amp_profiles),
        )
        Spacer(Modifier.height(6.dp))
        QzyriumToggleRow(
            title = resStr(R.string.settings_system_auto_connect_on_boot),
            description = resStr(R.string.settings_system_start_vpn_automatically_when_device_boots),
            checked = settings.autoConnectOnBoot,
            onToggle = { onSetAutoConnectBoot(!settings.autoConnectOnBoot) },
        )
        Spacer(Modifier.height(4.dp))
        QzyriumToggleRow(
            title = resStr(R.string.settings_system_auto_update_subscriptions),
            description = resStr(R.string.settings_system_automatically_refresh_stale_subscriptions),
            checked = settings.autoUpdateProfiles,
            onToggle = { onSetAutoUpdateProfiles(!settings.autoUpdateProfiles) },
        )
        if (isTv) {
            Spacer(Modifier.height(4.dp))
            QzyriumToggleRow(
                title = resStr(R.string.settings_system_tv_overscan_safe_area),
                description = resStr(R.string.settings_system_safe_margins_around_tv_screen_edges),
                checked = settings.tvOverscanPadding,
                onToggle = { onSetTvOverscan(!settings.tvOverscanPadding) },
            )
        }
    }
}

/**
 * Exact Desktop App Version card (`crates/qzyrium-gpui/src/pages/settings.rs:1862-2005`):
 * - Druse brand icon + "Версия приложения" + "Blaze" emerald tag
 * - Monospace version `v0.7.0` + inline sparkles "What's New" button
 * - Optional "Доступна vX.Y.Z" + Download action when a newer release exists
 * - Full-width "Проверить обновления" action button
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun AppVersionBannerCard(
    appVersion: String,
    checking: Boolean,
    downloading: Boolean,
    downloadProgress: Int?,
    updateVersion: String?,
    updateUrl: String?,
    onOpenWhatsNew: () -> Unit,
    onCheckUpdate: () -> Unit,
    onDownloadUpdate: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val c = LocalQzyriumColors.current
    QzyriumFocusableCard(
        modifier = modifier.fillMaxWidth(),
        contentPadding = 16.dp,
    ) {
        Column(
            modifier = Modifier.fillMaxWidth(),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            // Top row: Druse logo + "Версия приложения" + "Blaze" badge
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                    modifier = Modifier.weight(1f).padding(end = 8.dp),
                ) {
                    Image(
                        painter = painterResource(id = R.drawable.ic_brand_druse),
                        contentDescription = "Qzyrium",
                        modifier = Modifier.size(24.dp),
                    )
                    Text(
                        text = resStr(R.string.settings_system_app_version),
                        fontSize = 16.sp,
                        lineHeight = 20.sp,
                        fontWeight = FontWeight.SemiBold,
                        color = c.foreground,
                    )
                }
                QzyriumBadge(
                    text = "Blaze",
                    color = c.primary,
                    fontSize = 13.sp,
                    horizontalPadding = 8.dp,
                    verticalPadding = 2.dp,
                )
            }

            // Middle row: v0.7.0 + sparkles What's New icon
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Text(
                    text = "v$appVersion",
                    fontSize = 15.sp,
                    fontFamily = FontFamily.Monospace,
                    color = c.mutedForeground,
                )
                QzyriumIconButton(
                    icon = Icons.Rounded.AutoAwesome,
                    contentDescription = resStr(R.string.settings_system_what_s_new),
                    tint = c.primary,
                    onClick = onOpenWhatsNew,
                    size = 30.dp,
                    iconSize = 15.dp,
                )
            }

            // Optional update available banner
            if (!updateVersion.isNullOrBlank()) {
                FlowRow(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterVertically),
                ) {
                    Text(
                        text = resStr(R.string.settings_system_update_v_available, updateVersion),
                        fontSize = 14.sp,
                        fontWeight = FontWeight.Medium,
                        color = c.success,
                        modifier = Modifier.align(Alignment.CenterVertically),
                    )
                    if (!updateUrl.isNullOrBlank()) {
                        val dlLabel = if (downloading) {
                            if (downloadProgress != null && downloadProgress > 0) {
                                resStr(R.string.settings_system_downloading, downloadProgress)
                            } else {
                                resStr(R.string.settings_system_downloading_2)
                            }
                        } else {
                            resStr(R.string.settings_system_install)
                        }
                        QzyriumFocusableChip(
                            label = dlLabel,
                            active = true,
                            onClick = { if (!downloading) onDownloadUpdate() },
                            modifier = Modifier.align(Alignment.CenterVertically),
                        )
                    }
                }
            }

            // Bottom button: Check for updates
            QzyriumFocusableChip(
                label = if (checking) resStr(R.string.settings_system_checking_for_updates) else resStr(R.string.settings_system_check_for_updates),
                icon = Icons.Rounded.Refresh,
                active = checking,
                onClick = { if (!checking) onCheckUpdate() },
                modifier = Modifier.fillMaxWidth(),
            )
        }
    }
}

@Composable
internal fun WhatsNewDialog(
    updateVersion: String?,
    updateNotes: String?,
    onDismiss: () -> Unit,
) {
    val c = LocalQzyriumColors.current
    val hasNewRelease = !updateVersion.isNullOrBlank()
    val displayVer = updateVersion ?: BuildConfig.VERSION_NAME
    QzyriumModalDialog(
        title = "${resStr(R.string.settings_system_what_s_new)} · v$displayVer",
        onDismiss = onDismiss,
    ) {
        val notes = updateNotes?.takeIf { it.isNotBlank() } ?: if (hasNewRelease) {
            resStr(R.string.settings_system_update_v_is_available_full_release, displayVer)
        } else {
            resStr(R.string.settings_system_redesigned_qzyrium_clash_blaze_ui_for)
        }
        val isTv = LocalDeviceClass.current == UiDeviceClass.TV
        if (isTv) {
            val lines = remember(notes) {
                notes.lines().filter { it.isNotBlank() }.ifEmpty { listOf(notes) }
            }
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                lines.forEach { line ->
                    Text(
                        text = line,
                        fontSize = 15.sp,
                        color = c.foreground,
                        lineHeight = 22.sp,
                        modifier = Modifier
                            .fillMaxWidth()
                            .tvFocusableListRow(
                                surfaceColor = c.popover,
                                focusableWhenReadOnly = true,
                            )
                            .padding(horizontal = 8.dp, vertical = 4.dp),
                    )
                }
            }
        } else {
            Text(
                text = notes,
                fontSize = 15.sp,
                color = c.foreground,
                lineHeight = 22.sp,
            )
        }
    }
}
