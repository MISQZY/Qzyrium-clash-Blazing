package com.qzyrium.vpn.ui.screens

import androidx.annotation.DrawableRes
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.ChevronRight
import androidx.compose.material.icons.rounded.KeyboardArrowDown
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
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.qzyrium.vpn.ui.components.DesktopSwitch
import com.qzyrium.vpn.ui.components.QzyriumFocusableCard
import com.qzyrium.vpn.ui.components.QzyriumModalDialog
import com.qzyrium.vpn.ui.components.dpadClickable
import com.qzyrium.vpn.ui.theme.LocalDeviceClass
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.UiDeviceClass
import com.qzyrium.vpn.ui.theme.mixColor
import com.qzyrium.vpn.ui.theme.tr

/**
 * Exact Desktop `setting_row` + `settings_select` dropdown control (`settings.rs` lines 3838-3858).
 * Works cleanly with both touch taps and Android TV D-Pad Enter/Select.
 */
@Composable
internal fun DesktopSelectSettingRow(
    title: String,
    hint: String,
    selectedId: String,
    options: List<Pair<String, String>>,
    onSelect: (String) -> Unit,
) {
    val c = LocalQzyriumColors.current
    val deviceClass = LocalDeviceClass.current
    val isPhone = deviceClass == UiDeviceClass.PHONE
    val isTv = deviceClass == UiDeviceClass.TV
    var expanded by remember { mutableStateOf(false) }
    var focused by remember { mutableStateOf(false) }
    val selectedLabel = options.firstOrNull { it.first.equals(selectedId, ignoreCase = true) }?.second ?: selectedId

    val dropdownBox: @Composable (Modifier) -> Unit = { boxMod ->
        Box(modifier = boxMod) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(if (isTv) 46.dp else 42.dp)
                    .clip(RoundedCornerShape(10.dp))
                    .background(
                        if (focused && isTv) mixColor(c.primary, 0.14f, c.muted) else c.muted.copy(alpha = 0.58f),
                    )
                    .then(
                        if (focused || expanded) {
                            Modifier.border(1.8.dp, c.primary, RoundedCornerShape(10.dp))
                        } else {
                            Modifier
                        },
                    )
                    .dpadClickable(onFocusChange = { focused = it }, onClick = { expanded = true })
                    .padding(horizontal = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Text(
                    text = selectedLabel,
                    fontSize = if (isTv) 15.sp else 14.sp,
                    fontWeight = FontWeight.Medium,
                    color = c.foreground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f).padding(end = 6.dp),
                )
                Icon(
                    imageVector = Icons.Rounded.KeyboardArrowDown,
                    contentDescription = null,
                    tint = if (focused) c.primary else c.mutedForeground,
                    modifier = Modifier.size(18.dp),
                )
            }

            if (!isTv) {
                DropdownMenu(
                    expanded = expanded,
                    onDismissRequest = { expanded = false },
                    containerColor = c.popover,
                ) {
                    options.forEach { (id, label) ->
                        val isSelected = id.equals(selectedId, ignoreCase = true)
                        DropdownMenuItem(
                            text = {
                                Row(
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                                ) {
                                    if (isSelected) {
                                        Icon(
                                            imageVector = Icons.Rounded.Check,
                                            contentDescription = null,
                                            tint = c.primary,
                                            modifier = Modifier.size(15.dp),
                                        )
                                    } else {
                                        Spacer(Modifier.size(15.dp))
                                    }
                                    Text(
                                        text = label,
                                        fontSize = 15.sp,
                                        fontWeight = if (isSelected) FontWeight.SemiBold else FontWeight.Normal,
                                        color = if (isSelected) c.primary else c.foreground,
                                    )
                                }
                            },
                            onClick = {
                                expanded = false
                                onSelect(id)
                            },
                        )
                    }
                }
            }
        }
    }

    // On Android TV, show clean 10-foot modal with top-right ✕ close button (no bottom Close button)
    if (isTv && expanded) {
        QzyriumModalDialog(
            title = title,
            onDismiss = { expanded = false },
            maxWidth = 420.dp,
        ) {
            options.forEach { (id, label) ->
                val isSelected = id.equals(selectedId, ignoreCase = true)
                QzyriumFocusableCard(
                    selected = isSelected,
                    cornerRadius = 10.dp,
                    contentPadding = 12.dp,
                    onClick = {
                        expanded = false
                        onSelect(id)
                    },
                ) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            text = label,
                            fontSize = 17.sp,
                            fontWeight = if (isSelected) FontWeight.SemiBold else FontWeight.Normal,
                            color = if (isSelected) c.primary else c.foreground,
                        )
                        if (isSelected) {
                            Icon(
                                imageVector = Icons.Rounded.Check,
                                contentDescription = null,
                                tint = c.primary,
                                modifier = Modifier.size(18.dp),
                            )
                        }
                    }
                }
            }
        }
    }

    if (isPhone) {
        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Column {
                Text(title, fontSize = 15.sp, fontWeight = FontWeight.Medium, color = c.foreground)
                Text(hint, fontSize = 13.sp, color = c.mutedForeground)
            }
            dropdownBox(Modifier.fillMaxWidth())
        }
    } else {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(modifier = Modifier.weight(1f).padding(end = 16.dp)) {
                Text(title, fontSize = 15.sp, fontWeight = FontWeight.Medium, color = c.foreground)
                Text(hint, fontSize = 13.sp, color = c.mutedForeground)
            }
            dropdownBox(Modifier.width(220.dp))
        }
    }
}

@Composable
internal fun CollapsibleSettingsGroupCard(
    @DrawableRes iconRes: Int,
    title: String,
    summary: String,
    expanded: Boolean,
    onToggle: () -> Unit,
    content: @Composable ColumnScope.() -> Unit,
) {
    val c = LocalQzyriumColors.current
    var headerFocused by remember { mutableStateOf(false) }
    val headerShape = RoundedCornerShape(10.dp)

    QzyriumFocusableCard(modifier = Modifier.fillMaxWidth()) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .clip(headerShape)
                .then(
                    if (headerFocused) {
                        Modifier
                            .background(mixColor(c.primary, 0.10f, c.card))
                            .border(1.6.dp, c.primary, headerShape)
                    } else {
                        Modifier
                    },
                )
                .dpadClickable(onFocusChange = { headerFocused = it }, onClick = onToggle)
                .padding(horizontal = 4.dp, vertical = 4.dp),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(
                modifier = Modifier.weight(1f).padding(end = 10.dp),
                verticalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                SettingsSectionHeader(
                    iconRes = iconRes,
                    title = title,
                )
                if (!expanded && summary.isNotBlank()) {
                    Text(
                        text = summary,
                        fontSize = 13.sp,
                        color = c.mutedForeground,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.padding(start = 24.dp),
                    )
                }
            }
            Icon(
                imageVector = if (expanded) Icons.Rounded.KeyboardArrowDown else Icons.Rounded.ChevronRight,
                contentDescription = if (expanded) tr("Свернуть", "Collapse") else tr("Развернуть", "Expand"),
                tint = if (expanded || headerFocused) c.primary else c.mutedForeground,
                modifier = Modifier.size(20.dp),
            )
        }

        AnimatedVisibility(
            visible = expanded,
            enter = expandVertically() + fadeIn(),
            exit = shrinkVertically() + fadeOut(),
        ) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(top = 10.dp),
                content = content,
            )
        }
    }
}

@Composable
internal fun SettingsSectionHeader(
    @DrawableRes iconRes: Int,
    title: String,
    modifier: Modifier = Modifier,
) {
    val c = LocalQzyriumColors.current
    Row(
        modifier = modifier,
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Icon(
            painter = painterResource(id = iconRes),
            contentDescription = null,
            tint = c.primary,
            modifier = Modifier.size(16.dp),
        )
        Text(
            text = title,
            fontSize = 15.sp,
            fontWeight = FontWeight.SemiBold,
            color = c.foreground,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
internal fun SettingsToggleRow(
    title: String,
    description: String,
    checked: Boolean,
    onToggle: () -> Unit,
) {
    val c = LocalQzyriumColors.current
    var focused by remember { mutableStateOf(false) }
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(8.dp))
            .then(
                if (focused) {
                    Modifier
                        .background(mixColor(c.primary, 0.08f, c.card))
                        .border(1.5.dp, c.primary, RoundedCornerShape(8.dp))
                } else {
                    Modifier
                },
            )
            .dpadClickable(onFocusChange = { focused = it }, onClick = onToggle)
            .padding(horizontal = 6.dp, vertical = 8.dp),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(modifier = Modifier.weight(1f).padding(end = 12.dp)) {
            Text(
                text = title,
                fontSize = 15.sp,
                fontWeight = FontWeight.Medium,
                color = c.foreground,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                text = description,
                fontSize = 13.sp,
                color = c.mutedForeground,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
        }
        DesktopSwitch(checked = checked, onCheckedChange = null, focusable = false)
    }
}
