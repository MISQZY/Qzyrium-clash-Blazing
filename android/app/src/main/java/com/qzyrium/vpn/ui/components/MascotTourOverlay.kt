package com.qzyrium.vpn.ui.components

import androidx.activity.compose.BackHandler
import androidx.annotation.StringRes
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.calculateEndPadding
import androidx.compose.foundation.layout.calculateStartPadding
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.automirrored.rounded.ArrowForward
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material3.Icon
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.qzyrium.vpn.R
import com.qzyrium.vpn.data.NavDestination
import com.qzyrium.vpn.ui.theme.LocalDeviceClass
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.UiDeviceClass
import com.qzyrium.vpn.ui.theme.cardBorderColor
import com.qzyrium.vpn.ui.theme.resStr
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min

/**
 * Axis-aligned bounding box in dp/px used by the MascotTour layout engine
 * (direct Kotlin port of `crates/qzyrium-gpui/src/components/tour/overlay.rs`).
 */
@Immutable
data class TourBox(
    val left: Float,
    val top: Float,
    val width: Float,
    val height: Float,
) {
    val right: Float get() = left + width
    val bottom: Float get() = top + height
}

@Immutable
data class TourStepSpec(
    @StringRes val titleRes: Int,
    @StringRes val descriptionRes: Int,
    val destination: NavDestination,
    val pose: MascotPose,
    val targetKey: String?,
)

/**
 * Exact 9-step Onboarding Tour matching Desktop `TOUR_STEPS` (`overlay.rs` / `TourProvider.tsx`).
 */
val MASCOT_TOUR_STEPS: List<TourStepSpec> = listOf(
    TourStepSpec(
        titleRes = R.string.tour_welcome_title,
        descriptionRes = R.string.tour_welcome_description,
        destination = NavDestination.DASHBOARD,
        pose = MascotPose.SMIRK,
        targetKey = null,
    ),
    TourStepSpec(
        titleRes = R.string.tour_navigation_title,
        descriptionRes = R.string.tour_navigation_description,
        destination = NavDestination.DASHBOARD,
        pose = MascotPose.NAVIGATE,
        targetKey = "navigation",
    ),
    TourStepSpec(
        titleRes = R.string.tour_profiles_title,
        descriptionRes = R.string.tour_profiles_description,
        destination = NavDestination.PROFILES,
        pose = MascotPose.FILE,
        targetKey = "add-profile",
    ),
    TourStepSpec(
        titleRes = R.string.tour_proxies_title,
        descriptionRes = R.string.tour_proxies_description,
        destination = NavDestination.PROXIES,
        pose = MascotPose.COOL,
        targetKey = "proxies",
    ),
    TourStepSpec(
        titleRes = R.string.tour_capture_title,
        descriptionRes = R.string.tour_capture_description,
        destination = NavDestination.SETTINGS,
        pose = MascotPose.GUARD,
        targetKey = "capture",
    ),
    TourStepSpec(
        titleRes = R.string.tour_connect_title,
        descriptionRes = R.string.tour_connect_description,
        destination = NavDestination.DASHBOARD,
        pose = MascotPose.POWER,
        targetKey = "connect",
    ),
    TourStepSpec(
        titleRes = R.string.tour_routing_title,
        descriptionRes = R.string.tour_routing_description,
        destination = NavDestination.DASHBOARD,
        pose = MascotPose.CONFUSED,
        targetKey = "routing",
    ),
    TourStepSpec(
        titleRes = R.string.tour_connections_title,
        descriptionRes = R.string.tour_connections_description,
        destination = NavDestination.CONNECTIONS,
        pose = MascotPose.NAVIGATE,
        targetKey = "connections",
    ),
    TourStepSpec(
        titleRes = R.string.tour_finish_title,
        descriptionRes = R.string.tour_finish_description,
        destination = NavDestination.SETTINGS,
        pose = MascotPose.PEACE,
        targetKey = "restart-tour",
    ),
)

@Stable
class TourTargetRegistry {
    private val targets = mutableStateMapOf<String, TourBox>()

    fun update(key: String, box: TourBox) {
        if (box.width <= 1f || box.height <= 1f) return
        val existing = targets[key]
        if (existing != null &&
            abs(existing.left - box.left) < 1f &&
            abs(existing.top - box.top) < 1f &&
            abs(existing.width - box.width) < 1f &&
            abs(existing.height - box.height) < 1f
        ) {
            return
        }
        targets[key] = box
    }

    fun remove(key: String) {
        targets.remove(key)
    }

    fun get(key: String): TourBox? = targets[key]
}

val LocalTourTargetRegistry = compositionLocalOf<TourTargetRegistry?> { null }
val LocalTourOpen = compositionLocalOf { false }

/**
 * Records this composable's root bounds into [LocalTourTargetRegistry] ONLY while the tour is open,
 * ensuring zero layout/recomposition overhead during normal app usage.
 */
fun Modifier.tourTarget(key: String): Modifier = composed {
    if (!LocalTourOpen.current) return@composed this
    val registry = LocalTourTargetRegistry.current ?: return@composed this
    DisposableEffect(registry, key) {
        onDispose { registry.remove(key) }
    }
    this.onGloballyPositioned { coords ->
        if (!coords.isAttached) return@onGloballyPositioned
        val rect = coords.boundsInRoot()
        registry.update(
            key,
            TourBox(
                left = rect.left,
                top = rect.top,
                width = rect.width,
                height = rect.height,
            ),
        )
    }
}

internal fun tourBoxesOverlap(a: TourBox, b: TourBox, margin: Float): Boolean =
    a.left < b.right + margin &&
        a.right > b.left - margin &&
        a.top < b.bottom + margin &&
        a.bottom > b.top - margin

/**
 * Direct port of Desktop `place_tour_mascot` (`crates/qzyrium-gpui/src/components/tour/overlay.rs`).
 * Places the Cyber-Glitch Cat in the non-overlapping viewport corner opposite the Tour Card,
 * stepping down through heights `[164, 136, 110, 84]` dp.
 */
internal fun placeTourMascot(
    area: TourBox,
    card: TourBox,
    spotlight: TourBox?,
    pad: Float = 16f,
    heights: FloatArray = floatArrayOf(164f, 136f, 110f, 84f),
): TourBox? {
    val aspect = 200f / 220f
    val cardCx = card.left + card.width * 0.5f
    val cardCy = card.top + card.height * 0.5f
    val areaCx = area.left + area.width * 0.5f
    val areaCy = area.top + area.height * 0.5f
    val goRight = cardCx < areaCx
    val goBottom = cardCy < areaCy

    val corners = arrayOf(
        goRight to goBottom,
        !goRight to goBottom,
        goRight to !goBottom,
        !goRight to !goBottom,
    )

    for (height in heights) {
        val width = height * aspect
        for ((right, bottom) in corners) {
            val left = if (right) area.left + area.width - width - pad else area.left + pad
            val top = if (bottom) area.top + area.height - height - pad else area.top + pad
            if (left < area.left || top < area.top || left + width > area.right || top + height > area.bottom) {
                continue
            }
            val candidate = TourBox(left, top, width, height)
            if (tourBoxesOverlap(candidate, card, 12f)) continue
            if (spotlight != null && tourBoxesOverlap(candidate, spotlight, 8f)) continue
            return candidate
        }
    }
    return null
}

/**
 * Direct port of Desktop tour card positioning around a live spotlight cutout.
 */
internal fun computeTourCardRect(
    safeArea: TourBox,
    cardWidth: Float,
    cardHeight: Float,
    spotlight: TourBox?,
    gap: Float = 18f,
): TourBox {
    val minX = safeArea.left
    val maxX = max(minX, safeArea.right - cardWidth)
    val minY = safeArea.top
    val maxY = max(minY, safeArea.bottom - cardHeight)
    fun clampX(v: Float) = v.coerceIn(minX, maxX)
    fun clampY(v: Float) = v.coerceIn(minY, maxY)

    if (spotlight == null) {
        return TourBox(
            left = clampX(safeArea.left + (safeArea.width - cardWidth) * 0.5f),
            top = clampY(safeArea.top + (safeArea.height - cardHeight) * 0.5f),
            width = cardWidth,
            height = cardHeight,
        )
    }

    val candidates = listOf(
        // Right, Left, Below, Above
        TourBox(clampX(spotlight.right + gap), clampY(spotlight.top + (spotlight.height - cardHeight) * 0.5f), cardWidth, cardHeight),
        TourBox(clampX(spotlight.left - cardWidth - gap), clampY(spotlight.top + (spotlight.height - cardHeight) * 0.5f), cardWidth, cardHeight),
        TourBox(clampX(spotlight.left + (spotlight.width - cardWidth) * 0.5f), clampY(spotlight.bottom + gap), cardWidth, cardHeight),
        TourBox(clampX(spotlight.left + (spotlight.width - cardWidth) * 0.5f), clampY(spotlight.top - cardHeight - gap), cardWidth, cardHeight),
    )

    fun hasClearance(clearance: Float, c: TourBox): Boolean =
        c.left >= spotlight.right + clearance ||
            c.right <= spotlight.left - clearance ||
            c.top >= spotlight.bottom + clearance ||
            c.bottom <= spotlight.top - clearance

    fun overlapArea(c: TourBox): Float {
        val x = (min(c.right, spotlight.right + 5f) - max(c.left, spotlight.left - 5f)).coerceAtLeast(0f)
        val y = (min(c.bottom, spotlight.bottom + 5f) - max(c.top, spotlight.top - 5f)).coerceAtLeast(0f)
        return x * y
    }

    return candidates.firstOrNull { hasClearance(10f, it) }
        ?: candidates.firstOrNull { hasClearance(5f, it) }
        ?: candidates.minByOrNull { overlapArea(it) }
        ?: candidates.first()
}

/**
 * Interactive 9-step MascotTour Overlay for Phone, Tablet, and Android TV.
 * Renders a 4-band dimmed cutout + glowing primary ring around the active UI target,
 * positions the vector Cyber-Glitch Cat [TourMascot] in a clear corner (or inline on tight portrait screens),
 * and supports both touch and D-Pad remote navigation.
 */
@Composable
fun MascotTourOverlay(
    tourOpen: Boolean,
    tourStep: Int,
    registry: TourTargetRegistry,
    tvOverscanPadding: Boolean,
    onNext: () -> Unit,
    onPrev: () -> Unit,
    onClose: () -> Unit,
) {
    if (!tourOpen) return

    BackHandler(enabled = true) {
        onClose()
    }

    val c = LocalQzyriumColors.current
    val deviceClass = LocalDeviceClass.current
    val isTv = deviceClass == UiDeviceClass.TV
    val density = LocalDensity.current
    val layoutDir = LocalLayoutDirection.current
    val safeInsets = WindowInsets.safeDrawing.asPaddingValues()

    val idx = tourStep.coerceIn(0, MASCOT_TOUR_STEPS.lastIndex)
    val spec = MASCOT_TOUR_STEPS[idx]
    val mascotName = resStr(R.string.tour_mascot_name)
    val nextFocusRequester = remember { FocusRequester() }

    LaunchedEffect(tourOpen, idx, isTv) {
        if (isTv) {
            runCatching { nextFocusRequester.requestFocus() }
        }
    }

    BoxWithConstraints(
        modifier = Modifier
            .fillMaxSize()
            .clickable(
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                onClick = {},
            ),
    ) {
        val winW = maxWidth.value
        val winH = maxHeight.value
        val overscanH = if (isTv && tvOverscanPadding) 28f else 0f
        val overscanV = if (isTv && tvOverscanPadding) 16f else 0f
        val padStart = max(12f, max(overscanH, safeInsets.calculateStartPadding(layoutDir).value))
        val padEnd = max(12f, max(overscanH, safeInsets.calculateEndPadding(layoutDir).value))
        val padTop = max(12f, max(overscanV, safeInsets.calculateTopPadding().value))
        val padBottom = max(12f, max(overscanV, safeInsets.calculateBottomPadding().value))

        val safeArea = TourBox(
            left = padStart,
            top = padTop,
            width = (winW - padStart - padEnd).coerceAtLeast(160f),
            height = (winH - padTop - padBottom).coerceAtLeast(160f),
        )

        val targetDp: TourBox? = spec.targetKey?.let { key ->
            registry.get(key)?.let { pxBox ->
                with(density) {
                    TourBox(
                        left = pxBox.left.toDp().value,
                        top = pxBox.top.toDp().value,
                        width = pxBox.width.toDp().value,
                        height = pxBox.height.toDp().value,
                    )
                }
            }
        }?.takeIf { b ->
            b.width > 4f && b.height > 4f && b.right > 4f && b.left < winW - 4f && b.bottom > 4f && b.top < winH - 4f
        }

        val cardW = (safeArea.width).coerceAtMost(if (isTv) 400f else 360f).coerceAtLeast(240f)
        val estimatedCardH = (if (deviceClass == UiDeviceClass.PHONE) 310f else 326f).coerceAtMost(safeArea.height)
        val rawCardBox = computeTourCardRect(
            safeArea = safeArea,
            cardWidth = cardW,
            cardHeight = estimatedCardH,
            spotlight = targetDp,
        )
        val rawMascotBox = placeTourMascot(
            area = safeArea,
            card = rawCardBox,
            spotlight = targetDp,
            pad = 12f,
            heights = if (deviceClass == UiDeviceClass.PHONE) {
                floatArrayOf(132f, 112f, 92f)
            } else {
                floatArrayOf(164f, 136f, 110f, 84f)
            },
        )
        val showInlineMascot = rawMascotBox == null

        val motionSpec = tween<Float>(durationMillis = 160, easing = FastOutSlowInEasing)
        val cardLeft by animateFloatAsState(rawCardBox.left, motionSpec, label = "tourCardL")
        val cardTop by animateFloatAsState(rawCardBox.top, motionSpec, label = "tourCardT")

        val hasSpot = targetDp != null
        val spotL by animateFloatAsState(targetDp?.left ?: (winW * 0.5f), motionSpec, label = "spotL")
        val spotT by animateFloatAsState(targetDp?.top ?: (winH * 0.5f), motionSpec, label = "spotT")
        val spotW by animateFloatAsState(targetDp?.width ?: 0f, motionSpec, label = "spotW")
        val spotH by animateFloatAsState(targetDp?.height ?: 0f, motionSpec, label = "spotH")

        // 4-quadrant dimmed backdrop + crisp 2dp primary ring around the live spotlight cutout
        val spotlightColor = c.primary
        Canvas(modifier = Modifier.fillMaxSize()) {
            val dim = Color.Black.copy(alpha = 0.65f)
            if (hasSpot && spotW > 2f && spotH > 2f) {
                val padPx = 5.dp.toPx()
                val sx = (spotL.dp.toPx() - padPx).coerceIn(0f, size.width)
                val sy = (spotT.dp.toPx() - padPx).coerceIn(0f, size.height)
                val sr = ((spotL + spotW).dp.toPx() + padPx).coerceIn(0f, size.width)
                val sb = ((spotT + spotH).dp.toPx() + padPx).coerceIn(0f, size.height)
                val sw = (sr - sx).coerceAtLeast(0f)
                val sh = (sb - sy).coerceAtLeast(0f)

                if (sy > 0.5f) {
                    drawRect(dim, Offset(0f, 0f), Size(size.width, sy))
                }
                if (size.height - sb > 0.5f) {
                    drawRect(dim, Offset(0f, sb), Size(size.width, size.height - sb))
                }
                if (sx > 0.5f && sh > 0.5f) {
                    drawRect(dim, Offset(0f, sy), Size(sx, sh))
                }
                if (size.width - sr > 0.5f && sh > 0.5f) {
                    drawRect(dim, Offset(sr, sy), Size(size.width - sr, sh))
                }
                drawRoundRect(
                    color = spotlightColor,
                    topLeft = Offset(sx, sy),
                    size = Size(sw, sh),
                    cornerRadius = CornerRadius(12.dp.toPx(), 12.dp.toPx()),
                    style = Stroke(width = 2.dp.toPx()),
                )
            } else {
                drawRect(dim, Offset.Zero, size)
            }
        }

        // Corner-placed original Cyber-Glitch Cat mascot
        if (rawMascotBox != null) {
            val mascotL by animateFloatAsState(rawMascotBox.left, motionSpec, label = "mascotL")
            val mascotT by animateFloatAsState(rawMascotBox.top, motionSpec, label = "mascotT")
            Box(
                modifier = Modifier.offset {
                    IntOffset(mascotL.dp.roundToPx(), mascotT.dp.roundToPx())
                },
            ) {
                TourMascot(
                    pose = spec.pose,
                    mascotName = mascotName,
                    height = rawMascotBox.height.dp,
                )
            }
        }

        // Tour Card
        Box(
            modifier = Modifier.offset {
                IntOffset(cardLeft.dp.roundToPx(), cardTop.dp.roundToPx())
            },
        ) {
            TourStepCard(
                stepIndex = idx,
                totalSteps = MASCOT_TOUR_STEPS.size,
                spec = spec,
                mascotName = mascotName,
                showInlineMascot = showInlineMascot,
                cardWidthDp = cardW,
                maxCardHeightDp = safeArea.height,
                nextFocusRequester = nextFocusRequester,
                onNext = onNext,
                onPrev = onPrev,
                onClose = onClose,
            )
        }
    }
}

@Composable
private fun TourStepCard(
    stepIndex: Int,
    totalSteps: Int,
    spec: TourStepSpec,
    mascotName: String,
    showInlineMascot: Boolean,
    cardWidthDp: Float,
    maxCardHeightDp: Float,
    nextFocusRequester: FocusRequester,
    onNext: () -> Unit,
    onPrev: () -> Unit,
    onClose: () -> Unit,
) {
    val c = LocalQzyriumColors.current
    val counterLabel = resStr(R.string.tour_counter, stepIndex + 1, totalSteps)
    val title = resStr(spec.titleRes)
    val description = if (stepIndex == 0) {
        resStr(spec.descriptionRes, mascotName)
    } else {
        resStr(spec.descriptionRes)
    }

    Surface(
        modifier = Modifier
            .width(cardWidthDp.dp)
            .heightIn(max = maxCardHeightDp.dp),
        shape = RoundedCornerShape(18.dp),
        color = c.popover,
        border = BorderStroke(1.dp, c.border),
        shadowElevation = 18.dp,
    ) {
        Column(
            modifier = Modifier
                .verticalScroll(rememberScrollState())
                .padding(18.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            // Top row: Step counter + Close X
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Text(
                    text = counterLabel,
                    fontSize = 12.sp,
                    fontWeight = FontWeight.Medium,
                    color = c.mutedForeground,
                )
                Box(
                    modifier = Modifier
                        .size(28.dp)
                        .clip(RoundedCornerShape(7.dp))
                        .dpadClickable(onClick = onClose),
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(
                        imageVector = Icons.Rounded.Close,
                        contentDescription = resStr(R.string.tour_close),
                        tint = c.mutedForeground,
                        modifier = Modifier.size(16.dp),
                    )
                }
            }

            // Title & Description (with compact inline mascot when viewport is too tight for corner placement)
            if (showInlineMascot) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                    verticalAlignment = Alignment.Top,
                ) {
                    TourMascot(
                        pose = spec.pose,
                        mascotName = mascotName,
                        height = 76.dp,
                    )
                    Column(
                        modifier = Modifier.weight(1f),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Text(
                            text = title,
                            fontSize = 16.sp,
                            lineHeight = 22.sp,
                            fontWeight = FontWeight.SemiBold,
                            color = c.foreground,
                        )
                        Text(
                            text = description,
                            fontSize = 13.sp,
                            lineHeight = 19.sp,
                            color = c.mutedForeground,
                        )
                    }
                }
            } else {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(
                        text = title,
                        fontSize = 16.sp,
                        lineHeight = 22.sp,
                        fontWeight = FontWeight.SemiBold,
                        color = c.foreground,
                    )
                    Text(
                        text = description,
                        fontSize = 13.sp,
                        lineHeight = 19.5.sp,
                        color = c.mutedForeground,
                        modifier = Modifier.heightIn(min = 72.dp),
                    )
                }
            }

            // 9-segment horizontal progress bar matching Desktop `.tour-progress`
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(5.dp),
            ) {
                for (i in 0 until totalSteps) {
                    Box(
                        modifier = Modifier
                            .weight(1f)
                            .height(3.dp)
                            .clip(RoundedCornerShape(2.dp))
                            .background(if (i <= stepIndex) c.primary else c.muted),
                    )
                }
            }

            // Footer buttons: Skip / Back + Next / Finish
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                var backFocused by remember { mutableStateOf(false) }
                var nextFocused by remember { mutableStateOf(false) }
                if (stepIndex > 0) {
                    Row(
                        modifier = Modifier
                            .height(36.dp)
                            .dpadFocusableSurface(
                                focused = backFocused,
                                shape = RoundedCornerShape(9.dp),
                                backgroundColor = c.card,
                                focusedBackgroundColor = c.muted,
                                borderColor = cardBorderColor(c),
                                focusedBorderColor = c.primary,
                            )
                            .dpadClickable(
                                onFocusChange = { backFocused = it },
                                onClick = onPrev,
                            )
                            .padding(horizontal = 12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Icon(
                            imageVector = Icons.AutoMirrored.Rounded.ArrowBack,
                            contentDescription = null,
                            tint = c.foreground,
                            modifier = Modifier.size(15.dp),
                        )
                        Text(
                            text = resStr(R.string.tour_back),
                            fontSize = 13.sp,
                            fontWeight = FontWeight.Medium,
                            color = c.foreground,
                            maxLines = 1,
                        )
                    }
                } else {
                    Box(
                        modifier = Modifier
                            .height(36.dp)
                            .dpadFocusableSurface(
                                focused = backFocused,
                                shape = RoundedCornerShape(9.dp),
                                backgroundColor = Color.Transparent,
                                focusedBackgroundColor = c.muted,
                                borderColor = null,
                                focusedBorderColor = c.primary,
                            )
                            .dpadClickable(
                                onFocusChange = { backFocused = it },
                                onClick = onClose,
                            )
                            .padding(horizontal = 10.dp),
                        contentAlignment = Alignment.Center,
                    ) {
                        Text(
                            text = resStr(R.string.tour_skip),
                            fontSize = 13.sp,
                            fontWeight = FontWeight.Medium,
                            color = c.mutedForeground,
                            maxLines = 1,
                        )
                    }
                }

                Row(
                    modifier = Modifier
                        .focusRequester(nextFocusRequester)
                        .height(36.dp)
                        .dpadFocusableSurface(
                            focused = nextFocused,
                            shape = RoundedCornerShape(9.dp),
                            backgroundColor = c.primary,
                            focusedBackgroundColor = c.primary.copy(alpha = 0.88f),
                            borderColor = c.primary,
                            focusedBorderColor = c.foreground,
                            focusedBorderWidth = 2.dp,
                        )
                        .dpadClickable(
                            onFocusChange = { nextFocused = it },
                            onClick = onNext,
                        )
                        .padding(horizontal = 14.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Text(
                        text = resStr(
                            if (stepIndex + 1 < totalSteps) R.string.tour_next else R.string.tour_finish,
                        ),
                        fontSize = 13.sp,
                        fontWeight = FontWeight.SemiBold,
                        color = c.primaryForeground,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Icon(
                        imageVector = Icons.AutoMirrored.Rounded.ArrowForward,
                        contentDescription = null,
                        tint = c.primaryForeground,
                        modifier = Modifier.size(15.dp),
                    )
                }
            }
        }
    }
}
