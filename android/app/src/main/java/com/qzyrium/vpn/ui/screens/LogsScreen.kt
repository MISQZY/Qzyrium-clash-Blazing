package com.qzyrium.vpn.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.border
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
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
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
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.qzyrium.vpn.NativeCore
import com.qzyrium.vpn.ParsedMihomoLog
import com.qzyrium.vpn.data.LogEntry
import com.qzyrium.vpn.ui.components.QzyriumEmptyState
import com.qzyrium.vpn.ui.components.QzyriumIconButton
import com.qzyrium.vpn.ui.components.QzyriumSegmentedControl
import com.qzyrium.vpn.ui.components.SectionTitle
import com.qzyrium.vpn.ui.components.tvFocusableListRow
import com.qzyrium.vpn.ui.theme.LocalDeviceClass
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.QzyriumColors
import com.qzyrium.vpn.ui.theme.UiDeviceClass
import com.qzyrium.vpn.ui.theme.cardBorderColor
import com.qzyrium.vpn.ui.theme.dividerColor
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.withContext
import java.util.concurrent.ConcurrentHashMap
import com.qzyrium.vpn.R
import com.qzyrium.vpn.ui.theme.resStr
import com.qzyrium.vpn.ui.theme.resPlural

private val LogsListShape = RoundedCornerShape(14.dp)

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
    logsFlow: StateFlow<List<LogEntry>>,
    logsPaused: Boolean,
    onTogglePause: () -> Unit,
    onClear: () -> Unit,
) {
    val logs by logsFlow.collectAsStateWithLifecycle()

    LogsScreenContent(
        logs = logs,
        logsPaused = logsPaused,
        onTogglePause = onTogglePause,
        onClear = onClear,
    )
}

@Composable
private fun LogsScreenContent(
    logs: List<LogEntry>,
    logsPaused: Boolean,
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

    // Cache JNI-parsed lines & styled payloads off-main-thread on Dispatchers.Default (zero mutation during composition).
    val parseCache = remember { ConcurrentHashMap<Long, ParsedMihomoLog>() }
    val annotatedCache = remember(c) { ConcurrentHashMap<Long, AnnotatedString>() }
    var preparedLogs by remember { mutableStateOf<List<PreparedLogRow>>(emptyList()) }

    LaunchedEffect(logs, levelFilter, c) {
        preparedLogs = withContext(Dispatchers.Default) {
            if (logs.isEmpty()) {
                parseCache.clear()
                annotatedCache.clear()
                return@withContext emptyList()
            }
            if (parseCache.size > logs.size + 256) {
                val activeIds = logs.mapTo(HashSet(logs.size)) { it.id }
                parseCache.keys.retainAll(activeIds)
                annotatedCache.keys.retainAll(activeIds)
            }
            val base = if (levelFilter == "all") {
                logs
            } else {
                logs.filter { it.level.equals(levelFilter, ignoreCase = true) }
            }
            val result = ArrayList<PreparedLogRow>(base.size)
            for (i in base.lastIndex downTo 0) {
                ensureActive()
                val entry = base[i]
                val parsed = parseCache.computeIfAbsent(entry.id) {
                    NativeCore.safeParseMihomoLogLine(entry.payload)
                }
                val highlighted = annotatedCache.computeIfAbsent(entry.id) {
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
    }

    val countText = resPlural(R.plurals.logs_entries_count, preparedLogs.size, preparedLogs.size)
    val pausedSuffix = if (logsPaused) " · ${resStr(R.string.logs_paused)}" else ""
    val subtitleText = "$countText$pausedSuffix"

    val allLabel = resStr(R.string.connections_all)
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
                    title = resStr(R.string.logs_logs),
                    subtitle = subtitleText,
                    modifier = Modifier.weight(1f).padding(end = 8.dp),
                )
            }
            Row(verticalAlignment = Alignment.CenterVertically) {
                QzyriumIconButton(
                    icon = if (logsPaused) Icons.Rounded.PlayArrow else Icons.Rounded.Pause,
                    contentDescription = if (logsPaused) resStr(R.string.logs_resume) else resStr(R.string.logs_pause),
                    active = logsPaused,
                    onClick = onTogglePause,
                )
                QzyriumIconButton(
                    icon = Icons.Rounded.DeleteSweep,
                    contentDescription = resStr(R.string.common_clear),
                    tint = if (logs.isNotEmpty()) c.mutedForeground else c.mutedForeground.copy(alpha = 0.4f),
                    enabled = isTv || logs.isNotEmpty(),
                    onClick = { if (logs.isNotEmpty()) onClear() },
                )
            }
        }

        QzyriumSegmentedControl(
            options = levelTabs,
            selectedIndex = levelIdx,
            onSelect = { levelIdx = it },
        )

        if (preparedLogs.isEmpty()) {
            val hasUnfiltered = logs.isNotEmpty()
            QzyriumEmptyState(
                icon = Icons.Rounded.Terminal,
                title = if (hasUnfiltered) resStr(R.string.connections_no_matches) else resStr(R.string.logs_no_log_entries),
                subtitle = if (hasUnfiltered) {
                    resStr(R.string.logs_no_log_entries_match_the_selected)
                } else {
                    resStr(R.string.logs_core_events_will_appear_here_once)
                },
            )
        } else {
            val listContent: @Composable () -> Unit = {
                LazyColumn(
                    modifier = Modifier
                        .fillMaxSize()
                        .clip(LogsListShape)
                        .background(c.card)
                        .border(1.dp, cardBorderColor(c), LogsListShape),
                    contentPadding = PaddingValues(vertical = 4.dp),
                ) {
                    itemsIndexed(
                        items = preparedLogs,
                        key = { _, row -> row.id },
                        contentType = { _, _ -> "log-row" },
                    ) { idx, row ->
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
                        if (idx < preparedLogs.lastIndex) {
                            HorizontalDivider(
                                thickness = 0.5.dp,
                                color = dividerColor(c),
                                modifier = Modifier.padding(horizontal = 12.dp),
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
