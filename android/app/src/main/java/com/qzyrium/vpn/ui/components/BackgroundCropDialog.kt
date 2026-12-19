package com.qzyrium.vpn.ui.components

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.qzyrium.vpn.core.NormalizedCropRect
import com.qzyrium.vpn.core.PreparedBackgroundCrop
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.tr
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min

private enum class CropDragMode {
    NONE,
    MOVE,
    TOP_LEFT,
    TOP_RIGHT,
    BOTTOM_LEFT,
    BOTTOM_RIGHT,
}

private data class AspectPreset(
    val id: String,
    val labelRu: String,
    val labelEn: String,
    val ratio: Float?, // width / height, or null for free
)

private val ASPECT_PRESETS = listOf(
    AspectPreset("free", "Свободно", "Free", null),
    AspectPreset("9:16", "9:16", "9:16", 9f / 16f),
    AspectPreset("16:9", "16:9", "16:9", 16f / 9f),
    AspectPreset("4:3", "4:3", "4:3", 4f / 3f),
    AspectPreset("1:1", "1:1", "1:1", 1f),
)

private const val MIN_CROP_SIZE = 0.14f

/**
 * Interactive wallpaper crop dialog mirroring Desktop `pages/settings/background_crop.rs`.
 * Supports drag-to-move, 4-corner resize handles, rule-of-thirds grid, and aspect ratio presets.
 */
@Composable
fun BackgroundCropDialog(
    prepared: PreparedBackgroundCrop,
    onApply: (NormalizedCropRect) -> Unit,
    onDismiss: () -> Unit,
) {
    val c = LocalQzyriumColors.current
    val cropState = remember(prepared.sourceUri) { mutableStateOf(NormalizedCropRect(0f, 0f, 1f, 1f)) }
    var activeAspect by remember(prepared.sourceUri) { mutableStateOf<Float?>(null) }

    val imageAspect = (prepared.sourceWidth.toFloat() / max(1, prepared.sourceHeight).toFloat())
        .coerceIn(0.35f, 3.0f)

    fun applyAspectPreset(ratio: Float?) {
        activeAspect = ratio
        if (ratio == null) return
        val imgW = prepared.sourceWidth.toFloat().coerceAtLeast(1f)
        val imgH = prepared.sourceHeight.toFloat().coerceAtLeast(1f)
        val normalizedTargetRatio = ratio / (imgW / imgH)
        var newW = 1f
        var newH = newW / normalizedTargetRatio
        if (newH > 1f) {
            newH = 1f
            newW = newH * normalizedTargetRatio
        }
        newW = newW.coerceIn(MIN_CROP_SIZE, 1f)
        newH = newH.coerceIn(MIN_CROP_SIZE, 1f)
        cropState.value = NormalizedCropRect(
            x = (1f - newW) * 0.5f,
            y = (1f - newH) * 0.5f,
            width = newW,
            height = newH,
        )
    }

    QzyriumModalDialog(
        title = tr("Обрезка фона", "Crop Background"),
        onDismiss = onDismiss,
        primaryActionLabel = tr("Применить", "Apply"),
        onPrimaryAction = { onApply(cropState.value) },
        scrollable = false,
    ) {
        Text(
            text = tr(
                "Перетаскивайте рамку или углы, чтобы выбрать область изображения",
                "Drag the frame or corners to select the visible wallpaper area",
            ),
            fontSize = 13.sp,
            lineHeight = 18.sp,
            color = c.mutedForeground,
        )

        LazyRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            items(ASPECT_PRESETS, key = { it.id }) { preset ->
                val selected = activeAspect == preset.ratio
                QzyriumFocusableChip(
                    label = tr(preset.labelRu, preset.labelEn),
                    active = selected,
                    onClick = { applyAspectPreset(preset.ratio) },
                )
            }
        }

        val stagePadding = 12.dp
        BoxWithConstraints(
            modifier = Modifier
                .fillMaxWidth()
                .weight(1f, fill = false)
                .heightIn(min = 180.dp, max = 330.dp)
                .clip(RoundedCornerShape(12.dp))
                .background(Color(0xFF0A0D12)),
            contentAlignment = Alignment.Center,
        ) {
            val availW = (maxWidth - stagePadding * 2).coerceAtLeast(80.dp)
            val availH = (maxHeight - stagePadding * 2).coerceAtLeast(80.dp)
            val containerAspect = availW / availH
            val (stageW, stageH) = if (imageAspect >= containerAspect) {
                availW to (availW / imageAspect)
            } else {
                (availH * imageAspect) to availH
            }

            var dragMode by remember { mutableStateOf(CropDragMode.NONE) }
            val primaryColor = c.primary

            Box(
                modifier = Modifier
                    .size(width = stageW + stagePadding * 2, height = stageH + stagePadding * 2)
                    .pointerInput(prepared.sourceUri, activeAspect) {
                        detectDragGestures(
                            onDragStart = { offset ->
                                val padPx = stagePadding.toPx()
                                val w = (size.width - padPx * 2f).coerceAtLeast(1f)
                                val h = (size.height - padPx * 2f).coerceAtLeast(1f)
                                val nx = (offset.x - padPx) / w
                                val ny = (offset.y - padPx) / h
                                val hit = max(0.09f, 32.dp.toPx() / min(w, h))
                                val cur = cropState.value
                                val left = cur.x
                                val top = cur.y
                                val right = cur.x + cur.width
                                val bottom = cur.y + cur.height
                                dragMode = when {
                                    abs(nx - left) <= hit && abs(ny - top) <= hit -> CropDragMode.TOP_LEFT
                                    abs(nx - right) <= hit && abs(ny - top) <= hit -> CropDragMode.TOP_RIGHT
                                    abs(nx - left) <= hit && abs(ny - bottom) <= hit -> CropDragMode.BOTTOM_LEFT
                                    abs(nx - right) <= hit && abs(ny - bottom) <= hit -> CropDragMode.BOTTOM_RIGHT
                                    nx in left..right && ny in top..bottom -> CropDragMode.MOVE
                                    else -> CropDragMode.NONE
                                }
                            },
                            onDragEnd = { dragMode = CropDragMode.NONE },
                            onDragCancel = { dragMode = CropDragMode.NONE },
                            onDrag = { change, dragAmount ->
                                if (dragMode == CropDragMode.NONE) return@detectDragGestures
                                change.consume()
                                val padPx = stagePadding.toPx()
                                val w = (size.width - padPx * 2f).coerceAtLeast(1f)
                                val h = (size.height - padPx * 2f).coerceAtLeast(1f)
                                val dx = dragAmount.x / w
                                val dy = dragAmount.y / h
                                cropState.value = updateCropRect(
                                    rect = cropState.value,
                                    mode = dragMode,
                                    dx = dx,
                                    dy = dy,
                                    aspectRatio = activeAspect,
                                    imgAspect = prepared.sourceWidth.toFloat() / max(1, prepared.sourceHeight).toFloat(),
                                )
                            },
                        )
                    }
                    .padding(stagePadding),
            ) {
                Image(
                    bitmap = prepared.previewBitmap,
                    contentDescription = null,
                    contentScale = ContentScale.FillBounds,
                    modifier = Modifier.fillMaxSize(),
                )
                Canvas(modifier = Modifier.fillMaxSize()) {
                    val crop = cropState.value
                    val left = crop.x * size.width
                    val top = crop.y * size.height
                    val rectW = crop.width * size.width
                    val rectH = crop.height * size.height
                    val right = left + rectW
                    val bottom = top + rectH
                    val scrim = Color.Black.copy(alpha = 0.56f)

                    // 4 dimmed outer regions around crop frame
                    if (top > 0f) {
                        drawRect(scrim, Offset.Zero, Size(size.width, top))
                    }
                    if (bottom < size.height) {
                        drawRect(scrim, Offset(0f, bottom), Size(size.width, size.height - bottom))
                    }
                    if (left > 0f) {
                        drawRect(scrim, Offset(0f, top), Size(left, rectH))
                    }
                    if (right < size.width) {
                        drawRect(scrim, Offset(right, top), Size(size.width - right, rectH))
                    }

                    // Rule-of-thirds guides
                    val guideColor = Color.White.copy(alpha = 0.34f)
                    val thirdW = rectW / 3f
                    val thirdH = rectH / 3f
                    for (i in 1..2) {
                        drawLine(guideColor, Offset(left + thirdW * i, top), Offset(left + thirdW * i, bottom), 1.dp.toPx())
                        drawLine(guideColor, Offset(left, top + thirdH * i), Offset(right, top + thirdH * i), 1.dp.toPx())
                    }

                    // Primary crop border + 4 corner handles (zero per-frame list allocations)
                    drawRect(
                        color = primaryColor,
                        topLeft = Offset(left, top),
                        size = Size(rectW, rectH),
                        style = Stroke(width = 2.dp.toPx()),
                    )
                    val handleRadius = 6.dp.toPx()
                    val innerRadius = handleRadius * 0.45f
                    drawCircle(color = primaryColor, radius = handleRadius, center = Offset(left, top))
                    drawCircle(color = Color.White, radius = innerRadius, center = Offset(left, top))
                    drawCircle(color = primaryColor, radius = handleRadius, center = Offset(right, top))
                    drawCircle(color = Color.White, radius = innerRadius, center = Offset(right, top))
                    drawCircle(color = primaryColor, radius = handleRadius, center = Offset(left, bottom))
                    drawCircle(color = Color.White, radius = innerRadius, center = Offset(left, bottom))
                    drawCircle(color = primaryColor, radius = handleRadius, center = Offset(right, bottom))
                    drawCircle(color = Color.White, radius = innerRadius, center = Offset(right, bottom))
                }
            }
        }

        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            CropDimensionsLabel(
                cropState = cropState,
                sourceWidth = prepared.sourceWidth,
                sourceHeight = prepared.sourceHeight,
            )
            QzyriumFocusableChip(
                label = tr("Сбросить область", "Reset crop"),
                active = false,
                ghost = true,
                onClick = {
                    activeAspect = null
                    cropState.value = NormalizedCropRect(0f, 0f, 1f, 1f)
                },
            )
        }
    }
}

@Composable
private fun CropDimensionsLabel(
    cropState: State<NormalizedCropRect>,
    sourceWidth: Int,
    sourceHeight: Int,
) {
    val c = LocalQzyriumColors.current
    val crop = cropState.value
    val outW = (crop.width * sourceWidth).toInt().coerceAtLeast(1)
    val outH = (crop.height * sourceHeight).toInt().coerceAtLeast(1)
    Text(
        text = "${outW} × ${outH} px",
        fontSize = 12.sp,
        fontFamily = FontFamily.Monospace,
        color = c.mutedForeground,
    )
}

private fun updateCropRect(
    rect: NormalizedCropRect,
    mode: CropDragMode,
    dx: Float,
    dy: Float,
    aspectRatio: Float?,
    imgAspect: Float,
): NormalizedCropRect {
    if (mode == CropDragMode.MOVE) {
        val nx = (rect.x + dx).coerceIn(0f, 1f - rect.width)
        val ny = (rect.y + dy).coerceIn(0f, 1f - rect.height)
        return rect.copy(x = nx, y = ny)
    }

    var left = rect.x
    var top = rect.y
    var right = rect.x + rect.width
    var bottom = rect.y + rect.height

    when (mode) {
        CropDragMode.TOP_LEFT -> {
            left = (left + dx).coerceIn(0f, right - MIN_CROP_SIZE)
            top = (top + dy).coerceIn(0f, bottom - MIN_CROP_SIZE)
        }
        CropDragMode.TOP_RIGHT -> {
            right = (right + dx).coerceIn(left + MIN_CROP_SIZE, 1f)
            top = (top + dy).coerceIn(0f, bottom - MIN_CROP_SIZE)
        }
        CropDragMode.BOTTOM_LEFT -> {
            left = (left + dx).coerceIn(0f, right - MIN_CROP_SIZE)
            bottom = (bottom + dy).coerceIn(top + MIN_CROP_SIZE, 1f)
        }
        CropDragMode.BOTTOM_RIGHT -> {
            right = (right + dx).coerceIn(left + MIN_CROP_SIZE, 1f)
            bottom = (bottom + dy).coerceIn(top + MIN_CROP_SIZE, 1f)
        }
        else -> return rect
    }

    if (aspectRatio != null) {
        val normRatio = aspectRatio / imgAspect.coerceAtLeast(0.1f)
        var w = right - left
        var h = w / normRatio
        if (mode == CropDragMode.TOP_LEFT || mode == CropDragMode.TOP_RIGHT) {
            if (bottom - h < 0f) {
                h = bottom
                w = h * normRatio
            }
            top = bottom - h
        } else {
            if (top + h > 1f) {
                h = 1f - top
                w = h * normRatio
            }
            bottom = top + h
        }
        if (mode == CropDragMode.TOP_LEFT || mode == CropDragMode.BOTTOM_LEFT) {
            if (right - w < 0f) {
                w = right
                h = w / normRatio
                if (mode == CropDragMode.TOP_LEFT) top = bottom - h else bottom = top + h
            }
            left = right - w
        } else {
            if (left + w > 1f) {
                w = 1f - left
                h = w / normRatio
                if (mode == CropDragMode.TOP_RIGHT) top = bottom - h else bottom = top + h
            }
            right = left + w
        }
    }

    val finalW = (right - left).coerceIn(MIN_CROP_SIZE, 1f)
    val finalH = (bottom - top).coerceIn(MIN_CROP_SIZE, 1f)
    val finalX = left.coerceIn(0f, 1f - finalW)
    val finalY = top.coerceIn(0f, 1f - finalH)
    return NormalizedCropRect(finalX, finalY, finalW, finalH)
}
