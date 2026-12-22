package com.qzyrium.vpn.ui.components

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.focusable
import androidx.compose.foundation.gestures.animateScrollBy
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import com.qzyrium.vpn.R
import com.qzyrium.vpn.data.RoutingMode
import com.qzyrium.vpn.ui.theme.LocalDeviceClass
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.UiDeviceClass
import com.qzyrium.vpn.ui.theme.cardBorderColor
import com.qzyrium.vpn.ui.theme.mixColor
import com.qzyrium.vpn.ui.theme.tonalControlBg
import com.qzyrium.vpn.ui.theme.tonalThumbBg
import com.qzyrium.vpn.ui.theme.tonalTrackBg
import kotlinx.coroutines.launch
import com.qzyrium.vpn.ui.theme.resStr

/**
 * Sleek native segmented control (single recessed track + smooth elevated active thumb).
 * Replaces rows of 2-3 separate bordered buttons.
 */
@Composable
fun QzyriumSegmentedControl(
    options: List<String>,
    selectedIndex: Int,
    onSelect: (Int) -> Unit,
    modifier: Modifier = Modifier,
    accentSelected: Boolean = false,
) {
    val c = LocalQzyriumColors.current
    val isTv = LocalDeviceClass.current == UiDeviceClass.TV

    Row(
        modifier = modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(10.dp))
            .background(tonalTrackBg(c))
            .padding(3.dp),
        horizontalArrangement = Arrangement.spacedBy(3.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        options.forEachIndexed { idx, label ->
            val selected = idx == selectedIndex
            var focused by remember { mutableStateOf(false) }

            val thumbBg = tonalThumbBg(c)
            val bg = when {
                selected && accentSelected -> if (focused) mixColor(c.foreground, 0.14f, c.primary) else c.primary
                selected -> if (focused) mixColor(c.primary, 0.20f, thumbBg) else thumbBg
                focused -> c.primary.copy(alpha = 0.16f)
                else -> Color.Transparent
            }
            val fg = when {
                selected && accentSelected -> c.primaryForeground
                selected -> c.foreground
                focused -> c.foreground
                else -> c.mutedForeground
            }

            Box(
                modifier = Modifier
                    .weight(1f)
                    .dpadFocusableSurface(
                        focused = focused,
                        shape = RoundedCornerShape(8.dp),
                        backgroundColor = bg,
                        focusedBackgroundColor = bg,
                        focusedBorderColor = if (selected && accentSelected) c.foreground else c.primary,
                        focusedBorderWidth = 1.8.dp,
                    )
                    .dpadClickable(
                        onFocusChange = { focused = it },
                        onClick = { onSelect(idx) },
                    )
                    .padding(vertical = if (isTv) 10.dp else 8.dp, horizontal = 6.dp),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    text = label,
                    fontSize = if (isTv) 15.sp else 13.sp,
                    fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Medium,
                    color = fg,
                    maxLines = 1,
                    softWrap = false,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}

/**
 * Clean borderless filled search bar (no thick OutlinedTextField rectangle).
 */
@Composable
fun QzyriumSearchBar(
    value: String,
    onValueChange: (String) -> Unit,
    placeholder: String,
    modifier: Modifier = Modifier,
) {
    val c = LocalQzyriumColors.current
    var focused by remember { mutableStateOf(false) }

    Row(
        modifier = modifier
            .fillMaxWidth()
            .height(46.dp)
            .clip(RoundedCornerShape(12.dp))
            .background(c.card)
            .border(
                width = if (focused) 1.2.dp else 1.dp,
                color = if (focused) c.primary.copy(alpha = 0.65f) else cardBorderColor(c),
                shape = RoundedCornerShape(12.dp),
            )
            .padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Icon(
            imageVector = Icons.Rounded.Search,
            contentDescription = null,
            tint = if (focused) c.primary else c.mutedForeground,
            modifier = Modifier.size(18.dp),
        )
        Box(
            modifier = Modifier.weight(1f),
            contentAlignment = Alignment.CenterStart,
        ) {
            if (value.isEmpty()) {
                Text(
                    text = placeholder,
                    fontSize = 15.sp,
                    color = c.mutedForeground,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            BasicTextField(
                value = value,
                onValueChange = onValueChange,
                singleLine = true,
                textStyle = TextStyle(
                    color = c.foreground,
                    fontSize = 15.sp,
                    fontFamily = FontFamily.SansSerif,
                ),
                cursorBrush = SolidColor(c.primary),
                modifier = Modifier
                    .fillMaxWidth()
                    .onFocusChanged { focused = it.isFocused },
            )
        }
        if (value.isNotEmpty()) {
            QzyriumIconButton(
                icon = Icons.Rounded.Close,
                contentDescription = resStr(R.string.common_clear),
                onClick = { onValueChange("") },
                size = 28.dp,
                iconSize = 15.dp,
            )
        }
    }
}

/**
 * Clean modern modal dialog with a borderless circular `✕` close icon in the top-right corner
 * and no redundant bottom "Close/Cancel" button clutter.
 */
@Composable
fun QzyriumModalDialog(
    title: String,
    onDismiss: () -> Unit,
    primaryActionLabel: String? = null,
    onPrimaryAction: (() -> Unit)? = null,
    maxWidth: Dp = 460.dp,
    scrollable: Boolean = true,
    content: @Composable ColumnScope.() -> Unit,
) {
    val c = LocalQzyriumColors.current
    val isTv = LocalDeviceClass.current == UiDeviceClass.TV

    Dialog(
        onDismissRequest = onDismiss,
        properties = DialogProperties(
            usePlatformDefaultWidth = false,
            dismissOnClickOutside = true,
            dismissOnBackPress = true,
        ),
    ) {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .imePadding()
                .navigationBarsPadding(),
            contentAlignment = Alignment.Center,
        ) {
            Box(
                modifier = Modifier
                    .matchParentSize()
                    .pointerInput(onDismiss) {
                        detectTapGestures { onDismiss() }
                    },
            )
            Surface(
                modifier = Modifier
                    .padding(vertical = 12.dp)
                    .fillMaxWidth(if (isTv) 0.56f else 0.92f)
                    .widthIn(max = maxWidth)
                    .heightIn(max = if (isTv) 480.dp else 640.dp)
                    .pointerInput(Unit) {
                        detectTapGestures { }
                    },
                shape = RoundedCornerShape(20.dp),
                color = c.popover,
                border = BorderStroke(1.dp, cardBorderColor(c)),
            ) {
            Column(modifier = Modifier.fillMaxWidth()) {
                // Header: Title on left + borderless circular `✕` in top-right
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(start = 20.dp, end = 12.dp, top = 14.dp, bottom = 10.dp),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = title,
                        fontSize = if (isTv) 19.sp else 18.sp,
                        fontWeight = FontWeight.SemiBold,
                        color = c.foreground,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f).padding(end = 8.dp),
                    )
                    QzyriumIconButton(
                        icon = Icons.Rounded.Close,
                        contentDescription = resStr(R.string.common_close),
                        onClick = onDismiss,
                        size = 40.dp,
                        iconSize = 18.dp,
                    )
                }

                val scrollState = if (scrollable) rememberScrollState() else null
                val coroutineScope = rememberCoroutineScope()
                val scrollStepPx = with(LocalDensity.current) { 120.dp.toPx() }
                var scrollBodyFocused by remember { mutableStateOf(false) }

                val bodyMod = Modifier
                    .weight(1f, fill = false)
                    .fillMaxWidth()
                    .then(
                        if (scrollState != null) {
                            Modifier
                                .then(
                                    if (isTv && scrollState.maxValue > 0) {
                                        Modifier
                                            .then(
                                                if (scrollBodyFocused) {
                                                    Modifier.border(
                                                        1.5.dp,
                                                        c.primary.copy(alpha = 0.65f),
                                                        RoundedCornerShape(12.dp),
                                                    )
                                                } else {
                                                    Modifier
                                                },
                                            )
                                            .onFocusChanged { scrollBodyFocused = it.isFocused }
                                            .onPreviewKeyEvent { event ->
                                                if (!scrollBodyFocused || event.type != KeyEventType.KeyDown) {
                                                    return@onPreviewKeyEvent false
                                                }
                                                when (event.key) {
                                                    Key.DirectionDown -> if (scrollState.canScrollForward) {
                                                        coroutineScope.launch {
                                                            scrollState.animateScrollBy(scrollStepPx)
                                                        }
                                                        true
                                                    } else {
                                                        false
                                                    }
                                                    Key.DirectionUp -> if (scrollState.canScrollBackward) {
                                                        coroutineScope.launch {
                                                            scrollState.animateScrollBy(-scrollStepPx)
                                                        }
                                                        true
                                                    } else {
                                                        false
                                                    }
                                                    else -> false
                                                }
                                            }
                                            .focusable()
                                    } else {
                                        Modifier
                                    },
                                )
                                .verticalScroll(scrollState)
                        } else {
                            Modifier
                        },
                    )
                    .padding(horizontal = 20.dp, vertical = 12.dp)

                Column(
                    modifier = bodyMod,
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                    content = content,
                )

                if (primaryActionLabel != null && onPrimaryAction != null) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(start = 20.dp, end = 20.dp, bottom = 16.dp, top = 4.dp),
                        horizontalArrangement = Arrangement.End,
                    ) {
                        QzyriumFocusableChip(
                            label = primaryActionLabel,
                            active = true,
                            onClick = onPrimaryAction,
                        )
                    }
                }
            }
        }
        }
    }
}

/**
 * Borderless recessed Rule / Global compact icon toggle (`sidebar.rs`).
 */
@Composable
fun DesktopRoutingToggle(
    selected: RoutingMode,
    onSelect: (RoutingMode) -> Unit,
    modifier: Modifier = Modifier,
) {
    val c = LocalQzyriumColors.current
    Row(
        modifier = modifier
            .clip(RoundedCornerShape(9.dp))
            .background(tonalTrackBg(c))
            .padding(3.dp),
        horizontalArrangement = Arrangement.spacedBy(2.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        RoutingToggleIconButton(
            iconRes = R.drawable.ic_tabler_route,
            contentDescription = resStr(R.string.adaptive_rule),
            active = selected == RoutingMode.RULE,
            onClick = { onSelect(RoutingMode.RULE) },
        )
        RoutingToggleIconButton(
            iconRes = R.drawable.ic_tabler_world,
            contentDescription = resStr(R.string.adaptive_global),
            active = selected == RoutingMode.GLOBAL,
            onClick = { onSelect(RoutingMode.GLOBAL) },
        )
    }
}

@Composable
private fun RoutingToggleIconButton(
    iconRes: Int,
    contentDescription: String,
    active: Boolean,
    onClick: () -> Unit,
) {
    val c = LocalQzyriumColors.current
    var focused by remember { mutableStateOf(false) }
    val thumbBg = tonalThumbBg(c)
    Box(
        modifier = Modifier
            .size(width = 32.dp, height = 28.dp)
            .dpadFocusableSurface(
                focused = focused,
                shape = RoundedCornerShape(7.dp),
                backgroundColor = if (active) thumbBg else Color.Transparent,
                focusedBackgroundColor = if (active) thumbBg else Color.Transparent,
                focusedBorderColor = c.primary,
                focusedBorderWidth = 1.5.dp,
            )
            .dpadClickable(onFocusChange = { focused = it }, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            painter = painterResource(id = iconRes),
            contentDescription = contentDescription,
            tint = if (active) c.primary else c.mutedForeground,
            modifier = Modifier.size(16.dp),
        )
    }
}

@Composable
fun DesktopSwitch(
    checked: Boolean,
    onCheckedChange: ((Boolean) -> Unit)?,
    modifier: Modifier = Modifier,
    focusable: Boolean = onCheckedChange != null,
) {
    val c = LocalQzyriumColors.current
    var focused by remember { mutableStateOf(false) }
    Switch(
        checked = checked,
        onCheckedChange = if (focusable) onCheckedChange else null,
        modifier = modifier
            .then(
                if (!focusable) {
                    Modifier.focusProperties { canFocus = false }
                } else {
                    Modifier
                        .onFocusChanged { focused = it.isFocused || it.hasFocus }
                        .then(
                            if (focused) {
                                Modifier.border(2.dp, c.primary, RoundedCornerShape(99.dp))
                            } else {
                                Modifier
                            },
                        )
                },
            ),
        colors = SwitchDefaults.colors(
            checkedThumbColor = c.primaryForeground,
            checkedTrackColor = c.primary,
            checkedBorderColor = Color.Transparent,
            uncheckedThumbColor = c.mutedForeground,
            uncheckedTrackColor = tonalControlBg(c),
            uncheckedBorderColor = Color.Transparent,
        ),
    )
}

@Composable
fun DesktopTextField(
    value: String,
    onValueChange: (String) -> Unit,
    modifier: Modifier = Modifier,
    placeholder: String? = null,
    label: String? = null,
    singleLine: Boolean = true,
    minLines: Int = 1,
    maxLines: Int = if (singleLine) 1 else Int.MAX_VALUE,
    monospace: Boolean = false,
    keyboardOptions: KeyboardOptions = KeyboardOptions.Default,
    visualTransformation: VisualTransformation = VisualTransformation.None,
) {
    val c = LocalQzyriumColors.current
    OutlinedTextField(
        value = value,
        onValueChange = onValueChange,
        singleLine = singleLine,
        minLines = minLines,
        maxLines = maxLines,
        keyboardOptions = keyboardOptions,
        visualTransformation = visualTransformation,
        textStyle = TextStyle(
            color = c.foreground,
            fontSize = 15.sp,
            fontFamily = if (monospace) FontFamily.Monospace else FontFamily.SansSerif,
        ),
        placeholder = placeholder?.let {
            { Text(it, color = c.mutedForeground, fontSize = 15.sp, maxLines = 1, overflow = TextOverflow.Ellipsis) }
        },
        label = label?.let {
            { Text(it, color = c.mutedForeground, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis) }
        },
        shape = RoundedCornerShape(10.dp),
        colors = OutlinedTextFieldDefaults.colors(
            focusedBorderColor = c.primary,
            unfocusedBorderColor = cardBorderColor(c),
            focusedContainerColor = c.background,
            unfocusedContainerColor = c.background,
            cursorColor = c.primary,
            focusedTextColor = c.foreground,
            unfocusedTextColor = c.foreground,
        ),
        modifier = modifier,
    )
}
