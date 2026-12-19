package com.qzyrium.vpn.ui.screens

import androidx.annotation.DrawableRes
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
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
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.qzyrium.vpn.ui.components.QzyriumFocusableCard
import com.qzyrium.vpn.ui.components.QzyriumModalDialog
import com.qzyrium.vpn.ui.components.QzyriumToggleRow
import com.qzyrium.vpn.ui.components.dpadClickable
import com.qzyrium.vpn.ui.components.dpadFocusableSurface
import com.qzyrium.vpn.ui.theme.LocalDeviceClass
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.UiDeviceClass
import com.qzyrium.vpn.ui.theme.mixColor
import com.qzyrium.vpn.ui.theme.tr

@Immutable
internal data class SelectOptionItem(
    val id: String,
    val label: String,
    val icon: ImageVector? = null,
)

@Immutable
internal data class SelectOptionGroup(
    val header: String? = null,
    val options: List<SelectOptionItem>,
)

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
    val groups = remember(options) {
        listOf(SelectOptionGroup(header = null, options = options.map { SelectOptionItem(it.first, it.second) }))
    }
    DesktopGroupedSelectSettingRow(
        title = title,
        hint = hint,
        selectedId = selectedId,
        groups = groups,
        onSelect = onSelect,
    )
}

@Composable
internal fun DesktopGroupedSelectSettingRow(
    title: String,
    hint: String,
    selectedId: String,
    groups: List<SelectOptionGroup>,
    onSelect: (String) -> Unit,
) {
    val c = LocalQzyriumColors.current
    val deviceClass = LocalDeviceClass.current
    val isPhone = deviceClass == UiDeviceClass.PHONE
    val isTv = deviceClass == UiDeviceClass.TV
    var expanded by remember { mutableStateOf(false) }
    var focused by remember { mutableStateOf(false) }
    val selectedOption = remember(groups, selectedId) {
        groups.asSequence()
            .flatMap { it.options.asSequence() }
            .firstOrNull { it.id.equals(selectedId, ignoreCase = true) }
    }
    val selectedLabel = selectedOption?.label ?: selectedId

    val dropdownBox: @Composable (Modifier) -> Unit = { boxMod ->
        Box(modifier = boxMod) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(if (isTv) 46.dp else 42.dp)
                    .dpadFocusableSurface(
                        focused = focused || expanded,
                        shape = RoundedCornerShape(10.dp),
                        backgroundColor = c.muted.copy(alpha = 0.58f),
                        focusedBackgroundColor = if (focused && isTv) mixColor(c.primary, 0.14f, c.muted) else c.muted.copy(alpha = 0.58f),
                        focusedBorderColor = c.primary,
                        focusedBorderWidth = 1.8.dp,
                    )
                    .dpadClickable(onFocusChange = { focused = it }, onClick = { expanded = true })
                    .padding(horizontal = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Row(
                    modifier = Modifier.weight(1f).padding(end = 6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    selectedOption?.icon?.let { icon ->
                        Icon(
                            imageVector = icon,
                            contentDescription = null,
                            tint = c.primary,
                            modifier = Modifier.size(16.dp),
                        )
                    }
                    Text(
                        text = selectedLabel,
                        fontSize = if (isTv) 15.sp else 14.sp,
                        fontWeight = FontWeight.Medium,
                        color = c.foreground,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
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
                    groups.forEachIndexed { groupIdx, group ->
                        if (group.options.isEmpty()) return@forEachIndexed
                        if (groupIdx > 0) {
                            HorizontalDivider(
                                thickness = 0.5.dp,
                                color = c.border.copy(alpha = 0.6f),
                                modifier = Modifier.padding(vertical = 4.dp),
                            )
                        }
                        group.header?.takeIf { it.isNotBlank() }?.let { headerText ->
                            Text(
                                text = headerText.uppercase(),
                                fontSize = 11.sp,
                                fontWeight = FontWeight.SemiBold,
                                color = c.mutedForeground,
                                modifier = Modifier.padding(horizontal = 14.dp, vertical = 4.dp),
                            )
                        }
                        group.options.forEach { option ->
                            val isSelected = option.id.equals(selectedId, ignoreCase = true)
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
                                        option.icon?.let { icon ->
                                            Icon(
                                                imageVector = icon,
                                                contentDescription = null,
                                                tint = if (isSelected) c.primary else c.mutedForeground,
                                                modifier = Modifier.size(16.dp),
                                            )
                                        }
                                        Text(
                                            text = option.label,
                                            fontSize = 15.sp,
                                            fontWeight = if (isSelected) FontWeight.SemiBold else FontWeight.Normal,
                                            color = if (isSelected) c.primary else c.foreground,
                                        )
                                    }
                                },
                                onClick = {
                                    expanded = false
                                    onSelect(option.id)
                                },
                            )
                        }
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
            groups.forEach { group ->
                if (group.options.isEmpty()) return@forEach
                group.header?.takeIf { it.isNotBlank() }?.let { headerText ->
                    Text(
                        text = headerText.uppercase(),
                        fontSize = 12.sp,
                        fontWeight = FontWeight.SemiBold,
                        color = c.mutedForeground,
                        modifier = Modifier.padding(top = 6.dp, bottom = 2.dp),
                    )
                }
                group.options.forEach { option ->
                    val isSelected = option.id.equals(selectedId, ignoreCase = true)
                    QzyriumFocusableCard(
                        selected = isSelected,
                        cornerRadius = 10.dp,
                        contentPadding = 12.dp,
                        onClick = {
                            expanded = false
                            onSelect(option.id)
                        },
                    ) {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.SpaceBetween,
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Row(
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(10.dp),
                                modifier = Modifier.weight(1f),
                            ) {
                                option.icon?.let { icon ->
                                    Icon(
                                        imageVector = icon,
                                        contentDescription = null,
                                        tint = if (isSelected) c.primary else c.mutedForeground,
                                        modifier = Modifier.size(18.dp),
                                    )
                                }
                                Text(
                                    text = option.label,
                                    fontSize = 17.sp,
                                    fontWeight = if (isSelected) FontWeight.SemiBold else FontWeight.Normal,
                                    color = if (isSelected) c.primary else c.foreground,
                                )
                            }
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
                .dpadFocusableSurface(
                    focused = headerFocused,
                    shape = headerShape,
                    focusedBackgroundColor = mixColor(c.primary, 0.10f, c.card),
                    focusedBorderColor = c.primary,
                    focusedBorderWidth = 1.6.dp,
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
    QzyriumToggleRow(
        title = title,
        description = description,
        checked = checked,
        onToggle = onToggle,
    )
}
