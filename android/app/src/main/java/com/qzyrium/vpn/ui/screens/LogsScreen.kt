package com.qzyrium.vpn.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.focusable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.DeleteSweep
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Terminal
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.qzyrium.vpn.NativeCore
import com.qzyrium.vpn.ui.QzyriumUiState
import com.qzyrium.vpn.ui.components.QzyriumEmptyState
import com.qzyrium.vpn.ui.components.QzyriumIconButton
import com.qzyrium.vpn.ui.components.QzyriumSegmentedControl
import com.qzyrium.vpn.ui.components.SectionTitle
import com.qzyrium.vpn.ui.theme.LocalDeviceClass
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.UiDeviceClass
import com.qzyrium.vpn.ui.theme.mixColor
import com.qzyrium.vpn.ui.theme.tr

private fun formatEntriesCountRu(n: Int): String {
    val mod100 = n % 100
    val mod10 = n % 10
    val word = when {
        mod100 in 11..14 -> "записей"
        mod10 == 1 -> "запись"
        mod10 in 2..4 -> "записи"
        else -> "записей"
    }
    return "$n $word"
}

@Composable
fun LogsScreen(
    state: QzyriumUiState,
    onTogglePause: () -> Unit,
    onClear: () -> Unit,
) {
    val c = LocalQzyriumColors.current
    val deviceClass = LocalDeviceClass.current
    val isTv = deviceClass == UiDeviceClass.TV
    val isPhone = deviceClass == UiDeviceClass.PHONE
    var levelIdx by remember { mutableIntStateOf(0) } // 0=all, 1=info, 2=warning, 3=error, 4=debug

    val levelFilter = when (levelIdx) {
        1 -> "info"
        2 -> "warning"
        3 -> "error"
        4 -> "debug"
        else -> "all"
    }

    val filtered = remember(state.logs, levelFilter) {
        val base = if (levelFilter == "all") {
            state.logs
        } else {
            state.logs.filter { it.level.equals(levelFilter, ignoreCase = true) }
        }
        base.asReversed()
    }

    val countText = tr(
        formatEntriesCountRu(filtered.size),
        "${filtered.size} ${if (filtered.size == 1) "entry" else "entries"}",
    )
    val pausedSuffix = if (state.logsPaused) " · ${tr("пауза", "paused")}" else ""
    val subtitleText = "$countText$pausedSuffix"

    val allLabel = tr("Все", "All")
    val levelTabs = remember(allLabel) { listOf(allLabel, "Info", "Warn", "Error", "Debug") }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(horizontal = if (isTv) 28.dp else 16.dp, vertical = 14.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (isPhone) {
                Text(
                    text = subtitleText,
                    fontSize = 14.sp,
                    color = c.mutedForeground,
                    modifier = Modifier.weight(1f).padding(end = 8.dp),
                )
            } else {
                SectionTitle(
                    title = tr("Логи", "Logs"),
                    subtitle = subtitleText,
                    modifier = Modifier.weight(1f).padding(end = 8.dp),
                )
            }
            Row(verticalAlignment = Alignment.CenterVertically) {
                QzyriumIconButton(
                    icon = if (state.logsPaused) Icons.Rounded.PlayArrow else Icons.Rounded.Pause,
                    contentDescription = if (state.logsPaused) tr("Продолжить", "Resume") else tr("Пауза", "Pause"),
                    active = state.logsPaused,
                    onClick = onTogglePause,
                )
                QzyriumIconButton(
                    icon = Icons.Rounded.DeleteSweep,
                    contentDescription = tr("Очистить", "Clear"),
                    tint = if (state.logs.isNotEmpty()) c.mutedForeground else c.mutedForeground.copy(alpha = 0.4f),
                    enabled = isTv || state.logs.isNotEmpty(),
                    onClick = { if (state.logs.isNotEmpty()) onClear() },
                )
            }
        }

        QzyriumSegmentedControl(
            options = levelTabs,
            selectedIndex = levelIdx,
            onSelect = { levelIdx = it },
        )

        if (filtered.isEmpty()) {
            val hasUnfiltered = state.logs.isNotEmpty()
            QzyriumEmptyState(
                icon = Icons.Rounded.Terminal,
                title = if (hasUnfiltered) tr("Совпадений не найдено", "No matches") else tr("Логи пусты", "No log entries"),
                subtitle = if (hasUnfiltered) {
                    tr("Нет записей выбранного уровня.", "No log entries match the selected level.")
                } else {
                    tr("События ядра Mihomo появятся здесь после запуска VPN.", "Mihomo core events will appear here once connected.")
                },
            )
        } else {
            val listContent: @Composable () -> Unit = {
                LazyColumn(
                    modifier = Modifier
                        .fillMaxSize()
                        .clip(RoundedCornerShape(14.dp))
                        .background(c.card),
                    contentPadding = PaddingValues(vertical = 6.dp),
                    verticalArrangement = Arrangement.spacedBy(2.dp),
                ) {
                    itemsIndexed(filtered, key = { _, e -> e.id }) { _, entry ->
                        val (lvlBadge, lvlColor) = when (entry.level.lowercase()) {
                            "error" -> "ERROR" to c.logError
                            "warning" -> "WARN" to c.logWarning
                            "debug" -> "DEBUG" to c.logDebug
                            else -> "INFO" to c.logInfo
                        }
                        var focused by remember { mutableStateOf(false) }
                        val rowShape = RoundedCornerShape(8.dp)
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clip(rowShape)
                                .background(if (focused) mixColor(c.primary, 0.14f, c.card) else Color.Transparent)
                                .then(
                                    if (focused) Modifier.border(1.5.dp, c.primary, rowShape) else Modifier,
                                )
                                .then(
                                    if (isTv) {
                                        Modifier
                                            .onFocusChanged { focused = it.isFocused }
                                            .focusable()
                                    } else {
                                        Modifier
                                    },
                                )
                                .padding(horizontal = 12.dp, vertical = 7.dp),
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            verticalAlignment = Alignment.Top,
                        ) {
                            Text(
                                text = entry.time,
                                fontFamily = FontFamily.Monospace,
                                fontSize = 13.sp,
                                color = c.mutedForeground,
                            )
                            Text(
                                text = lvlBadge,
                                fontFamily = FontFamily.Monospace,
                                fontSize = 13.sp,
                                fontWeight = FontWeight.Bold,
                                color = lvlColor,
                            )
                            val parsed = remember(entry.payload) {
                                NativeCore.safeParseMihomoLogLine(entry.payload)
                            }
                            val highlightedPayload = remember(parsed, c) {
                                buildAnnotatedString {
                                    if (parsed.parts.isEmpty()) {
                                        append(parsed.message.ifEmpty { entry.payload })
                                    } else {
                                        for (part in parsed.parts) {
                                            if (part.text.isEmpty()) continue
                                            val partColor = when (part.kind) {
                                                "source" -> c.logInfo
                                                "arrow" -> c.mutedForeground
                                                "destination" -> c.logDestination
                                                "rule" -> c.logRule
                                                "proxy" -> c.logProxy
                                                "node" -> c.logNode
                                                else -> c.foreground
                                            }
                                            withStyle(SpanStyle(color = partColor)) {
                                                append(part.text)
                                            }
                                        }
                                    }
                                }
                            }
                            Text(
                                text = highlightedPayload,
                                fontFamily = FontFamily.Monospace,
                                fontSize = 13.sp,
                                lineHeight = 18.sp,
                                color = c.foreground,
                                modifier = Modifier.weight(1f),
                            )
                        }
                    }
                }
            }
            if (isTv) {
                listContent()
            } else {
                SelectionContainer { listContent() }
            }
        }
    }
}
