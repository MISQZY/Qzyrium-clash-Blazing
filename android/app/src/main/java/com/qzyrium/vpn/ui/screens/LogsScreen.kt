package com.qzyrium.vpn.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.DeleteSweep
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Terminal
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.qzyrium.vpn.NativeCore
import com.qzyrium.vpn.ParsedMihomoLog
import com.qzyrium.vpn.data.LogEntry
import com.qzyrium.vpn.ui.QzyriumUiState
import com.qzyrium.vpn.ui.components.QzyriumEmptyState
import com.qzyrium.vpn.ui.components.QzyriumIconButton
import com.qzyrium.vpn.ui.components.QzyriumSegmentedControl
import com.qzyrium.vpn.ui.components.SectionTitle
import com.qzyrium.vpn.ui.components.tvFocusableListRow
import com.qzyrium.vpn.ui.theme.LocalDeviceClass
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.QzyriumColors
import com.qzyrium.vpn.ui.theme.UiDeviceClass
import com.qzyrium.vpn.ui.theme.tr
import com.qzyrium.vpn.ui.theme.trCount

private val LogsListShape = RoundedCornerShape(14.dp)

@Immutable
private data class LogsUiSlice(
    val logs: List<LogEntry>,
    val logsPaused: Boolean,
)

@Immutable
private data class PreparedLogRow(
    val id: Long,
    val time: String,
    val levelBadge: String,
    val levelColor: Color,
    val highlightedPayload: AnnotatedString,
)

private fun buildHighlightedLogPayload(
    parsed: ParsedMihomoLog,
    rawPayload: String,
    c: QzyriumColors,
): AnnotatedString = buildAnnotatedString {
    if (parsed.parts.isEmpty()) {
        append(parsed.message.ifEmpty { rawPayload })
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

@Composable
fun LogsScreen(
    state: QzyriumUiState,
    onTogglePause: () -> Unit,
    onClear: () -> Unit,
) {
    // Isolate LogsScreenContent from 1-second VPN traffic/connection ticks in QzyriumUiState.
    val slice = remember(state.logs, state.logsPaused) {
        LogsUiSlice(
            logs = state.logs,
            logsPaused = state.logsPaused,
        )
    }

    LogsScreenContent(
        slice = slice,
        onTogglePause = onTogglePause,
        onClear = onClear,
    )
}

@Composable
private fun LogsScreenContent(
    slice: LogsUiSlice,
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

    // Cache JNI-parsed lines & styled payloads by LogEntry.id so scrolling never invokes NativeCore.
    val parseCache = remember { HashMap<Long, ParsedMihomoLog>() }
    val annotatedCache = remember(c) { HashMap<Long, AnnotatedString>() }

    val preparedLogs = remember(slice.logs, levelFilter, c) {
        if (slice.logs.isEmpty()) {
            parseCache.clear()
            annotatedCache.clear()
            return@remember emptyList<PreparedLogRow>()
        }
        if (parseCache.size > slice.logs.size + 256) {
            val activeIds = slice.logs.mapTo(HashSet(slice.logs.size)) { it.id }
            parseCache.keys.retainAll(activeIds)
            annotatedCache.keys.retainAll(activeIds)
        }
        val base = if (levelFilter == "all") {
            slice.logs
        } else {
            slice.logs.filter { it.level.equals(levelFilter, ignoreCase = true) }
        }
        val result = ArrayList<PreparedLogRow>(base.size)
        for (i in base.lastIndex downTo 0) {
            val entry = base[i]
            val parsed = parseCache.getOrPut(entry.id) {
                NativeCore.safeParseMihomoLogLine(entry.payload)
            }
            val highlighted = annotatedCache.getOrPut(entry.id) {
                buildHighlightedLogPayload(parsed, entry.payload, c)
            }
            val (lvlBadge, lvlColor) = when (entry.level.lowercase()) {
                "error" -> "ERROR" to c.logError
                "warning" -> "WARN" to c.logWarning
                "debug" -> "DEBUG" to c.logDebug
                else -> "INFO" to c.logInfo
            }
            result.add(
                PreparedLogRow(
                    id = entry.id,
                    time = entry.time,
                    levelBadge = lvlBadge,
                    levelColor = lvlColor,
                    highlightedPayload = highlighted,
                ),
            )
        }
        result
    }

    val countText = trCount(preparedLogs.size, "запись", "записи", "записей", "entry", "entries")
    val pausedSuffix = if (slice.logsPaused) " · ${tr("пауза", "paused")}" else ""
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
                    icon = if (slice.logsPaused) Icons.Rounded.PlayArrow else Icons.Rounded.Pause,
                    contentDescription = if (slice.logsPaused) tr("Продолжить", "Resume") else tr("Пауза", "Pause"),
                    active = slice.logsPaused,
                    onClick = onTogglePause,
                )
                QzyriumIconButton(
                    icon = Icons.Rounded.DeleteSweep,
                    contentDescription = tr("Очистить", "Clear"),
                    tint = if (slice.logs.isNotEmpty()) c.mutedForeground else c.mutedForeground.copy(alpha = 0.4f),
                    enabled = isTv || slice.logs.isNotEmpty(),
                    onClick = { if (slice.logs.isNotEmpty()) onClear() },
                )
            }
        }

        QzyriumSegmentedControl(
            options = levelTabs,
            selectedIndex = levelIdx,
            onSelect = { levelIdx = it },
        )

        if (preparedLogs.isEmpty()) {
            val hasUnfiltered = slice.logs.isNotEmpty()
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
                        .clip(LogsListShape)
                        .background(c.card),
                    contentPadding = PaddingValues(vertical = 6.dp),
                    verticalArrangement = Arrangement.spacedBy(2.dp),
                ) {
                    items(
                        items = preparedLogs,
                        key = { it.id },
                        contentType = { "log-row" },
                    ) { row ->
                        Row(
                            modifier = Modifier
                                .tvFocusableListRow(
                                    focusableWhenReadOnly = isTv,
                                    cornerRadius = 8.dp,
                                    focusedBorderWidth = 1.5.dp,
                                )
                                .padding(horizontal = 12.dp, vertical = 7.dp),
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            verticalAlignment = Alignment.Top,
                        ) {
                            Text(
                                text = row.time,
                                fontFamily = FontFamily.Monospace,
                                fontSize = 13.sp,
                                color = c.mutedForeground,
                            )
                            Text(
                                text = row.levelBadge,
                                fontFamily = FontFamily.Monospace,
                                fontSize = 13.sp,
                                fontWeight = FontWeight.Bold,
                                color = row.levelColor,
                            )
                            Text(
                                text = row.highlightedPayload,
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
