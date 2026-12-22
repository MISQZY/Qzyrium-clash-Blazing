package com.qzyrium.vpn.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.OpenInNew
import androidx.compose.material.icons.rounded.Campaign
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Code
import androidx.compose.material.icons.rounded.DeleteOutline
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.WarningAmber
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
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
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.qzyrium.vpn.core.SafeImageLoader
import com.qzyrium.vpn.data.ProfileItem
import com.qzyrium.vpn.ui.components.ProfileAvatar
import com.qzyrium.vpn.ui.components.QzyriumFocusableCard
import com.qzyrium.vpn.ui.components.QzyriumFocusableChip
import com.qzyrium.vpn.ui.components.QzyriumIconButton
import com.qzyrium.vpn.ui.theme.LocalIsRussian
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.tr
import java.net.URI
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

private val ruDateFormat = object : ThreadLocal<SimpleDateFormat>() {
    override fun initialValue(): SimpleDateFormat =
        SimpleDateFormat("dd.MM.yyyy HH:mm", Locale.forLanguageTag("ru"))
}

private val enDateFormat = object : ThreadLocal<SimpleDateFormat>() {
    override fun initialValue(): SimpleDateFormat =
        SimpleDateFormat("MMM d, yyyy HH:mm", Locale.US)
}

private fun extractProfileHost(url: String?): String? {
    if (url.isNullOrBlank()) return null
    return runCatching {
        URI(url.trim()).host?.takeIf { it.isNotBlank() }
    }.getOrNull() ?: url.trim()
}

private fun formatUpdatedTimestamp(millis: Long, isRu: Boolean): String {
    if (millis <= 0L) return "—"
    return runCatching {
        val fmt = if (isRu) ruDateFormat.get() else enDateFormat.get()
        fmt?.format(Date(millis)) ?: "—"
    }.getOrDefault("—")
}

/**
 * Single-layer Desktop-inspired Profile card:
 * No nested bordered inner box, no bordered icon squares, no boxed active badge.
 * Clean typographic hierarchy + hairline separation + borderless ghost utility icons.
 */
@Composable
internal fun CleanProfileCard(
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
    val isRu = LocalIsRussian.current
    val isRemote = !profile.url.isNullOrBlank()
    val hostSubtitle = remember(profile.url) { extractProfileHost(profile.url) }
    val updatedLabel = remember(profile.updatedAt, isRu) { formatUpdatedTimestamp(profile.updatedAt, isRu) }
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
                ProfileSubscriptionMetrics(usage = profile.usage, updatedAt = profile.updatedAt)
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
                            cornerRadius = 99.dp,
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
