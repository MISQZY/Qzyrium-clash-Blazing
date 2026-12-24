package com.qzyrium.vpn.ui.components

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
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
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.qzyrium.vpn.core.NormalizedCropRect
import androidx.annotation.StringRes
import com.qzyrium.vpn.core.PreparedBackgroundCrop
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import com.qzyrium.vpn.R
import com.qzyrium.vpn.ui.theme.resStr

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
    @StringRes val labelRes: Int? = null,
    val staticLabel: String? = null,
    val ratio: Float?, // width / height, or null for free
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
    val config = LocalConfiguration.current
    val screenAspect = remember(config.screenWidthDp, config.screenHeightDp) {
        (config.screenWidthDp.toFloat().coerceAtLeast(1f) /
            config.screenHeightDp.toFloat().coerceAtLeast(1f))
            .coerceIn(0.25f, 4.0f)
    }
    val aspectPresets = remember(screenAspect) {
        listOf(
            AspectPreset("free", labelRes = R.string.background_crop_aspect_free, ratio = null),
            AspectPreset("screen", labelRes = R.string.background_crop_aspect_screen, ratio = screenAspect),
            AspectPreset("9:16", staticLabel = "9:16", ratio = 9f / 16f),
            AspectPreset("16:9", staticLabel = "16:9", ratio = 16f / 9f),
            AspectPreset("4:3", staticLabel = "4:3", ratio = 4f / 3f),
            AspectPreset("1:1", staticLabel = "1:1", ratio = 1f),
        )
    }

    val cropState = remember(prepared.sourceUri) { mutableStateOf(NormalizedCropRect(0f, 0f, 1f, 1f)) }
    var activePresetId by remember(prepared.sourceUri) { mutableStateOf("free") }
    var activeAspect by remember(prepared.sourceUri) { mutableStateOf<Float?>(null) }

    val naturalAspect = prepared.sourceWidth.toFloat().coerceAtLeast(1f) /
        prepared.sourceHeight.toFloat().coerceAtLeast(1f)

    fun applyAspectPreset(preset: AspectPreset) {
        activePresetId = preset.id
        activeAspect = preset.ratio
        val ratio = preset.ratio ?: return
        val normalizedTargetRatio = (ratio / naturalAspect).coerceAtLeast(0.01f)
        var newW = 1f
        var newH = newW / normalizedTargetRatio
        if (newH > 1f) {
            newH = 1f
            newW = newH * normalizedTargetRatio
        }
        val (clampedW, clampedH) = clampProportionalSize(newW, newH, normalizedTargetRatio, 1f, 1f)
        cropState.value = NormalizedCropRect(
            x = (1f - clampedW) * 0.5f,
            y = (1f - clampedH) * 0.5f,
            width = clampedW,
            height = clampedH,
        )
    }

    QzyriumModalDialog(
        title = resStr(R.string.background_crop_crop_background),
        onDismiss = onDismiss,
        primaryActionLabel = resStr(R.string.common_apply),
        onPrimaryAction = { onApply(cropState.value) },
        scrollable = false,
    ) {
        Text(
            text = resStr(R.string.background_crop_drag_the_frame_or_corners_to),
            fontSize = 13.sp,
            lineHeight = 18.sp,
            color = c.mutedForeground,
        )

        LazyRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            items(aspectPresets, key = { it.id }) { preset ->
                val selected = activePresetId == preset.id
                QzyriumFocusableChip(
                    label = preset.labelRes?.let { resStr(it) } ?: preset.staticLabel.orEmpty(),
                    active = selected,
                    onClick = { applyAspectPreset(preset) },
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
                .background(c.background),
            contentAlignment = Alignment.Center,
        ) {
            val availW = (maxWidth - stagePadding * 2).coerceAtLeast(48.dp)
            val availH = (maxHeight - stagePadding * 2).coerceAtLeast(48.dp)
            val containerAspect = availW / availH
            // Preserve the image's exact natural aspect ratio without artificial distortion.
            val (stageW, stageH) = if (naturalAspect >= containerAspect) {
                availW to (availW / naturalAspect).coerceAtLeast(24.dp)
            } else {
                (availH * naturalAspect).coerceAtLeast(24.dp) to availH
            }

            var dragMode by remember { mutableStateOf(CropDragMode.NONE) }
            val primaryColor = c.primary

            Box(
                modifier = Modifier
                    .size(width = stageW + stagePadding * 2, height = stageH + stagePadding * 2)
                    .pointerInput(prepared.sourceUri, activeAspect, naturalAspect) {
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
                                    imgAspect = naturalAspect,
                                )
                            },
                        )
                    }
                    .padding(stagePadding),
            ) {
                Image(
                    bitmap = prepared.previewBitmap,
                    contentDescription = null,
                    contentScale = ContentScale.Fit,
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
                label = resStr(R.string.background_crop_reset_crop),
                active = false,
                ghost = true,
                onClick = {
                    activePresetId = "free"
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

/**
 * Clamps `(desiredW, desiredH)` into `[min..maxW] x [min..maxH]` while preserving `w / h == normRatio`.
 */
private fun clampProportionalSize(
    desiredW: Float,
    desiredH: Float,
    normRatio: Float,
    maxW: Float,
    maxH: Float,
): Pair<Float, Float> {
    val safeRatio = normRatio.coerceAtLeast(0.01f)
    val boundW = maxW.coerceIn(0.01f, 1f)
    val boundH = maxH.coerceIn(0.01f, 1f)
    val minW = max(MIN_CROP_SIZE, MIN_CROP_SIZE * safeRatio).coerceAtMost(boundW)
    val maxAllowedW = min(boundW, boundH * safeRatio).coerceAtLeast(minW)
    val w = desiredW.coerceIn(minW, maxAllowedW)
    val h = (w / safeRatio).coerceIn(0.01f, boundH)
    return (h * safeRatio).coerceAtMost(boundW) to h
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

    val oldLeft = rect.x
    val oldTop = rect.y
    val oldRight = rect.x + rect.width
    val oldBottom = rect.y + rect.height

    if (aspectRatio == null) {
        var left = oldLeft
        var top = oldTop
        var right = oldRight
        var bottom = oldBottom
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
        val finalW = (right - left).coerceIn(MIN_CROP_SIZE, 1f)
        val finalH = (bottom - top).coerceIn(MIN_CROP_SIZE, 1f)
        return NormalizedCropRect(
            x = left.coerceIn(0f, 1f - finalW),
            y = top.coerceIn(0f, 1f - finalH),
            width = finalW,
            height = finalH,
        )
    }

    // Aspect-locked corner resize: anchor the opposite corner and honor both dx and dy by using
    // whichever axis had the larger proportional change so vertical-only drags work smoothly too.
    val normRatio = (aspectRatio / imgAspect.coerceAtLeast(0.01f)).coerceAtLeast(0.01f)
    val anchorRight = mode == CropDragMode.TOP_LEFT || mode == CropDragMode.BOTTOM_LEFT
    val anchorBottom = mode == CropDragMode.TOP_LEFT || mode == CropDragMode.TOP_RIGHT

    val candW = if (anchorRight) rect.width - dx else rect.width + dx
    val candH = if (anchorBottom) rect.height - dy else rect.height + dy
    val dwFromX = abs(candW - rect.width)
    val dwFromY = abs(candH * normRatio - rect.width)
    val desiredW = if (dwFromY > dwFromX) candH * normRatio else candW
    val desiredH = desiredW / normRatio

    val maxAvailW = if (anchorRight) oldRight else (1f - oldLeft)
    val maxAvailH = if (anchorBottom) oldBottom else (1f - oldTop)
    val (finalW, finalH) = clampProportionalSize(desiredW, desiredH, normRatio, maxAvailW, maxAvailH)

    val finalX = (if (anchorRight) oldRight - finalW else oldLeft).coerceIn(0f, 1f - finalW)
    val finalY = (if (anchorBottom) oldBottom - finalH else oldTop).coerceIn(0f, 1f - finalH)
    return NormalizedCropRect(finalX, finalY, finalW, finalH)
}
