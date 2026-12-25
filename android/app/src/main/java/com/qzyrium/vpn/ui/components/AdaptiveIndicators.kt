package com.qzyrium.vpn.ui.components

import android.content.Context
import android.os.PowerManager
import android.os.SystemClock
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Code
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.res.painterResource
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import kotlinx.coroutines.delay
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.qzyrium.vpn.R
import com.qzyrium.vpn.core.ProfileLogoCache
import com.qzyrium.vpn.data.SubscriptionUsage
import com.qzyrium.vpn.data.VpnConnectionState
import com.qzyrium.vpn.data.formatBytes
import com.qzyrium.vpn.tv.SimpleQrEncoder
import com.qzyrium.vpn.ui.theme.LocalIsRussian
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.tonalTrackBg
import com.qzyrium.vpn.ui.theme.tonalWellBg
import com.qzyrium.vpn.ui.theme.resStr

/**
 * Exact Desktop Sidebar VPN ripple dot rendered in draw phase (zero layout/recomposition per frame).
 * Uses low-FPS timer-paced waves with 0-FPS rest pauses so LTPO screens & GPU sleep between pulses.
 */
@Composable
fun VpnStatusDot(
    state: VpnConnectionState,
    modifier: Modifier = Modifier,
) {
    val c = LocalQzyriumColors.current
    val context = LocalContext.current
    val lifecycleOwner = LocalLifecycleOwner.current
    val windowFocused = LocalWindowInfo.current.isWindowFocused
    val powerManager = remember(context) {
        context.applicationContext.getSystemService(Context.POWER_SERVICE) as? PowerManager
    }
    val dotColor = when (state) {
        VpnConnectionState.CONNECTED -> c.success
        VpnConnectionState.CONNECTING -> c.warning
        VpnConnectionState.ERROR -> c.destructive
        VpnConnectionState.DISCONNECTED -> c.mutedForeground
    }
    val hasHalo = state == VpnConnectionState.CONNECTED || state == VpnConnectionState.CONNECTING
    val animatorsEnabled = remember(windowFocused, state) {
        areSystemAnimatorsEnabled(context.applicationContext)
    }
    val shouldAnimate = hasHalo && windowFocused && animatorsEnabled
    val waveProgress = remember { mutableFloatStateOf(-1f) }

    LaunchedEffect(state, shouldAnimate, lifecycleOwner) {
        if (!shouldAnimate) {
            waveProgress.floatValue = -1f
            return@LaunchedEffect
        }
        val connecting = state == VpnConnectionState.CONNECTING
        lifecycleOwner.repeatOnLifecycle(Lifecycle.State.RESUMED) {
            try {
                while (true) {
                    val timings = androidVpnDotRippleTimings(
                        connecting = connecting,
                        powerSaveMode = powerManager?.isPowerSaveMode == true,
                    )
                    val startedMs = SystemClock.elapsedRealtime()
                    while (true) {
                        val elapsed = SystemClock.elapsedRealtime() - startedMs
                        if (elapsed >= timings.activeMs) break
                        waveProgress.floatValue =
                            easeOutCubic(elapsed.toFloat() / timings.activeMs.toFloat())
                        delay(timings.frameMs)
                    }
                    waveProgress.floatValue = -1f
                    delay(timings.pauseMs)
                }
            } finally {
                waveProgress.floatValue = -1f
            }
        }
    }

    Canvas(modifier = modifier.size(18.dp)) {
        val center = Offset(size.width * 0.5f, size.height * 0.5f)
        val k = waveProgress.floatValue
        if (k >= 0f) {
            val ringRadius = (4.5f + 4.0f * k).dp.toPx()
            val alpha = (0.65f * (1f - k)).coerceIn(0f, 1f)
            if (alpha > 0.01f) {
                drawCircle(
                    color = dotColor.copy(alpha = alpha),
                    radius = ringRadius,
                    center = center,
                    style = Stroke(width = 1.dp.toPx()),
                )
            }
        } else if (!shouldAnimate && state == VpnConnectionState.CONNECTED) {
            drawCircle(
                color = dotColor.copy(alpha = 0.22f),
                radius = 7.dp.toPx(),
                center = center,
            )
        }
        drawCircle(
            color = dotColor,
            radius = 4.dp.toPx(),
            center = center,
        )
    }
}

@Composable
fun QzyriumBadge(
    text: String,
    color: Color = LocalQzyriumColors.current.primary,
    modifier: Modifier = Modifier,
    backgroundColor: Color = color.copy(alpha = 0.14f),
    cornerRadius: Dp = 6.dp,
    fontSize: TextUnit = 12.sp,
    fontWeight: FontWeight = FontWeight.Medium,
    horizontalPadding: Dp = 7.dp,
    verticalPadding: Dp = 3.dp,
    icon: ImageVector? = null,
    iconContentDescription: String? = null,
    iconSize: Dp = 13.dp,
) {
    Row(
        modifier = modifier
            .clip(RoundedCornerShape(cornerRadius))
            .background(backgroundColor)
            .padding(horizontal = horizontalPadding, vertical = verticalPadding),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        if (icon != null) {
            Icon(
                imageVector = icon,
                contentDescription = iconContentDescription,
                tint = color,
                modifier = Modifier.size(iconSize),
            )
        }
        Text(
            text = text,
            fontSize = fontSize,
            fontWeight = fontWeight,
            color = color,
            maxLines = 1,
            softWrap = false,
            overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis,
        )
    }
}

@Composable
fun usageRatioColor(ratio: Float): Color {
    val c = LocalQzyriumColors.current
    return when {
        ratio >= 0.9f -> c.destructive
        ratio >= 0.75f -> c.warning
        else -> c.primary
    }
}

@Composable
fun UsageProgressBar(
    ratio: Float,
    modifier: Modifier = Modifier,
    height: Dp = 4.dp,
    barColor: Color = usageRatioColor(ratio),
) {
    val c = LocalQzyriumColors.current
    Box(
        modifier = modifier
            .fillMaxWidth()
            .height(height)
            .clip(RoundedCornerShape(99.dp))
            .background(tonalTrackBg(c)),
    ) {
        if (ratio > 0f) {
            Box(
                modifier = Modifier
                    .fillMaxWidth(ratio.coerceIn(0.02f, 1f))
                    .height(height)
                    .clip(RoundedCornerShape(99.dp))
                    .background(barColor),
            )
        }
    }
}

@Composable
fun rememberCachedLogoBitmap(
    source: String?,
    proxyPort: Int? = null,
): ImageBitmap? {
    if (source.isNullOrBlank()) return null
    val context = LocalContext.current
    var bitmap by remember(source) { mutableStateOf(ProfileLogoCache.peek(source)) }
    if (bitmap == null) {
        LaunchedEffect(source, proxyPort) {
            bitmap = ProfileLogoCache.loadOrFetch(
                context = context,
                logoSource = source,
                proxyPort = proxyPort,
            )
        }
    }
    return bitmap
}

@Composable
fun SubscriptionUsageBar(
    usage: SubscriptionUsage,
    modifier: Modifier = Modifier,
) {
    val c = LocalQzyriumColors.current
    val isRu = LocalIsRussian.current
    val ratio = usage.ratio
    val barColor = usageRatioColor(ratio)
    Column(modifier = modifier.fillMaxWidth()) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = resStr(R.string.adaptive_indicators_traffic_used),
                fontSize = 13.sp,
                color = c.mutedForeground,
                maxLines = 1,
            )
            Text(
                text = if (usage.total > 0) {
                    "${formatBytes(usage.used, isRu = isRu)} / ${formatBytes(usage.total, isRu = isRu)}"
                } else {
                    resStr(R.string.adaptive_indicators_unlimited)
                },
                fontSize = 13.sp,
                fontFamily = FontFamily.Monospace,
                color = if (usage.total > 0) c.mutedForeground else barColor,
                maxLines = 1,
            )
        }
        if (usage.total > 0) {
            Spacer(Modifier.height(6.dp))
            UsageProgressBar(ratio = ratio, barColor = barColor)
        }
    }
}

@Composable
fun QrCodeCanvas(
    content: String,
    size: Dp = 180.dp,
    modifier: Modifier = Modifier,
) {
    val matrix = remember(content) { SimpleQrEncoder.encode(content) }
    if (matrix == null || matrix.isEmpty()) {
        Box(
            modifier = modifier
                .size(size)
                .clip(RoundedCornerShape(12.dp))
                .background(Color.White),
            contentAlignment = Alignment.Center,
        ) {
            Text(content, color = Color.Black, fontSize = 14.sp, modifier = Modifier.padding(12.dp))
        }
        return
    }
    Box(
        modifier = modifier
            .size(size)
            .clip(RoundedCornerShape(12.dp))
            .background(Color.White)
            .padding(10.dp),
    ) {
        Spacer(
            modifier = Modifier
                .size(size - 20.dp)
                .drawWithCache {
                    val n = matrix.size
                    val cell = this.size.width / n.toFloat()
                    val path = Path().apply {
                        for (r in 0 until n) {
                            val row = matrix[r]
                            val top = r * cell
                            val bottom = top + cell + 0.5f
                            var col = 0
                            while (col < n) {
                                if (row[col]) {
                                    val startCol = col
                                    while (col < n && row[col]) col++
                                    addRect(
                                        Rect(
                                            left = startCol * cell,
                                            top = top,
                                            right = col * cell + 0.5f,
                                            bottom = bottom,
                                        ),
                                    )
                                } else {
                                    col++
                                }
                            }
                        }
                    }
                    onDrawBehind {
                        drawPath(path = path, color = Color.Black)
                    }
                },
        )
    }
}

internal enum class DelayTier {
    NONE,
    TIMEOUT,
    GOOD,
    MEDIUM,
    HIGH,
}

internal fun classifyDelayMs(delayMs: Int?): DelayTier = when {
    delayMs == null -> DelayTier.NONE
    delayMs <= 0 -> DelayTier.TIMEOUT
    delayMs < 200 -> DelayTier.GOOD
    delayMs < 500 -> DelayTier.MEDIUM
    else -> DelayTier.HIGH
}

@Composable
fun DelayBadge(
    delayMs: Int?,
    minWidth: Dp = 44.dp,
) {
    val c = LocalQzyriumColors.current
    val msUnit = resStr(R.string.adaptive_indicators_ms)
    val (text, color) = when (classifyDelayMs(delayMs)) {
        DelayTier.NONE -> "—" to c.mutedForeground.copy(alpha = 0.65f)
        DelayTier.TIMEOUT -> resStr(R.string.adaptive_indicators_timeout) to c.destructive
        DelayTier.GOOD -> "$delayMs $msUnit" to c.success
        DelayTier.MEDIUM -> "$delayMs $msUnit" to c.warning
        DelayTier.HIGH -> "$delayMs $msUnit" to c.destructive
    }
    Box(
        modifier = Modifier.widthIn(min = minWidth),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = text,
            fontSize = 13.sp,
            fontFamily = FontFamily.Monospace,
            fontWeight = FontWeight.Medium,
            color = color,
            textAlign = TextAlign.Center,
            maxLines = 1,
            softWrap = false,
            overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis,
        )
    }
}

/**
 * Subscription/Profile icon rendering the provider logo from `profile-logo` / `x-profile-logo`
 * HTTP headers when available (cached via `ProfileLogoCache`), falling back seamlessly to the
 * remote/local vector icon.
 */
@Composable
fun ProfileAvatar(
    logo: String?,
    isRemote: Boolean,
    size: Dp,
    modifier: Modifier = Modifier,
    showBadgeBackground: Boolean = false,
    proxyPort: Int? = null,
) {
    val c = LocalQzyriumColors.current
    val loaded = rememberCachedLogoBitmap(source = logo, proxyPort = proxyPort)
    if (loaded != null) {
        Image(
            bitmap = loaded,
            contentDescription = null,
            contentScale = ContentScale.Crop,
            modifier = modifier
                .size(size)
                .clip(RoundedCornerShape(if (size >= 30.dp) 10.dp else 6.dp)),
        )
    } else if (showBadgeBackground) {
        Box(
            modifier = modifier
                .size(size)
                .clip(CircleShape)
                .background((if (isRemote) c.primary else c.warning).copy(alpha = 0.14f)),
            contentAlignment = Alignment.Center,
        ) {
            if (isRemote) {
                Icon(
                    painter = painterResource(id = R.drawable.ic_tabler_world),
                    contentDescription = null,
                    tint = c.primary,
                    modifier = Modifier.size(size * 0.56f),
                )
            } else {
                Icon(
                    imageVector = Icons.Rounded.Code,
                    contentDescription = null,
                    tint = c.warning,
                    modifier = Modifier.size(size * 0.56f),
                )
            }
        }
    } else if (isRemote) {
        Icon(
            painter = painterResource(id = R.drawable.ic_tabler_world),
            contentDescription = null,
            tint = c.primary,
            modifier = modifier.size(size),
        )
    } else {
        Icon(
            imageVector = Icons.Rounded.Code,
            contentDescription = null,
            tint = c.warning,
            modifier = modifier.size(size),
        )
    }
}

/**
 * Cached remote icon for Clash proxy groups and nested-group proxy tiles
 * (matches Desktop `crates/qzyrium-gpui/src/pages/proxies.rs` group & node icons).
 */
@Composable
fun ProxyIconImage(
    iconUrl: String?,
    size: Dp,
    modifier: Modifier = Modifier,
    cornerRadius: Dp = 6.dp,
    proxyPort: Int? = null,
    showFallbackPlaceholder: Boolean = false,
) {
    val c = LocalQzyriumColors.current
    if (iconUrl.isNullOrBlank() && !showFallbackPlaceholder) return
    val wasCachedInitially = remember(iconUrl) {
        !iconUrl.isNullOrBlank() && ProfileLogoCache.peek(iconUrl) != null
    }
    val loaded = rememberCachedLogoBitmap(source = iconUrl, proxyPort = proxyPort)
    val iconAlpha by animateFloatAsState(
        targetValue = if (loaded != null) 1f else 0f,
        animationSpec = tween(durationMillis = if (wasCachedInitially) 0 else 180),
        label = "proxyIconAlpha",
    )
    Box(
        modifier = modifier
            .size(size)
            .clip(RoundedCornerShape(cornerRadius))
            .background(
                when {
                    loaded != null && iconAlpha >= 0.99f -> Color.Transparent
                    showFallbackPlaceholder -> tonalWellBg(c)
                    else -> tonalWellBg(c).copy(alpha = 0.55f)
                },
            ),
        contentAlignment = Alignment.Center,
    ) {
        if (loaded == null && showFallbackPlaceholder) {
            Icon(
                painter = painterResource(id = R.drawable.ic_tabler_world),
                contentDescription = null,
                tint = c.mutedForeground,
                modifier = Modifier.size(size * 0.54f),
            )
        }
        if (loaded != null) {
            Image(
                bitmap = loaded,
                contentDescription = null,
                contentScale = ContentScale.Fit,
                modifier = Modifier
                    .size(size)
                    .graphicsLayer { alpha = iconAlpha },
            )
        }
    }
}
