package com.qzyrium.vpn.ui.components

import android.os.Build
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.BlurredEdgeTreatment
import androidx.compose.ui.draw.blur
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.qzyrium.vpn.core.BackgroundImageManager
import com.qzyrium.vpn.core.MAX_BACKGROUND_BLUR
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import kotlinx.coroutines.delay

/**
 * Flicker-free full-bleed page background wallpaper layer.
 * - Keeps the previous decoded bitmap visible while a new image or software blur renders.
 * - Uses zero-cost hardware GPU `Modifier.blur` on Android 12+ (API 31+) for 60/120fps live slider scrubbing.
 * - Falls back to cached 3-pass downscaled software blur on Android 7–11 (API 24–30).
 */
@Composable
fun PageBackgroundLayer(
    source: String?,
    enabled: Boolean,
    blurPx: Int,
    proxyPort: Int?,
    modifier: Modifier = Modifier,
) {
    if (!enabled || source.isNullOrBlank()) return

    val c = LocalQzyriumColors.current
    val context = LocalContext.current
    val lifecycleOwner = LocalLifecycleOwner.current
    val clampedBlur = blurPx.coerceIn(0, MAX_BACKGROUND_BLUR)
    val useGpuBlur = Build.VERSION.SDK_INT >= Build.VERSION_CODES.S
    val effectiveSoftwareBlur = if (useGpuBlur) 0 else clampedBlur

    var isStarted by remember(lifecycleOwner) {
        mutableStateOf(lifecycleOwner.lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED))
    }
    var resumeGeneration by remember { mutableIntStateOf(0) }

    var bitmap by remember {
        mutableStateOf<ImageBitmap?>(
            if (isStarted) {
                BackgroundImageManager.peekBlurred(source, effectiveSoftwareBlur)
                    ?: BackgroundImageManager.peekRaw(source)
            } else {
                null
            },
        )
    }

    DisposableEffect(lifecycleOwner) {
        val observer = LifecycleEventObserver { _, event ->
            when (event) {
                Lifecycle.Event.ON_STOP -> {
                    isStarted = false
                    bitmap = null
                }
                Lifecycle.Event.ON_START -> {
                    isStarted = true
                    resumeGeneration++
                }
                else -> Unit
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose {
            lifecycleOwner.lifecycle.removeObserver(observer)
        }
    }

    LaunchedEffect(source, effectiveSoftwareBlur, proxyPort, isStarted, resumeGeneration) {
        if (!isStarted) {
            bitmap = null
            return@LaunchedEffect
        }
        val fastHit = BackgroundImageManager.peekBlurred(source, effectiveSoftwareBlur)
        if (fastHit != null) {
            bitmap = fastHit
            return@LaunchedEffect
        }
        // Debounce CPU software blur slightly on API < 31 so rapid slider dragging skips intermediate radii.
        if (effectiveSoftwareBlur > 0 && bitmap != null) {
            delay(45L)
        }
        val loaded = BackgroundImageManager.loadBackground(
            context = context,
            source = source,
            blurPx = effectiveSoftwareBlur,
            proxyPort = proxyPort,
        )
        if (!isStarted) {
            bitmap = null
            return@LaunchedEffect
        }
        if (loaded != null) {
            bitmap = loaded
        } else if (BackgroundImageManager.peekRaw(source) == null) {
            bitmap = null
        }
    }

    val currentBitmap = bitmap ?: return
    val imageAlpha = if (c.isDark) 0.24f else 0.20f
    val blurFraction = (clampedBlur.toFloat() / MAX_BACKGROUND_BLUR.coerceAtLeast(1)).coerceIn(0f, 1f)
    val scrimAlpha = (if (c.isDark) 0.35f else 0.45f) * (1f - 0.55f * blurFraction)
    val blurModifier = if (useGpuBlur && clampedBlur > 0) {
        // Scale 0..40px proportionally to crisp Compose dp blur radius while clipping to container bounds.
        Modifier
            .clipToBounds()
            .blur((clampedBlur * 0.65f).dp, edgeTreatment = BlurredEdgeTreatment.Unbounded)
    } else {
        Modifier
    }

    Box(modifier = modifier.fillMaxSize().clipToBounds()) {
        Image(
            bitmap = currentBitmap,
            contentDescription = null,
            contentScale = ContentScale.Crop,
            alpha = imageAlpha,
            modifier = Modifier
                .fillMaxSize()
                .then(blurModifier),
        )
        Box(
            modifier = Modifier
                .fillMaxSize()
                .background(c.background.copy(alpha = scrimAlpha)),
        )
    }
}
