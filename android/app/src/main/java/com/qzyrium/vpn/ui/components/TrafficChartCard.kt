package com.qzyrium.vpn.ui.components

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.qzyrium.vpn.ui.theme.LocalIsRussian
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.tonalWellBg
import com.qzyrium.vpn.vpn.VpnIpcClient
import java.util.Locale
import kotlin.math.ceil
import kotlin.math.floor
import kotlin.math.ln
import kotlin.math.pow
import kotlin.math.roundToLong
import com.qzyrium.vpn.R
import com.qzyrium.vpn.ui.theme.resStr

private const val KIB = 1024L
private const val TIB = KIB * KIB * KIB * KIB

/**
 * Computes a tight dynamic Y-axis ceiling with ~10% headroom above the observed peak
 * (ported 1-to-1 from Desktop `crates/qzyrium-gpui/src/pages/dashboard/traffic_chart.rs`).
 * Returns `0L` when idle (`rawMax <= 0L`).
 */
internal fun dynamicSpeedCeiling(rawMax: Long): Long {
    if (rawMax <= 0L) return 0L
    var unit = 1L
    while (unit < TIB && (rawMax.toDouble() / unit.toDouble()) >= 1024.0) {
        unit *= KIB
    }
    var target = (rawMax.toDouble() / unit.toDouble()) * 1.10
    if (target >= 1024.0 && unit < TIB) {
        unit *= KIB
        target = (rawMax.toDouble() / unit.toDouble()) * 1.10
    }
    val ceiled = if (unit == 1L && target < 10.0) {
        maxOf(ceil(target), rawMax.toDouble() + 1.0)
    } else {
        val step = when {
            target < 3.0 -> 0.2
            target < 10.0 -> 0.5
            target < 20.0 -> 1.0
            target < 50.0 -> 2.0
            target < 100.0 -> 5.0
            target < 250.0 -> 10.0
            target < 500.0 -> 25.0
            else -> 50.0
        }
        ceil(target / step) * step
    }
    return maxOf((ceiled * unit.toDouble()).roundToLong(), rawMax)
}

/**
 * Formats a compact speed label for the chart Y axis (`"0"` for zero, integers >= 10 or exact `.0`).
 */
internal fun formatAxisSpeed(bytesPerSec: Long, isRu: Boolean): String {
    if (bytesPerSec <= 0L) return "0"
    val units = if (isRu) {
        arrayOf("Б/с", "КБ/с", "МБ/с", "ГБ/с", "ТБ/с")
    } else {
        arrayOf("B/s", "KB/s", "MB/s", "GB/s", "TB/s")
    }
    val log2Val = ln(bytesPerSec.toDouble()) / ln(2.0)
    val index = floor(log2Val / 10.0).toInt().coerceIn(0, units.lastIndex)
    if (index == 0) {
        return "$bytesPerSec ${units[0]}"
    }
    val value = bytesPerSec.toDouble() / 1024.0.pow(index.toDouble())
    val roundedTenths = (value * 10.0).roundToLong() / 10.0
    val isWhole = kotlin.math.abs(roundedTenths - roundedTenths.toLong().toDouble()) < 1e-6
    return if (value >= 10.0 || isWhole) {
        String.format(Locale.US, "%.0f %s", roundedTenths, units[index])
    } else {
        var num = String.format(Locale.US, "%.1f", roundedTenths)
        if (isRu) num = num.replace('.', ',')
        "$num ${units[index]}"
    }
}

/**
 * Maps a right-aligned sliding window of throughput samples into canvas `(x, y)` coordinates.
 */
internal fun seriesPoints(
    values: List<Long>,
    capacity: Int,
    scaleMax: Long,
    x0: Float,
    y0: Float,
    w: Float,
    h: Float,
): List<Pair<Float, Float>> {
    if (values.isEmpty()) return emptyList()
    val slots = capacity.coerceAtLeast(2)
    val visible = if (values.size > slots) values.subList(values.size - slots, values.size) else values
    val dx = w / (slots - 1).toFloat()
    val offset = slots - visible.size
    val denom = scaleMax.coerceAtLeast(1L).toDouble()
    return List(visible.size) { i ->
        val x = x0 + (offset + i) * dx
        val frac = (visible[i].toDouble() / denom).coerceIn(0.0, 1.0).toFloat()
        val y = y0 + h * (1f - frac)
        x to y
    }
}

/**
 * On-demand expandable live 60-second traffic graph (0 composition/render cost when collapsed).
 * Matches Desktop `crates/qzyrium-gpui/src/pages/dashboard/traffic_chart.rs`.
 */
@Composable
fun LiveTrafficChartCard(
    modifier: Modifier = Modifier,
) {
    val c = LocalQzyriumColors.current
    val isRu = LocalIsRussian.current
    val samples by VpnIpcClient.trafficHistory.collectAsStateWithLifecycle()

    val maxDown = remember(samples) { samples.maxOfOrNull { it.down } ?: 0L }
    val maxUp = remember(samples) { samples.maxOfOrNull { it.up } ?: 0L }
    val rawMax = maxOf(maxDown, maxUp)
    val scaleMax = remember(rawMax) { dynamicSpeedCeiling(rawMax) }
    val animatedScaleState = animateFloatAsState(
        targetValue = scaleMax.toFloat(),
        animationSpec = tween(durationMillis = 220),
        label = "trafficScaleMax",
    )
    val density = LocalDensity.current
    val fillPath = remember { Path() }
    val linePath = remember { Path() }
    val strokeW = with(density) { 1.8.dp.toPx() }
    val lineStroke = remember(strokeW) {
        Stroke(width = strokeW, cap = StrokeCap.Round, join = StrokeJoin.Round)
    }
    val peakLabel = remember(scaleMax, isRu) {
        if (scaleMax > 0L) formatAxisSpeed(scaleMax, isRu) else "—"
    }
    val midLabel = remember(scaleMax, isRu) {
        if (scaleMax > 0L) formatAxisSpeed(scaleMax / 2L, isRu) else ""
    }

    val downColor = c.success
    val upColor = c.info
    val gridColor = c.foreground.copy(alpha = if (c.isDark) 0.10f else 0.08f)
    val axisColor = c.foreground.copy(alpha = if (c.isDark) 0.16f else 0.14f)

    Column(
        modifier = modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(12.dp))
            .background(tonalWellBg(c))
            .padding(horizontal = 10.dp, vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Row(
                horizontalArrangement = Arrangement.spacedBy(10.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                LegendDotLabel(color = downColor, label = resStr(R.string.traffic_chart_download))
                LegendDotLabel(color = upColor, label = resStr(R.string.traffic_chart_upload))
            }
            Text(
                text = peakLabel,
                fontSize = 11.sp,
                fontFamily = FontFamily.Monospace,
                color = c.mutedForeground,
                maxLines = 1,
                softWrap = false,
                overflow = TextOverflow.Ellipsis,
            )
        }

        Box(modifier = Modifier.fillMaxWidth().height(88.dp)) {
            Canvas(modifier = Modifier.fillMaxWidth().height(88.dp)) {
                val padTop = 4.dp.toPx()
                val padBottom = 4.dp.toPx()
                val w = size.width
                val h = (size.height - padTop - padBottom).coerceAtLeast(1f)
                val yTop = padTop
                val yMid = padTop + h * 0.5f
                val yBot = padTop + h

                // Subtle horizontal guide lines (max, mid, 0)
                drawLine(gridColor, Offset(0f, yTop), Offset(w, yTop), strokeWidth = 1f)
                drawLine(gridColor, Offset(0f, yMid), Offset(w, yMid), strokeWidth = 1f)
                drawLine(axisColor, Offset(0f, yBot), Offset(w, yBot), strokeWidth = 1.2f)

                if (samples.isEmpty()) return@Canvas

                val plotScaleMax = animatedScaleState.value.roundToLong().coerceAtLeast(1L)
                val denom = plotScaleMax.toDouble()
                val slots = VpnIpcClient.TRAFFIC_HISTORY_CAPACITY.coerceAtLeast(2)
                val startIdx = (samples.size - slots).coerceAtLeast(0)
                val count = samples.size - startIdx
                val dx = w / (slots - 1).toFloat()
                val offset = slots - count
                val dotR = 2.6.dp.toPx()

                fun drawSeries(isDown: Boolean, peak: Long, color: Color, fillAlpha: Float) {
                    if (count == 0) return
                    val firstRaw = samples[startIdx].let { if (isDown) it.down else it.up }
                    val firstX = offset * dx
                    val firstY = yTop + h * (1f - (firstRaw.toDouble() / denom).coerceIn(0.0, 1.0).toFloat())
                    var lastX = firstX
                    var lastY = firstY

                    if (count >= 2) {
                        if (peak > 0L && fillAlpha > 0f) {
                            fillPath.reset()
                            fillPath.moveTo(firstX, yBot)
                            fillPath.lineTo(firstX, firstY)
                            for (i in 1 until count) {
                                val s = samples[startIdx + i]
                                val raw = if (isDown) s.down else s.up
                                val x = (offset + i) * dx
                                val y = yTop + h * (1f - (raw.toDouble() / denom).coerceIn(0.0, 1.0).toFloat())
                                fillPath.lineTo(x, y)
                                lastX = x
                                lastY = y
                            }
                            fillPath.lineTo(lastX, yBot)
                            fillPath.close()
                            drawPath(fillPath, color = color.copy(alpha = fillAlpha))
                        }
                        linePath.reset()
                        linePath.moveTo(firstX, firstY)
                        for (i in 1 until count) {
                            val s = samples[startIdx + i]
                            val raw = if (isDown) s.down else s.up
                            val x = (offset + i) * dx
                            val y = yTop + h * (1f - (raw.toDouble() / denom).coerceIn(0.0, 1.0).toFloat())
                            linePath.lineTo(x, y)
                            lastX = x
                            lastY = y
                        }
                        drawPath(path = linePath, color = color, style = lineStroke)
                    }
                    drawCircle(color = color, radius = dotR, center = Offset(lastX, lastY))
                }

                drawSeries(isDown = false, maxUp, upColor, fillAlpha = if (c.isDark) 0.14f else 0.10f)
                drawSeries(isDown = true, maxDown, downColor, fillAlpha = if (c.isDark) 0.20f else 0.14f)
            }

            if (midLabel.isNotEmpty()) {
                Text(
                    text = midLabel,
                    fontSize = 10.sp,
                    fontFamily = FontFamily.Monospace,
                    color = c.mutedForeground.copy(alpha = 0.72f),
                    modifier = Modifier.align(Alignment.CenterEnd).padding(bottom = 12.dp),
                    maxLines = 1,
                )
            }
        }
    }
}

@Composable
private fun LegendDotLabel(color: Color, label: String) {
    val c = LocalQzyriumColors.current
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(5.dp),
    ) {
        Box(
            modifier = Modifier
                .size(6.dp)
                .clip(CircleShape)
                .background(color),
        )
        Text(
            text = label,
            fontSize = 11.sp,
            fontWeight = FontWeight.Medium,
            color = c.mutedForeground,
            maxLines = 1,
            softWrap = false,
        )
    }
}
