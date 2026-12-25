package com.qzyrium.vpn.ui.components

import android.animation.ValueAnimator
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material3.Icon
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.QzyriumColors
import com.qzyrium.vpn.ui.theme.SeasonalEffect
import com.qzyrium.vpn.ui.theme.mixColor
import com.qzyrium.vpn.ui.theme.seasonalThemeById
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.exp
import kotlin.math.pow
import kotlin.math.roundToInt
import kotlin.math.sin

private const val PARTICLE_COUNT = 30

private data class ParticleSpec(
    val xNorm: Float,
    val yNorm: Float,
    val radiusDp: Float,
    val speedDpPerSec: Float,
    val driftDpPerSec: Float,
    val swayAmpDp: Float,
    val swayFreq: Float,
    val spinRadPerSec: Float,
    val spinPhase: Float,
    val twinkleFreq: Float,
    val phase: Float,
    val alpha: Float,
    val variant: Int,
    val coolTint: Float,
)

private fun hashU32(seed: Int): Int {
    var x = seed
    x = x xor (x ushr 16)
    x *= 0x7feb352d
    x = x xor (x ushr 15)
    x *= 0x846ca68b.toInt()
    x = x xor (x ushr 16)
    return x
}

private fun hashF32(seed: Int): Float =
    (hashU32(seed) and 0x00ffffff).toFloat() / 16_777_215f

private fun gaussian(u: Float, center: Float, sigma: Float): Float {
    val d = (u - center) / sigma
    return exp(-0.5f * d * d)
}

private fun smoothstep(t: Float): Float {
    val c = t.coerceIn(0f, 1f)
    return c * c * (3f - 2f * c)
}

private fun buildParticles(): List<ParticleSpec> = List(PARTICLE_COUNT) { i ->
    val base = i * 19 + 0x9e3779b9.toInt()
    val r0 = hashF32(base xor 1)
    val r1 = hashF32(base xor 2)
    val r2 = hashF32(base xor 3)
    val r3 = hashF32(base xor 4)
    val r4 = hashF32(base xor 5)
    val r5 = hashF32(base xor 6)
    val r6 = hashF32(base xor 7)
    val r7 = hashF32(base xor 8)

    val spinDir = if ((i and 1) == 0) 1f else -1f
    val radiusDp: Float
    val speedDp: Float
    val driftDp: Float
    val swayDp: Float
    val alpha: Float
    val variant: Int
    val spinSpeed: Float
    when {
        i < 12 -> {
            radiusDp = 3.8f + r2 * 0.9f
            speedDp = 12f + r3 * 7f
            driftDp = 2.5f + r4 * 3.5f
            swayDp = 6f + r5 * 6f
            alpha = 0.15f + r6 * 0.09f
            variant = 2
            spinSpeed = 0.15f + r2 * 0.20f
        }
        i < 23 -> {
            radiusDp = 5.0f + r2 * 1.2f
            speedDp = 18f + r3 * 9f
            driftDp = 4f + r4 * 5f
            swayDp = 10f + r5 * 9f
            alpha = 0.22f + r6 * 0.11f
            variant = i % 3
            spinSpeed = 0.20f + r2 * 0.24f
        }
        else -> {
            radiusDp = 6.4f + r2 * 1.3f
            speedDp = 24f + r3 * 10f
            driftDp = 6f + r4 * 6f
            swayDp = 14f + r5 * 11f
            alpha = 0.28f + r6 * 0.12f
            variant = i % 2
            spinSpeed = 0.24f + r2 * 0.28f
        }
    }

    ParticleSpec(
        xNorm = r0,
        yNorm = r1,
        radiusDp = radiusDp,
        speedDpPerSec = speedDp,
        driftDpPerSec = driftDp,
        swayAmpDp = swayDp,
        swayFreq = 0.45f + r5 * 0.60f,
        spinRadPerSec = spinDir * spinSpeed,
        spinPhase = r6 * (2.0 * PI).toFloat(),
        twinkleFreq = 0.75f + r7 * 1.25f,
        phase = r7 * (2.0 * PI).toFloat(),
        alpha = alpha,
        variant = variant,
        coolTint = 0.14f + r4 * 0.26f,
    )
}

private fun posMod(v: Float, m: Float): Float {
    val r = v % m
    return if (r < 0f) r + m else r
}

private fun DrawScope.drawCrystallineSnowflake(
    cx: Float,
    cy: Float,
    radius: Float,
    rotationRad: Float,
    color: Color,
    ornate: Boolean,
    scratchPath: Path,
) {
    val strokeW = (radius * 0.145f).coerceIn(1.0f, 2.2f)
    val step = (PI / 3.0).toFloat()
    val barbAngle = (PI / 4.0).toFloat()
    val barbPos = 0.62f
    val barbLen = radius * 0.30f

    for (k in 0 until 6) {
        val a = rotationRad + k * step
        val dx = cos(a)
        val dy = sin(a)
        val tipX = cx + dx * radius
        val tipY = cy + dy * radius
        drawLine(
            color = color,
            start = Offset(cx, cy),
            end = Offset(tipX, tipY),
            strokeWidth = strokeW,
            cap = StrokeCap.Round,
        )

        val jx = cx + dx * radius * barbPos
        val jy = cy + dy * radius * barbPos
        val b1a = a - barbAngle
        val b2a = a + barbAngle
        drawLine(
            color = color,
            start = Offset(jx, jy),
            end = Offset(jx + cos(b1a) * barbLen, jy + sin(b1a) * barbLen),
            strokeWidth = strokeW * 0.9f,
            cap = StrokeCap.Round,
        )
        drawLine(
            color = color,
            start = Offset(jx, jy),
            end = Offset(jx + cos(b2a) * barbLen, jy + sin(b2a) * barbLen),
            strokeWidth = strokeW * 0.9f,
            cap = StrokeCap.Round,
        )
    }

    if (ornate) {
        val hexR = radius * 0.28f
        scratchPath.reset()
        for (k in 0 until 6) {
            val a = rotationRad + k * step
            val px = cx + cos(a) * hexR
            val py = cy + sin(a) * hexR
            if (k == 0) scratchPath.moveTo(px, py) else scratchPath.lineTo(px, py)
        }
        scratchPath.close()
        drawPath(
            path = scratchPath,
            color = color,
            style = Stroke(width = strokeW * 0.85f, cap = StrokeCap.Round, join = StrokeJoin.Round),
        )
    }
}

private fun DrawScope.drawHeartParticle(
    cx: Float,
    cy: Float,
    radius: Float,
    rotationDeg: Float,
    color: Color,
    outlineOnly: Boolean,
    scratchPath: Path,
) {
    rotate(degrees = rotationDeg, pivot = Offset(cx, cy)) {
        scratchPath.reset()
        val r = radius
        scratchPath.moveTo(cx, cy + r * 0.85f)
        scratchPath.cubicTo(cx - r * 1.15f, cy + r * 0.15f, cx - r * 1.05f, cy - r * 0.95f, cx, cy - r * 0.28f)
        scratchPath.cubicTo(cx + r * 1.05f, cy - r * 0.95f, cx + r * 1.15f, cy + r * 0.15f, cx, cy + r * 0.85f)
        scratchPath.close()
        if (outlineOnly) {
            drawPath(
                path = scratchPath,
                color = color,
                style = Stroke(width = (r * 0.22f).coerceIn(1.1f, 2.2f), cap = StrokeCap.Round, join = StrokeJoin.Round),
            )
        } else {
            drawPath(path = scratchPath, color = color)
        }
    }
}

private fun DrawScope.drawPetalParticle(
    cx: Float,
    cy: Float,
    radius: Float,
    rotationDeg: Float,
    color: Color,
    notched: Boolean,
    scratchPath: Path,
) {
    rotate(degrees = rotationDeg, pivot = Offset(cx, cy)) {
        scratchPath.reset()
        val r = radius
        scratchPath.moveTo(cx, cy + r * 0.9f)
        scratchPath.cubicTo(cx - r * 0.85f, cy + r * 0.35f, cx - r * 0.72f, cy - r * 0.65f, cx - r * 0.22f, cy - r * 0.9f)
        if (notched) {
            scratchPath.lineTo(cx, cy - r * 0.56f)
            scratchPath.lineTo(cx + r * 0.22f, cy - r * 0.9f)
        }
        scratchPath.cubicTo(cx + r * 0.72f, cy - r * 0.65f, cx + r * 0.85f, cy + r * 0.35f, cx, cy + r * 0.9f)
        scratchPath.close()
        drawPath(path = scratchPath, color = color)
    }
}

private fun DrawScope.drawLeafParticle(
    cx: Float,
    cy: Float,
    radius: Float,
    rotationDeg: Float,
    color: Color,
    maple: Boolean,
    scratchPath: Path,
) {
    rotate(degrees = rotationDeg, pivot = Offset(cx, cy)) {
        scratchPath.reset()
        val r = radius
        if (maple) {
            scratchPath.moveTo(cx, cy - r)
            scratchPath.lineTo(cx + r * 0.25f, cy - r * 0.35f)
            scratchPath.lineTo(cx + r * 0.85f, cy - r * 0.45f)
            scratchPath.lineTo(cx + r * 0.48f, cy + r * 0.05f)
            scratchPath.lineTo(cx + r * 0.92f, cy + r * 0.32f)
            scratchPath.lineTo(cx + r * 0.25f, cy + r * 0.55f)
            scratchPath.lineTo(cx, cy + r * 0.95f)
            scratchPath.lineTo(cx - r * 0.25f, cy + r * 0.55f)
            scratchPath.lineTo(cx - r * 0.92f, cy + r * 0.32f)
            scratchPath.lineTo(cx - r * 0.48f, cy + r * 0.05f)
            scratchPath.lineTo(cx - r * 0.85f, cy - r * 0.45f)
            scratchPath.lineTo(cx - r * 0.25f, cy - r * 0.35f)
            scratchPath.close()
        } else {
            scratchPath.moveTo(cx, cy - r)
            scratchPath.cubicTo(cx + r * 0.78f, cy - r * 0.3f, cx + r * 0.72f, cy + r * 0.55f, cx, cy + r * 0.95f)
            scratchPath.cubicTo(cx - r * 0.72f, cy + r * 0.55f, cx - r * 0.78f, cy - r * 0.3f, cx, cy - r)
            scratchPath.close()
        }
        drawPath(path = scratchPath, color = color)
    }
}

private fun DrawScope.drawSpookyParticle(
    cx: Float,
    cy: Float,
    radius: Float,
    rotationDeg: Float,
    color: Color,
    variant: Int,
    scratchPath: Path,
) {
    rotate(degrees = rotationDeg, pivot = Offset(cx, cy)) {
        scratchPath.reset()
        val r = radius
        when (variant) {
            0 -> {
                // Stylized bat silhouette
                scratchPath.moveTo(cx, cy - r * 0.25f)
                scratchPath.lineTo(cx - r * 0.16f, cy - r * 0.48f)
                scratchPath.lineTo(cx - r * 0.28f, cy - r * 0.22f)
                scratchPath.quadraticTo(cx - r * 0.75f, cy - r * 0.35f, cx - r * 1.15f, cy - r * 0.65f)
                scratchPath.quadraticTo(cx - r * 1.05f, cy + r * 0.18f, cx - r * 0.68f, cy + r * 0.35f)
                scratchPath.quadraticTo(cx - r * 0.40f, cy + r * 0.12f, cx - r * 0.25f, cy + r * 0.35f)
                scratchPath.lineTo(cx, cy + r * 0.52f)
                scratchPath.lineTo(cx + r * 0.25f, cy + r * 0.35f)
                scratchPath.quadraticTo(cx + r * 0.40f, cy + r * 0.12f, cx + r * 0.68f, cy + r * 0.35f)
                scratchPath.quadraticTo(cx + r * 1.05f, cy + r * 0.18f, cx + r * 1.15f, cy - r * 0.65f)
                scratchPath.quadraticTo(cx + r * 0.75f, cy - r * 0.35f, cx + r * 0.28f, cy - r * 0.22f)
                scratchPath.lineTo(cx + r * 0.16f, cy - r * 0.48f)
                scratchPath.close()
                drawPath(path = scratchPath, color = color)
            }
            1 -> {
                // 4-point mystic star spark
                scratchPath.moveTo(cx, cy - r * 0.95f)
                scratchPath.quadraticTo(cx, cy, cx + r * 0.95f, cy)
                scratchPath.quadraticTo(cx, cy, cx, cy + r * 0.95f)
                scratchPath.quadraticTo(cx, cy, cx - r * 0.95f, cy)
                scratchPath.quadraticTo(cx, cy, cx, cy - r * 0.95f)
                scratchPath.close()
                drawPath(path = scratchPath, color = color)
            }
            else -> {
                // Crescent moon
                scratchPath.moveTo(cx + r * 0.35f, cy - r * 0.85f)
                scratchPath.cubicTo(cx - r * 0.85f, cy - r * 0.75f, cx - r * 0.85f, cy + r * 0.75f, cx + r * 0.35f, cy + r * 0.85f)
                scratchPath.cubicTo(cx - r * 0.25f, cy + r * 0.50f, cx - r * 0.25f, cy - r * 0.50f, cx + r * 0.35f, cy - r * 0.85f)
                scratchPath.close()
                drawPath(path = scratchPath, color = color)
            }
        }
    }
}

/**
 * Seasonal top-border card accent whenever `colors.seasonalEffect != null`.
 *
 * Uses `drawWithCache` so all curves, `Path`s, and `Brush`es are precomputed once per card size
 * with zero per-frame allocations during redraws or scroll.
 */
internal fun Modifier.seasonalSnowdriftCap(
    colors: QzyriumColors,
    cornerRadius: Dp,
): Modifier {
    val effect = colors.seasonalEffect ?: return this
    return when (effect) {
        SeasonalEffect.SNOW -> snowdriftCapModifier(colors, cornerRadius)
        SeasonalEffect.SPOOKY -> spookyCapModifier(colors, cornerRadius)
        SeasonalEffect.FIREFLIES -> fireflyCapModifier(colors, cornerRadius)
        SeasonalEffect.HEARTS, SeasonalEffect.SAKURA, SeasonalEffect.LEAVES ->
            botanicalCapModifier(colors, effect, cornerRadius)
    }
}

private fun Modifier.snowdriftCapModifier(
    colors: QzyriumColors,
    cornerRadius: Dp,
): Modifier {
    val backDrift = mixColor(colors.primary, 0.22f, Color.White).copy(
        alpha = if (colors.isDark) 0.46f else 0.54f,
    )
    val frontDrift = mixColor(colors.primary, 0.04f, Color.White).copy(
        alpha = if (colors.isDark) 0.95f else 0.96f,
    )
    val frostHalo = mixColor(colors.primary, 0.32f, Color.White).copy(
        alpha = if (colors.isDark) 0.14f else 0.11f,
    )
    val icicleColor = mixColor(colors.primary, 0.30f, Color.White).copy(
        alpha = if (colors.isDark) 0.34f else 0.38f,
    )

    return this.drawWithCache {
        val w = size.width
        val h = size.height
        if (w < 44f * density || h < 18f * density) {
            return@drawWithCache onDrawWithContent { drawContent() }
        }

        val cornerInset = (cornerRadius.toPx() * 0.48f).coerceIn(4f * density, 11f * density)
        val span = (w - cornerInset * 2f).coerceAtLeast(16f * density)
        val steps = (span / (7f * density)).roundToInt().coerceIn(18, 48)

        val seed = hashU32((w / (18f * density)).roundToInt() * 374761393)
        val rL = hashF32(seed xor 1)
        val rR = hashF32(seed xor 2)
        val rM = hashF32(seed xor 3)
        val rLh = hashF32(seed xor 4)
        val rRh = hashF32(seed xor 5)

        val cLeft = 0.16f + rL * 0.10f
        val cRight = 0.74f + rR * 0.10f
        val cMid = 0.43f + rM * 0.14f
        val hasMid = span >= 220f * density
        val sLeft = 0.115f + rLh * 0.035f
        val sRight = 0.110f + rRh * 0.035f
        val sMid = 0.105f
        val hLeft = 4.6f + rLh * 2.0f
        val hRight = 4.2f + rRh * 2.0f
        val hMid = if (hasMid) 2.6f + rM * 1.4f else 0f

        val haloBrush = Brush.verticalGradient(
            colors = listOf(frostHalo, Color.Transparent),
            startY = 0f,
            endY = 12f * density,
        )

        val xs = FloatArray(steps + 1)
        val backBot = FloatArray(steps + 1)
        val frontBot = FloatArray(steps + 1)
        val invSteps = 1f / steps.toFloat()
        for (i in 0..steps) {
            val u = i * invSteps
            val env = smoothstep(u / 0.10f) * smoothstep((1f - u) / 0.10f)
            val frontMound = hLeft * gaussian(u, cLeft, sLeft) +
                hRight * gaussian(u, cRight, sRight) +
                if (hasMid) hMid * gaussian(u, cMid, sMid) else 0f
            val backMound = hLeft * 1.08f * gaussian(u, cLeft + 0.03f, sLeft * 1.22f) +
                hRight * 1.08f * gaussian(u, cRight - 0.03f, sRight * 1.22f) +
                if (hasMid) hMid * 1.05f * gaussian(u, cMid + 0.02f, sMid * 1.25f) else 0f
            xs[i] = cornerInset + span * u
            frontBot[i] = (1.6f + frontMound * 0.65f) * env * density
            backBot[i] = (1.8f + backMound * 0.78f) * env * density
        }

        val baseY = 1.0f * density
        val backPath = Path().apply {
            moveTo(xs[0], baseY)
            lineTo(xs[steps], baseY)
            for (i in steps downTo 0) lineTo(xs[i], baseY + backBot[i])
            close()
        }
        val frontPath = Path().apply {
            moveTo(xs[0], baseY)
            lineTo(xs[steps], baseY)
            for (i in steps downTo 0) lineTo(xs[i], baseY + frontBot[i])
            close()
        }

        val iciclesPath = if (hasMid) {
            Path().apply {
                val us = floatArrayOf(
                    (cLeft - 0.04f).coerceIn(0.06f, 0.94f),
                    (cLeft + 0.05f).coerceIn(0.06f, 0.94f),
                    (cRight - 0.03f).coerceIn(0.06f, 0.94f),
                    (cRight + 0.04f).coerceIn(0.06f, 0.94f),
                )
                val lens = floatArrayOf(4.4f + rLh * 1.4f, 3.0f + rL * 1.1f, 4.2f + rRh * 1.3f, 2.8f + rR * 1.0f)
                val hws = floatArrayOf(1.35f, 1.05f, 1.3f, 1.0f)
                for (k in 0 until 4) {
                    val uClamped = us[k]
                    val si = (uClamped * steps).roundToInt().coerceIn(0, steps)
                    val ix = cornerInset + span * uClamped
                    val itop = baseY + frontBot[si] * 0.75f
                    moveTo(ix - hws[k] * density, itop)
                    lineTo(ix + hws[k] * density, itop)
                    lineTo(ix, itop + lens[k] * density)
                    close()
                }
            }
        } else {
            null
        }

        onDrawWithContent {
            drawContent()
            drawRect(brush = haloBrush)
            drawPath(backPath, backDrift)
            drawPath(frontPath, frontDrift)
            if (iciclesPath != null) {
                drawPath(iciclesPath, icicleColor)
            }
        }
    }
}

private fun Modifier.spookyCapModifier(
    colors: QzyriumColors,
    cornerRadius: Dp,
): Modifier {
    val rimGlow = mixColor(colors.primary, 0.42f, colors.info).copy(alpha = 0.13f)
    val webColor = mixColor(colors.foreground, 0.72f, colors.info).copy(alpha = 0.24f)

    return this.drawWithCache {
        val w = size.width
        val h = size.height
        if (w < 64f * density || h < 24f * density) {
            return@drawWithCache onDrawWithContent { drawContent() }
        }
        val haloBrush = Brush.verticalGradient(
            colors = listOf(rimGlow, Color.Transparent),
            startY = 0f,
            endY = 12f * density,
        )
        val cornerInset = (cornerRadius.toPx() * 0.45f).coerceAtLeast(3.5f * density)
        val webPath = if (w >= 160f * density) {
            Path().apply {
                val ax = w - cornerInset
                val ay = 1.5f * density
                val maxR = (w * 0.14f).coerceIn(18f * density, 28f * density)
                val angles = floatArrayOf(
                    (PI * 0.98).toFloat(),
                    (PI * 0.86).toFloat(),
                    (PI * 0.74).toFloat(),
                    (PI * 0.62).toFloat(),
                    (PI * 0.51).toFloat(),
                )
                for (a in angles) {
                    moveTo(ax, ay)
                    lineTo(ax + cos(a) * maxR, ay + sin(a) * maxR)
                }
                val rings = floatArrayOf(0.36f, 0.66f, 0.94f)
                for (frac in rings) {
                    val r = maxR * frac
                    for (seg in 0 until angles.size - 1) {
                        val a0 = angles[seg]
                        val a1 = angles[seg + 1]
                        val am = (a0 + a1) * 0.5f
                        moveTo(ax + cos(a0) * r, ay + sin(a0) * r)
                        lineTo(ax + cos(am) * r * 0.87f, ay + sin(am) * r * 0.87f)
                        lineTo(ax + cos(a1) * r, ay + sin(a1) * r)
                    }
                }
            }
        } else {
            null
        }
        val webStroke = Stroke(width = 0.9f * density, cap = StrokeCap.Round, join = StrokeJoin.Round)

        onDrawWithContent {
            drawContent()
            drawRect(brush = haloBrush)
            if (webPath != null) {
                drawPath(webPath, webColor, style = webStroke)
            }
        }
    }
}

private fun Modifier.fireflyCapModifier(
    colors: QzyriumColors,
    cornerRadius: Dp,
): Modifier {
    val sheen = mixColor(colors.primary, 0.55f, colors.warning).copy(alpha = 0.12f)
    val amber = colors.warning
    val teal = colors.primary

    return this.drawWithCache {
        val w = size.width
        val h = size.height
        if (w < 56f * density || h < 18f * density) {
            return@drawWithCache onDrawWithContent { drawContent() }
        }
        val haloBrush = Brush.verticalGradient(
            colors = listOf(sheen, Color.Transparent),
            startY = 0f,
            endY = 12f * density,
        )
        val cornerInset = (cornerRadius.toPx() * 0.50f).coerceIn(5f * density, 12f * density)
        val span = (w - cornerInset * 2f).coerceAtLeast(16f * density)
        val seed = hashU32((w / (24f * density)).roundToInt() * 374761393)
        val count = if (span >= 240f * density) 3 else 2
        val xs = FloatArray(count) { idx ->
            val u = when {
                count == 2 && idx == 0 -> 0.16f + hashF32(seed xor 1) * 0.14f
                count == 2 -> 0.72f + hashF32(seed xor 2) * 0.14f
                idx == 0 -> 0.14f + hashF32(seed xor 1) * 0.10f
                idx == 1 -> 0.46f + hashF32(seed xor 2) * 0.12f
                else -> 0.76f + hashF32(seed xor 3) * 0.12f
            }
            cornerInset + span * u
        }
        val y = 4.2f * density
        val outerR = 4.5f * density
        val coreR = 1.4f * density

        onDrawWithContent {
            drawContent()
            drawRect(brush = haloBrush)
            for (idx in 0 until count) {
                val col = if (idx == 1) teal else amber
                val center = Offset(xs[idx], y)
                drawCircle(col.copy(alpha = 0.18f), radius = outerR, center = center)
                drawCircle(mixColor(Color.White, 0.55f, col).copy(alpha = 0.90f), radius = coreR, center = center)
            }
        }
    }
}

private fun Modifier.botanicalCapModifier(
    colors: QzyriumColors,
    effect: SeasonalEffect,
    cornerRadius: Dp,
): Modifier {
    val sheen = when (effect) {
        SeasonalEffect.HEARTS -> mixColor(colors.primary, 0.30f, colors.warning).copy(alpha = 0.13f)
        SeasonalEffect.SAKURA -> mixColor(colors.primary, 0.25f, Color.White).copy(alpha = 0.13f)
        SeasonalEffect.LEAVES -> mixColor(colors.primary, 0.35f, colors.warning).copy(alpha = 0.14f)
        else -> colors.primary.copy(alpha = 0.12f)
    }
    val accentA = when (effect) {
        SeasonalEffect.HEARTS -> mixColor(colors.primary, 0.15f, Color.White).copy(alpha = 0.80f)
        SeasonalEffect.SAKURA -> mixColor(colors.primary, 0.18f, Color.White).copy(alpha = 0.82f)
        SeasonalEffect.LEAVES -> colors.primary.copy(alpha = 0.82f)
        else -> colors.primary.copy(alpha = 0.80f)
    }
    val accentB = when (effect) {
        SeasonalEffect.HEARTS -> mixColor(colors.destructive, 0.25f, colors.warning).copy(alpha = 0.72f)
        SeasonalEffect.SAKURA -> mixColor(colors.primary, 0.42f, Color.White).copy(alpha = 0.76f)
        SeasonalEffect.LEAVES -> mixColor(colors.destructive, 0.45f, colors.warning).copy(alpha = 0.76f)
        else -> colors.warning.copy(alpha = 0.75f)
    }

    return this.drawWithCache {
        val w = size.width
        val h = size.height
        if (w < 56f * density || h < 18f * density) {
            return@drawWithCache onDrawWithContent { drawContent() }
        }
        val haloBrush = Brush.verticalGradient(
            colors = listOf(sheen, Color.Transparent),
            startY = 0f,
            endY = 12f * density,
        )
        val cornerInset = (cornerRadius.toPx() * 0.50f).coerceIn(5f * density, 12f * density)
        val span = (w - cornerInset * 2f).coerceAtLeast(16f * density)
        val seed = hashU32((w / (20f * density)).roundToInt() * 374761393)
        val count = when {
            span >= 280f * density -> 4
            span >= 160f * density -> 3
            else -> 2
        }
        val xs = FloatArray(count) { idx ->
            val rU = hashF32(seed xor (idx + 1))
            val u = when {
                count == 2 && idx == 0 -> 0.14f + rU * 0.12f
                count == 2 -> 0.74f + rU * 0.12f
                count == 3 && idx == 0 -> 0.13f + rU * 0.10f
                count == 3 && idx == 1 -> 0.45f + rU * 0.12f
                count == 3 -> 0.77f + rU * 0.10f
                idx == 0 -> 0.11f + rU * 0.08f
                idx == 1 -> 0.34f + rU * 0.09f
                idx == 2 -> 0.62f + rU * 0.09f
                else -> 0.81f + rU * 0.08f
            }
            cornerInset + span * u
        }
        val rots = FloatArray(count) { idx -> (hashF32(seed xor (idx + 11)) - 0.5f) * 65f }
        val y = 5.4f * density
        val scratchPath = Path()

        onDrawWithContent {
            drawContent()
            drawRect(brush = haloBrush)
            for (idx in 0 until count) {
                val r = (if ((idx and 1) == 0) 4.4f else 3.6f) * density
                val col = if ((idx and 1) == 0) accentA else accentB
                when (effect) {
                    SeasonalEffect.HEARTS -> drawHeartParticle(xs[idx], y, r, rots[idx], col, false, scratchPath)
                    SeasonalEffect.SAKURA -> drawPetalParticle(xs[idx], y, r, rots[idx], col, true, scratchPath)
                    SeasonalEffect.LEAVES -> drawLeafParticle(xs[idx], y, r, rots[idx], col, (idx and 1) == 0, scratchPath)
                    else -> Unit
                }
            }
        }
    }
}

private fun buildGarlandWirePath(w: Float, density: Float): Path? {
    if (w < 140f * density) return null
    val swagCount = (w / (185f * density)).roundToInt().coerceIn(2, 6)
    val swagW = w / swagCount.toFloat()
    val dip = 9.5f * density
    val topY = 1.0f * density

    val wirePath = Path()
    var started = false
    for (s in 0 until swagCount) {
        val sx = s * swagW
        val segs = 12
        for (k in 0..segs) {
            val u = k.toFloat() / segs.toFloat()
            val px = sx + u * swagW
            val py = topY + 4f * u * (1f - u) * dip
            if (!started) {
                wirePath.moveTo(px, py)
                started = true
            } else {
                wirePath.lineTo(px, py)
            }
        }
    }
    return wirePath
}

private fun DrawScope.drawFestiveGarland(
    t: Float,
    wirePath: Path?,
    wireStroke: Stroke,
    wireColor: Color,
    palette: List<Color>,
) {
    val w = size.width
    if (wirePath == null || w < 140f * density) return
    val swagCount = (w / (185f * density)).roundToInt().coerceIn(2, 6)
    val swagW = w / swagCount.toFloat()
    val dip = 9.5f * density
    val topY = 1.0f * density

    drawPath(path = wirePath, color = wireColor, style = wireStroke)

    val bulbsPerSwag = 3
    var bulbIdx = 0
    for (s in 0 until swagCount) {
        val sx = s * swagW
        for (b in 0 until bulbsPerSwag) {
            val u = (b + 0.5f) / bulbsPerSwag.toFloat()
            val bx = sx + u * swagW
            val by = topY + 4f * u * (1f - u) * dip + 2.4f * density
            val color = palette[bulbIdx % palette.size]
            val phase = bulbIdx * 1.37f
            val freq = 0.72f + (bulbIdx % 3) * 0.18f
            val breath = 0.60f + 0.40f * sin(t * freq + phase)
            val center = Offset(bx, by)

            drawCircle(color = color.copy(alpha = 0.08f * breath), radius = 9.5f * density, center = center)
            drawCircle(color = color.copy(alpha = 0.20f * breath), radius = 4.8f * density, center = center)
            drawCircle(color = color.copy(alpha = 0.84f * breath), radius = 2.15f * density, center = center)
            drawCircle(
                color = Color.White.copy(alpha = 0.85f * breath),
                radius = 0.9f * density,
                center = Offset(bx, by - 0.3f * density),
            )
            bulbIdx++
        }
    }
}

@Composable
internal fun SeasonalOverlay(
    effect: SeasonalEffect?,
    modifier: Modifier = Modifier,
) {
    val activeEffect = effect ?: return

    val colors = LocalQzyriumColors.current
    val particles = remember { buildParticles() }
    val scratchPath = remember { Path() }
    val lifecycleOwner = LocalLifecycleOwner.current
    val animatorsEnabled = remember {
        runCatching { ValueAnimator.areAnimatorsEnabled() }.getOrDefault(true)
    }
    var elapsedSecs by remember { mutableFloatStateOf(0f) }

    LaunchedEffect(activeEffect, lifecycleOwner, animatorsEnabled) {
        if (!animatorsEnabled) return@LaunchedEffect
        lifecycleOwner.lifecycle.repeatOnLifecycle(Lifecycle.State.RESUMED) {
            var lastNs = 0L
            while (true) {
                withFrameNanos { frameNs ->
                    if (lastNs != 0L) {
                        val dt = ((frameNs - lastNs) / 1_000_000_000f).coerceIn(0f, 0.05f)
                        elapsedSecs += dt
                    }
                    lastNs = frameNs
                }
            }
        }
    }

    val snowBase = if (colors.isDark) Color.White else mixColor(colors.primary, 0.45f, Color.White)
    val primary = colors.primary
    val warning = colors.warning
    val destructive = colors.destructive
    val success = colors.success
    val info = colors.info
    val topGlow = when (activeEffect) {
        SeasonalEffect.SNOW -> primary.copy(alpha = if (colors.isDark) 0.055f else 0.04f)
        SeasonalEffect.HEARTS -> mixColor(primary, 0.28f, warning).copy(alpha = 0.055f)
        SeasonalEffect.SAKURA -> mixColor(primary, 0.20f, success).copy(alpha = 0.05f)
        SeasonalEffect.FIREFLIES -> mixColor(primary, 0.45f, warning).copy(alpha = 0.05f)
        SeasonalEffect.LEAVES -> mixColor(primary, 0.35f, warning).copy(alpha = 0.055f)
        SeasonalEffect.SPOOKY -> mixColor(info, 0.45f, primary).copy(alpha = 0.06f)
    }
    val wireColor = colors.foreground.copy(alpha = if (colors.isDark) 0.14f else 0.12f)
    // Draped festive garland strictly on New Year (`SNOW`) only
    val garlandPalette = remember(colors, activeEffect) {
        if (activeEffect == SeasonalEffect.SNOW) {
            listOf(colors.warning, colors.primary, colors.destructive, colors.success)
        } else {
            null
        }
    }

    Spacer(
        modifier = modifier
            .fillMaxSize()
            .drawWithCache {
                val w = size.width
                val h = size.height
                if (w < 40f || h < 40f) {
                    return@drawWithCache onDrawBehind {}
                }
                val topGlowBrush = Brush.verticalGradient(
                    colors = listOf(topGlow, Color.Transparent),
                    startY = 0f,
                    endY = (h * 0.16f).coerceAtMost(120f * density),
                )
                val wirePath = if (garlandPalette != null) buildGarlandWirePath(w, density) else null
                val wireStroke = Stroke(
                    width = 1.0f * density,
                    cap = StrokeCap.Round,
                    join = StrokeJoin.Round,
                )
                val margin = 24f * density
                val spanW = w + margin * 2f
                val spanH = h + margin * 2f

                onDrawBehind {
                    val t = elapsedSecs
                    drawRect(brush = topGlowBrush)
                    if (garlandPalette != null) {
                        drawFestiveGarland(t, wirePath, wireStroke, wireColor, garlandPalette)
                    }

                    if (activeEffect == SeasonalEffect.FIREFLIES) {
                        for ((idx, item) in particles.withIndex()) {
                            val fx = 0.18f + item.swayFreq * 0.25f
                            val fy = 0.14f + item.twinkleFreq * 0.18f
                            val ampX = (26f + item.swayAmpDp * 2.4f) * density
                            val ampY = (18f + item.swayAmpDp * 1.8f) * density
                            val cx = posMod(item.xNorm * w + sin(t * fx + item.phase) * ampX, w)
                            val cy = posMod(item.yNorm * h + cos(t * fy + item.spinPhase) * ampY, h)
                            val topFade = ((cy + 6f * density) / (36f * density)).coerceIn(0f, 1f)
                            val botFade = ((h - cy + 6f * density) / (48f * density)).coerceIn(0f, 1f)
                            val edgeFade = minOf(topFade, botFade)
                            if (edgeFade <= 0.01f) continue
                            val pulse = (0.5f + 0.5f * sin(t * (0.55f + item.twinkleFreq * 0.55f) + item.phase)).pow(2.2f)
                            val vis = (0.14f + 0.86f * pulse) * edgeFade
                            val col = when (idx % 5) {
                                0, 1, 2 -> warning
                                3 -> primary
                                else -> success
                            }
                            val baseR = (item.radiusDp * 0.32f).coerceIn(1.2f, 2.3f) * density
                            val center = Offset(cx, cy)
                            drawCircle(col.copy(alpha = 0.11f * vis), radius = baseR * 5.0f, center = center)
                            drawCircle(col.copy(alpha = 0.28f * vis), radius = baseR * 2.4f, center = center)
                            drawCircle(mixColor(Color.White, 0.55f * pulse, col).copy(alpha = 0.85f * vis), radius = baseR, center = center)
                        }
                        return@onDrawBehind
                    }

                    for ((idx, item) in particles.withIndex()) {
                        val cx: Float
                        val cy: Float
                        val rotRad: Float
                        when (activeEffect) {
                            SeasonalEffect.SNOW -> {
                                val yRaw = posMod(item.yNorm * spanH + t * item.speedDpPerSec * density, spanH)
                                val sway = sin(t * item.swayFreq + item.phase) * item.swayAmpDp * density
                                val xRaw = posMod(item.xNorm * spanW + t * item.driftDpPerSec * density + sway, spanW)
                                cx = xRaw - margin
                                cy = yRaw - margin
                                rotRad = item.spinPhase + t * item.spinRadPerSec
                            }
                            SeasonalEffect.HEARTS -> {
                                val yRaw = posMod(item.yNorm * spanH - t * item.speedDpPerSec * 0.78f * density, spanH)
                                val sway = sin(t * item.swayFreq * 0.9f + item.phase) * item.swayAmpDp * 1.25f * density
                                val xRaw = posMod(item.xNorm * spanW + t * item.driftDpPerSec * 0.45f * density + sway, spanW)
                                cx = xRaw - margin
                                cy = yRaw - margin
                                rotRad = if (item.variant == 2) item.spinPhase + t * item.spinRadPerSec * 0.8f else sin(t * item.swayFreq + item.phase) * 0.24f
                            }
                            SeasonalEffect.SAKURA -> {
                                val yRaw = posMod(item.yNorm * spanH + t * item.speedDpPerSec * 0.85f * density, spanH)
                                val sway = sin(t * item.swayFreq * 1.15f + item.phase) * item.swayAmpDp * 1.45f * density
                                val xRaw = posMod(item.xNorm * spanW + t * item.driftDpPerSec * 2.4f * density + sway, spanW)
                                cx = xRaw - margin
                                cy = yRaw - margin
                                rotRad = item.spinPhase + t * item.spinRadPerSec * 1.3f
                            }
                            SeasonalEffect.LEAVES -> {
                                val yRaw = posMod(item.yNorm * spanH + t * item.speedDpPerSec * 0.92f * density, spanH)
                                val sway = sin(t * item.swayFreq * 1.1f + item.phase) * item.swayAmpDp * 1.85f * density
                                val xRaw = posMod(item.xNorm * spanW + t * item.driftDpPerSec * 1.35f * density + sway, spanW)
                                cx = xRaw - margin
                                cy = yRaw - margin
                                rotRad = item.spinPhase + cos(t * item.swayFreq + item.phase) * 0.72f + t * item.spinRadPerSec * 0.55f
                            }
                            SeasonalEffect.SPOOKY -> {
                                if (item.variant == 0) {
                                    val dir = if ((idx and 1) == 0) 1f else -1f
                                    val xRaw = posMod(item.xNorm * spanW + dir * t * item.speedDpPerSec * 1.15f * density, spanW)
                                    val bob = sin(t * 2.1f + item.phase) * 10f * density
                                    val yRaw = posMod(item.yNorm * spanH - t * item.driftDpPerSec * 0.55f * density + bob, spanH)
                                    cx = xRaw - margin
                                    cy = yRaw - margin
                                    rotRad = cos(t * 2.1f + item.phase) * 0.16f
                                } else {
                                    val yRaw = posMod(item.yNorm * spanH - t * item.speedDpPerSec * 0.55f * density, spanH)
                                    val sway = sin(t * item.swayFreq + item.phase) * item.swayAmpDp * density
                                    val xRaw = posMod(item.xNorm * spanW + sway, spanW)
                                    cx = xRaw - margin
                                    cy = yRaw - margin
                                    rotRad = if (item.variant == 2) -0.25f + sin(t * 0.45f + item.phase) * 0.15f else item.spinPhase + t * item.spinRadPerSec * 0.65f
                                }
                            }
                            SeasonalEffect.FIREFLIES -> continue
                        }

                        val topFade = ((cy + 8f * density) / (40f * density)).coerceIn(0f, 1f)
                        val bottomFade = ((h - cy + 8f * density) / (52f * density)).coerceIn(0f, 1f)
                        val edgeFade = minOf(topFade, bottomFade)
                        if (edgeFade <= 0.01f) continue

                        val twinkle = 0.85f + 0.15f * sin(t * item.twinkleFreq + item.phase)
                        val alpha = (item.alpha * edgeFade * twinkle).coerceIn(0f, 1f)
                        val baseColor = when (activeEffect) {
                            SeasonalEffect.SNOW -> mixColor(primary, item.coolTint, snowBase)
                            SeasonalEffect.HEARTS -> when (idx % 3) {
                                0 -> mixColor(primary, 0.22f, Color.White)
                                1 -> mixColor(destructive, 0.25f, primary)
                                else -> mixColor(warning, 0.35f, primary)
                            }
                            SeasonalEffect.SAKURA -> when (idx % 3) {
                                0 -> mixColor(primary, 0.15f, Color.White)
                                1 -> mixColor(primary, 0.42f, Color.White)
                                else -> mixColor(info, 0.35f, primary)
                            }
                            SeasonalEffect.LEAVES -> when (idx % 4) {
                                0 -> primary
                                1 -> warning
                                2 -> mixColor(destructive, 0.45f, warning)
                                else -> mixColor(destructive, 0.70f, primary)
                            }
                            SeasonalEffect.SPOOKY -> when (item.variant) {
                                0 -> mixColor(info, 0.55f, primary)
                                1 -> warning
                                else -> mixColor(primary, 0.35f, warning)
                            }
                            SeasonalEffect.FIREFLIES -> warning
                        }.copy(alpha = alpha)

                        val radPx = item.radiusDp * density
                        val rotDeg = (rotRad * (180.0 / PI)).toFloat()
                        when (activeEffect) {
                            SeasonalEffect.SNOW -> drawCrystallineSnowflake(
                                cx = cx,
                                cy = cy,
                                radius = radPx,
                                rotationRad = rotRad,
                                color = baseColor,
                                ornate = item.variant != 2,
                                scratchPath = scratchPath,
                            )
                            SeasonalEffect.HEARTS -> if (item.variant == 2) {
                                drawPetalParticle(cx, cy, radPx, rotDeg, baseColor, false, scratchPath)
                            } else {
                                drawHeartParticle(cx, cy, radPx, rotDeg, baseColor, item.variant == 1, scratchPath)
                            }
                            SeasonalEffect.SAKURA -> drawPetalParticle(
                                cx = cx,
                                cy = cy,
                                radius = radPx,
                                rotationDeg = rotDeg,
                                color = baseColor,
                                notched = item.variant != 1,
                                scratchPath = scratchPath,
                            )
                            SeasonalEffect.LEAVES -> drawLeafParticle(
                                cx = cx,
                                cy = cy,
                                radius = radPx,
                                rotationDeg = rotDeg,
                                color = baseColor,
                                maple = item.variant == 0,
                                scratchPath = scratchPath,
                            )
                            SeasonalEffect.SPOOKY -> drawSpookyParticle(
                                cx = cx,
                                cy = cy,
                                radius = radPx,
                                rotationDeg = rotDeg,
                                color = baseColor,
                                variant = item.variant,
                                scratchPath = scratchPath,
                            )
                            SeasonalEffect.FIREFLIES -> Unit
                        }
                    }
                }
            },
    )
}

/**
 * Compact vector Cyber-Cat mascot badge wearing the active seasonal accessory (Santa hat,
 * floating heart, sakura flower, summer shades + firefly, maple leaf, or witch hat).
 */
@Composable
private fun SeasonalMiniMascotBadge(
    effect: SeasonalEffect,
    colors: QzyriumColors,
    modifier: Modifier = Modifier,
) {
    Spacer(
        modifier = modifier
            .size(44.dp)
            .drawWithCache {
                val s = size.minDimension / 44f
                val fur = mixColor(colors.card, 0.35f, colors.foreground)
                val edge = colors.border
                val accent = colors.primary
                val ink = colors.background

                val earStroke = Stroke(width = 1.2f * s, join = StrokeJoin.Round)
                val headStroke = Stroke(width = 1.3f * s)
                val leftEar = Path().apply {
                    moveTo(9f * s, 21f * s)
                    lineTo(7f * s, 9f * s)
                    lineTo(18f * s, 15f * s)
                    close()
                }
                val rightEar = Path().apply {
                    moveTo(35f * s, 21f * s)
                    lineTo(37f * s, 9f * s)
                    lineTo(26f * s, 15f * s)
                    close()
                }
                val innerL = Path().apply {
                    moveTo(10.5f * s, 19f * s)
                    lineTo(9.5f * s, 12.2f * s)
                    lineTo(15.5f * s, 15.8f * s)
                    close()
                }
                val innerR = Path().apply {
                    moveTo(33.5f * s, 19f * s)
                    lineTo(34.5f * s, 12.2f * s)
                    lineTo(28.5f * s, 15.8f * s)
                    close()
                }
                val santaCone = if (effect == SeasonalEffect.SNOW) {
                    Path().apply {
                        moveTo(14f * s, 15f * s)
                        cubicTo(17f * s, 5f * s, 27f * s, 3f * s, 32f * s, 8f * s)
                        lineTo(29f * s, 15f * s)
                        close()
                    }
                } else {
                    null
                }
                val witchCone = if (effect == SeasonalEffect.SPOOKY) {
                    Path().apply {
                        moveTo(14.5f * s, 14.5f * s)
                        lineTo(21.5f * s, 2.5f * s)
                        lineTo(29.5f * s, 14.5f * s)
                        close()
                    }
                } else {
                    null
                }
                val scratchPath = Path()

                onDrawBehind {
                    drawPath(leftEar, fur)
                    drawPath(rightEar, fur)
                    drawPath(leftEar, edge, style = earStroke)
                    drawPath(rightEar, edge, style = earStroke)
                    drawPath(innerL, accent.copy(alpha = 0.72f))
                    drawPath(innerR, accent.copy(alpha = 0.72f))

                    drawOval(
                        color = fur,
                        topLeft = Offset(7f * s, 14f * s),
                        size = Size(30f * s, 25f * s),
                    )
                    drawOval(
                        color = edge,
                        topLeft = Offset(7f * s, 14f * s),
                        size = Size(30f * s, 25f * s),
                        style = headStroke,
                    )

                    if (effect == SeasonalEffect.FIREFLIES) {
                        drawRoundRect(
                            color = Color(0xFF0B1F1C),
                            topLeft = Offset(10.5f * s, 22f * s),
                            size = Size(10f * s, 6.5f * s),
                            cornerRadius = androidx.compose.ui.geometry.CornerRadius(2.5f * s, 2.5f * s),
                        )
                        drawRoundRect(
                            color = Color(0xFF0B1F1C),
                            topLeft = Offset(23.5f * s, 22f * s),
                            size = Size(10f * s, 6.5f * s),
                            cornerRadius = androidx.compose.ui.geometry.CornerRadius(2.5f * s, 2.5f * s),
                        )
                        drawLine(colors.warning, Offset(20.5f * s, 24.5f * s), Offset(23.5f * s, 24.5f * s), strokeWidth = 1.4f * s)
                    } else {
                        drawCircle(Color.White, radius = 3.2f * s, center = Offset(16f * s, 25.5f * s))
                        drawCircle(Color.White, radius = 3.2f * s, center = Offset(28f * s, 25.5f * s))
                        drawCircle(accent, radius = 1.9f * s, center = Offset(16.3f * s, 25.5f * s))
                        drawCircle(accent, radius = 1.9f * s, center = Offset(28.3f * s, 25.5f * s))
                        drawCircle(ink, radius = 0.9f * s, center = Offset(16.5f * s, 25.5f * s))
                        drawCircle(ink, radius = 0.9f * s, center = Offset(28.5f * s, 25.5f * s))
                    }
                    drawCircle(accent, radius = 1.2f * s, center = Offset(22f * s, 30.2f * s))

                    when (effect) {
                        SeasonalEffect.SNOW -> {
                            if (santaCone != null) drawPath(santaCone, Color(0xFFDC2626))
                            drawRoundRect(
                                color = Color(0xFFF1F7FF),
                                topLeft = Offset(12.5f * s, 13.2f * s),
                                size = Size(19f * s, 3.6f * s),
                                cornerRadius = androidx.compose.ui.geometry.CornerRadius(2f * s, 2f * s),
                            )
                            drawCircle(Color(0xFFF1F7FF), radius = 2.6f * s, center = Offset(32.5f * s, 8.5f * s))
                        }
                        SeasonalEffect.HEARTS -> {
                            drawCircle(Color(0xFFF472B6).copy(alpha = 0.35f), radius = 2.6f * s, center = Offset(11.5f * s, 30f * s))
                            drawCircle(Color(0xFFF472B6).copy(alpha = 0.35f), radius = 2.6f * s, center = Offset(32.5f * s, 30f * s))
                            drawHeartParticle(23f * s, 8.5f * s, 4.8f * s, 10f, Color(0xFFF472B6), false, scratchPath)
                        }
                        SeasonalEffect.SAKURA -> {
                            for (k in 0 until 5) {
                                val a = (k * 72.0 * PI / 180.0).toFloat()
                                drawCircle(
                                    Color(0xFFF9A8D4),
                                    radius = 2.4f * s,
                                    center = Offset(30.5f * s + cos(a) * 3.1f * s, 13.5f * s + sin(a) * 3.1f * s),
                                )
                            }
                            drawCircle(Color(0xFFFCD34D), radius = 1.8f * s, center = Offset(30.5f * s, 13.5f * s))
                        }
                        SeasonalEffect.FIREFLIES -> {
                            drawCircle(Color(0xFFFBBF24).copy(alpha = 0.28f), radius = 4.5f * s, center = Offset(35f * s, 8f * s))
                            drawCircle(Color(0xFFFEF08A), radius = 2.0f * s, center = Offset(35f * s, 8f * s))
                        }
                        SeasonalEffect.LEAVES -> {
                            drawLeafParticle(22f * s, 10f * s, 6.0f * s, -14f, Color(0xFFF59E0B), true, scratchPath)
                        }
                        SeasonalEffect.SPOOKY -> {
                            if (witchCone != null) drawPath(witchCone, Color(0xFF3B0764))
                            drawRoundRect(
                                color = Color(0xFF2E1065),
                                topLeft = Offset(10.5f * s, 13.5f * s),
                                size = Size(23f * s, 3.2f * s),
                                cornerRadius = androidx.compose.ui.geometry.CornerRadius(1.6f * s, 1.6f * s),
                            )
                            drawLine(Color(0xFFFB923C), Offset(15.5f * s, 13.4f * s), Offset(28.5f * s, 13.4f * s), strokeWidth = 1.9f * s)
                        }
                    }
                }
            },
    )
}

/**
 * Compact dismissible festive mascot greeting card shown during active seasonal holidays.
 * Persists dismissal per season key so it won't reappear until the next season.
 */
@Composable
internal fun SeasonalGreetingBanner(
    themeId: String,
    dismissedKeys: List<String>,
    isRussian: Boolean,
    onDismiss: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = LocalQzyriumColors.current
    val effect = colors.seasonalEffect ?: return
    val spec = remember(themeId) { seasonalThemeById(themeId) } ?: return
    val dismissKey = remember(spec.id) { spec.currentDismissKey() }
    val visible = !dismissedKeys.contains(dismissKey)

    AnimatedVisibility(
        visible = visible,
        enter = fadeIn() + slideInVertically { it / 3 },
        exit = fadeOut(),
        modifier = modifier,
    ) {
        val (title, body) = remember(spec.id, isRussian) { spec.localizedGreeting(isRussian) }
        val borderCol = mixColor(colors.primary, 0.34f, colors.border)
        Surface(
            modifier = Modifier.widthIn(max = 310.dp),
            shape = RoundedCornerShape(14.dp),
            color = colors.popover.copy(alpha = 0.96f),
            border = BorderStroke(1.dp, borderCol),
            shadowElevation = 6.dp,
        ) {
            Row(
                modifier = Modifier.padding(start = 10.dp, end = 8.dp, top = 8.dp, bottom = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                SeasonalMiniMascotBadge(effect = effect, colors = colors)
                Column(
                    modifier = Modifier.weight(1f),
                    verticalArrangement = Arrangement.spacedBy(2.dp),
                ) {
                    Text(
                        text = title,
                        fontSize = 13.sp,
                        lineHeight = 16.sp,
                        fontWeight = FontWeight.SemiBold,
                        color = colors.foreground,
                    )
                    Text(
                        text = body,
                        fontSize = 11.5.sp,
                        lineHeight = 15.sp,
                        color = colors.mutedForeground,
                    )
                }
                Box(
                    modifier = Modifier
                        .align(Alignment.Top)
                        .size(24.dp)
                        .clip(CircleShape)
                        .clickable { onDismiss(dismissKey) },
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(
                        imageVector = Icons.Rounded.Close,
                        contentDescription = null,
                        tint = colors.mutedForeground,
                        modifier = Modifier.size(14.dp),
                    )
                }
            }
        }
    }
}
