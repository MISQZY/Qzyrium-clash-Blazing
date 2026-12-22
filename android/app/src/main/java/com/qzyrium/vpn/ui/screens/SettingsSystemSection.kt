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
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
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
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.tr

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
            title = tr("Запуск и профили", "Startup & Profiles"),
        )
        Spacer(Modifier.height(6.dp))
        QzyriumToggleRow(
            title = tr("Автоподключение при загрузке", "Auto-connect on Boot"),
            description = tr(
                "Запускать VPN автоматически после включения устройства.",
                "Start VPN automatically when device boots.",
            ),
            checked = settings.autoConnectOnBoot,
            onToggle = { onSetAutoConnectBoot(!settings.autoConnectOnBoot) },
        )
        Spacer(Modifier.height(4.dp))
        QzyriumToggleRow(
            title = tr("Автообновление подписок", "Auto-update Subscriptions"),
            description = tr(
                "Автоматически обновлять устаревшие подписки при открытии приложения.",
                "Automatically refresh stale subscriptions when opening the app.",
            ),
            checked = settings.autoUpdateProfiles,
            onToggle = { onSetAutoUpdateProfiles(!settings.autoUpdateProfiles) },
        )
        if (isTv) {
            Spacer(Modifier.height(4.dp))
            QzyriumToggleRow(
                title = tr("Безопасные отступы TV (Overscan)", "TV Overscan Safe Area"),
                description = tr("Отступы по краям экрана телевизора.", "Safe margins around TV screen edges."),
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
                        text = tr("Версия приложения", "App Version"),
                        fontSize = 16.sp,
                        fontWeight = FontWeight.SemiBold,
                        color = c.foreground,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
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
                    contentDescription = tr("Что нового", "What's New"),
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
                        text = tr("Доступно обновление v$updateVersion", "Update v$updateVersion available"),
                        fontSize = 14.sp,
                        fontWeight = FontWeight.Medium,
                        color = c.success,
                        modifier = Modifier.align(Alignment.CenterVertically),
                    )
                    if (!updateUrl.isNullOrBlank()) {
                        val dlLabel = if (downloading) {
                            if (downloadProgress != null && downloadProgress > 0) {
                                tr("Загрузка $downloadProgress%", "Downloading $downloadProgress%")
                            } else {
                                tr("Загрузка…", "Downloading…")
                            }
                        } else {
                            tr("Установить", "Install")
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
                label = if (checking) tr("Проверка обновлений…", "Checking for updates…") else tr("Проверить обновления", "Check for updates"),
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
        title = "${tr("Что нового", "What's New")} · v$displayVer",
        onDismiss = onDismiss,
    ) {
        val notes = updateNotes?.takeIf { it.isNotBlank() } ?: if (hasNewRelease) {
            tr(
                "Доступно обновление v$displayVer. Подробный список изменений опубликован на странице релизов GitHub.",
                "Update v$displayVer is available. Full release notes are published on the GitHub Releases page.",
            )
        } else {
            tr(
                "• Обновлённый интерфейс Qzyrium Clash Blaze для Android и Android TV\n" +
                    "• Сворачиваемые категории прокси с точным порядком групп профиля\n" +
                    "• Быстрые правила маршрутизации, Split-Tunnel приложений и пресеты\n" +
                    "• Нативное ядро VPN + hev-socks5-tunnel и поддержка тем десктопа",
                "• Redesigned Qzyrium Clash Blaze UI for Android & Android TV\n" +
                    "• Collapsible proxy categories matching desktop group ordering\n" +
                    "• One-tap routing presets, per-app split tunneling & simple site rules\n" +
                    "• Native VPN core + hev-socks5-tunnel and Desktop JSON themes",
            )
        }
        Text(
            text = notes,
            fontSize = 15.sp,
            color = c.foreground,
            lineHeight = 22.sp,
        )
    }
}
