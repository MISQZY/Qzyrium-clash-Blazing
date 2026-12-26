package com.qzyrium.vpn.ui.components

import android.graphics.Paint
import android.graphics.Typeface
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipPath
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.QzyriumColors
import com.qzyrium.vpn.ui.theme.SeasonalEffect

/**
 * Exact 8 poses of the original Cyber-Glitch Cat Mascot
 * (`crates/qzyrium-gpui/src/components/tour/mascot.rs` / `TourMascot.tsx`).
 */
enum class MascotPose {
    SMIRK,
    NAVIGATE,
    FILE,
    COOL,
    GUARD,
    POWER,
    CONFUSED,
    PEACE,
}

private val STROKE_1_0 = Stroke(width = 1f)
private val STROKE_1_1 = Stroke(width = 1.1f)
private val STROKE_1_2 = Stroke(width = 1.2f)
private val STROKE_1_3 = Stroke(width = 1.3f)
private val STROKE_1_5 = Stroke(width = 1.5f)
private val STROKE_1_6 = Stroke(width = 1.6f)
private val STROKE_1_7 = Stroke(width = 1.7f)
private val STROKE_1_8 = Stroke(width = 1.8f)
private val STROKE_2_0 = Stroke(width = 2f)
private val STROKE_2_1 = Stroke(width = 2.1f)
private val STROKE_2_2 = Stroke(width = 2.2f)
private val STROKE_2_3 = Stroke(width = 2.3f)
private val STROKE_2_4 = Stroke(width = 2.4f)
private val STROKE_2_5 = Stroke(width = 2.5f)
private val STROKE_2_7 = Stroke(width = 2.7f)
private val STROKE_3_0 = Stroke(width = 3f)
private val STROKE_ROUND_1_1_CAP = Stroke(width = 1.1f, cap = StrokeCap.Round)
private val STROKE_ROUND_1_3_CAP = Stroke(width = 1.3f, cap = StrokeCap.Round)
private val STROKE_ROUND_1_35_JOIN = Stroke(width = 1.35f, join = StrokeJoin.Round)
private val STROKE_ROUND_1_5_JOIN = Stroke(width = 1.5f, join = StrokeJoin.Round)
private val STROKE_MITER_2_7 = Stroke(width = 2.7f, join = StrokeJoin.Miter)
private val STROKE_1_35 = Stroke(width = 1.35f)

private fun parseSvgPath(d: String): Path = PathParser().parsePathString(d).toPath()

/**
 * Pre-parsed immutable vector paths for the 200x220 Cyber-Glitch Cat Mascot.
 * Parsed once lazily so rendering allocates zero Paths per frame.
 */
private object MascotPaths {
    val head = parseSvgPath(
        "M31 88 21 80 32 75 25 19 67 43 79 35 78 42 100 35 111 40 126 33 124 43 180 23 169 75 182 81 172 89 186 94 169 101 178 108 161 114 165 125 144 127 Q99 150 55 129 L37 131 41 118 24 116 32 105 17 101Z",
    )
    val body = parseSvgPath(
        "M65 128 58 144 65 145 53 162 60 161 48 187 58 184 52 205 Q97 219 152 205 L146 190 155 192 146 167 151 170 140 145 145 146 133 127Z",
    )
    val tailNormal = parseSvgPath(
        "M148 198Q194 201 187 161L179 149 183 143 168 152 174 168Q184 190 150 183Z",
    )
    val tailTired = parseSvgPath(
        "M146 201Q187 214 185 184L179 176 173 183Q182 206 151 190Z",
    )
    val tailGlitch = parseSvgPath("m177 161 9 3m-10 2 11 3")

    val bodyPawsPatch = parseSvgPath("m61 140 20 7-12 11 28-8-11 17 21-12 25 14-5-17 23 8")
    val bodyCurStripes = parseSvgPath("M50 183h27v3H47m94-20h17v4h-24M57 202h23v2H55")
    val bodyGlitchLines = parseSvgPath("M63 150h9m40 44h24m-60 6h12")

    val defaultPawL = parseSvgPath("M62 176Q54 180 53 201L50 207Q64 217 85 210L86 190 78 177 74 182 70 174Z")
    val defaultPawR = parseSvgPath("M124 184 131 175 136 180 140 176Q152 184 150 202L154 207Q140 217 119 210Z")
    val defaultPawClaws = parseSvgPath("m62 201-1 8m9-7v9m62-10-1 8m9-7 1 9")

    val ears = parseSvgPath("m32 29 30 22-25 16zm139 4-34 20 27 15z")
    val earInner = parseSvgPath("m33 31 5 31 12-9m118-18-5 29-11-9")

    val headCurStripes = parseSvgPath(
        "M20 56h24v4H20m-2 28h29v3H18m136-39h31v4h-27m-4 52h30v3h-30M30 113h27v4H28M91 39h16v3H91",
    )
    val headGlitchLines = parseSvgPath("M27 62h18m-20 2h8m124-5h19m-23 38h29m-29 3h13M29 118h20")
    val headWhiteHighlights = parseSvgPath("m41 42 7 5-6 4 12 5-14 4m124-10-10 5 10 4-13 3")

    // Eye shapes by pose group
    val eyeLConfused = parseSvgPath("M48 90 Q67 80 86 92 Q87 119 65 116 48 113 48 90Z")
    val eyeRConfused = parseSvgPath("M113 96 153 86 Q150 111 132 112 119 111 113 96Z")
    val eyeLGuard = parseSvgPath("M47 87 87 99 Q80 119 62 109 51 104 47 87Z")
    val eyeRGuard = parseSvgPath("M112 99 153 87 Q149 111 132 111 119 110 112 99Z")
    val eyeLPeace = parseSvgPath("M47 96 87 99 Q81 118 62 112 51 109 47 96Z")
    val eyeRPeace = parseSvgPath("M112 100 153 94 Q148 115 130 113 119 111 112 100Z")
    val eyeLDefault = parseSvgPath("M47 86 87 96 Q79 118 61 109 49 103 47 86Z")
    val eyeRDefault = parseSvgPath("M112 96 153 84 Q150 110 131 110 118 108 112 96Z")

    val browsGuard = parseSvgPath("m46 81 42 13m23 0 43-13")
    val browsConfused = parseSvgPath("m48 81 37-2m28 10 41-12")
    val browsDefault = parseSvgPath("m46 82 41 10m25 0 42-12")

    val nose = parseSvgPath("m96 115 7 2-4 4z")
    val mouthConfused = parseSvgPath("M96 130q6-4 11 0")
    val mouthPeace = parseSvgPath("M94 129h13")
    val mouthDefault = parseSvgPath("M94 128q9 5 17-4l-2 8")
    val fang = parseSvgPath("m105 128 5-2-2 6z")
    val whiskers = parseSvgPath("M48 112 16 106m30 11-33 6m143-10 31-8m-30 13 30 9")
    val glitchCurls = parseSvgPath("M43 71q-9 2-8 8m1-3q-8 4-4 10")

    // Cool sunglasses
    val shadesFrames = parseSvgPath("m42 84 49 8-4 23-35-8zm66 8 50-10-9 26-35 7z")
    val shadesBridge = parseSvgPath("m89 95 20-1m-65-8-8-2m121 0 9-4")
    val shadesGlint = parseSvgPath("m54 92 15 3m-11 1 16 3m48-4 15-3m-11 7 15-3")

    // Collar + name tag
    val visor = parseSvgPath("m57 131 88-3-7 12-74 6z")
    val collarStuds = parseSvgPath("m68 132 9-1 1 11-9 1zm61-3 8-1-1 11-9 1z")
    val collarTag = parseSvgPath("m80 140 44-2 2 15-45 2z")

    // Pose props
    val navTablet = parseSvgPath("m49 171 104-2 7 7-2 32-111 2-5-7 1-26z")
    val navTabletLines = parseSvgPath("m49 178 103-2m-98 27 96-2")
    val navPawL = parseSvgPath("M61 166Q55 156 65 155Q77 153 83 164L85 175Q72 183 58 176Z")
    val navPawR = parseSvgPath("M123 164Q128 153 140 154Q151 155 145 167L148 175Q134 183 120 175Z")
    val navClaws = parseSvgPath("m66 169-1 7m9-8v8m56-7v7m9-7 1 6")
    val navArrow = parseSvgPath("M84 192h31m-11-9 11 9-11 10")
    val navGlitch = parseSvgPath("M48 188h6m93 11h10")

    val fileDoc = parseSvgPath("M76 155h44l13 14v34H76Z")
    val fileLines = parseSvgPath("M119 156v14h13m-46 9 6 4-6 4m14 0h13m-27 8h29")
    val filePaws = parseSvgPath("M70 174q-9-4-12 5t12 12l11-4-1-11zm67-1q11-1 12 8t-17 10l-8-4 2-11z")

    val guardShieldOuter = parseSvgPath("m87 158 26-7 26 7-3 24q-7 14-23 22-20-9-26-22z")
    val guardShieldInner = parseSvgPath("m94 164 19-5 18 5-2 16q-4 10-16 16-13-7-17-16z")
    val guardCheck = parseSvgPath("m102 175 8 8 15-16")
    val guardPaws = parseSvgPath("M82 175q-15-6-17 6t23 11m52-17q13-6 15 6t-20 11")

    val powerSymbol = parseSvgPath("M103 167a14 14 0 1 0 18 0m-9-9v18")
    val powerPaw = parseSvgPath("M64 179q4-12 20-6l18 10-4 10-22-1Z")
    val powerBolt = parseSvgPath("m148 152 8-9-1 11 8-2-10 13 1-12z")

    val confusedPaws = parseSvgPath("M64 172q-13-10-22-7l-8 6 7 8 21 4m77-11q13-10 22-7l8 6-7 8-21 4")
    val confusedQuestion = parseSvgPath("M167 39q-2-12 8-12 10 0 8 8-1 5-8 7v6m0 7v3")

    val peacePaw = parseSvgPath(
        "M137 182q10-5 12-22l-3-16q1-6 5-2l7 13 6-21q3-6 6-1l-1 23 8-5 6 6-8 13-8 4q-3 17-20 21Z",
    )
    val peaceAccent = parseSvgPath("m157 163 14 6m-8-21 5 1")

    // Default floating crown
    val crown = parseSvgPath("m79 25-2-17 12 10 9-16 8 15 15-9-6 18-20 3z")

    // Seasonal accessories
    val santaHatBody = parseSvgPath("M72 37 C79 14, 106 5, 126 16 C119 20, 118 28, 120 36 Z")
    val santaHatShade = parseSvgPath("M98 12 C110 11, 119 14, 125 17 C118 21, 118 28, 120 36 L109 35 C109 24, 105 16, 98 12 Z")
    val santaHatBrim = parseSvgPath("M68 38 Q97 30 125 37 Q127 43 121 44 Q97 38 72 44 Q66 43 68 38 Z")

    val heartAccessory = parseSvgPath("M0 10 C-9 4 -12 -3 -7 -8 C-3 -11 0 -7 0 -5 C0 -7 3 -11 7 -8 C12 -3 9 4 0 10 Z")
    val heartGlint = parseSvgPath("M-4 -4 C-5 -6 -3 -7 -1.5 -5.5")

    val sakuraPetal1 = parseSvgPath("M0 -3 C-3 -10 -7 -12 -3 -15 C-1 -16 0 -13 0 -12 C0 -13 1 -16 3 -15 C7 -12 3 -10 0 -3 Z")
    val sakuraPetal2 = parseSvgPath("M2.5 -1 C9 -4 12 -7 14 -3 C15 -1 12 0 11 0 C12 0 15 2 14 4 C11 7 8 3 2.5 -1 Z")
    val sakuraPetal3 = parseSvgPath("M1.5 2 C6 8 8 12 4 14 C2 15 1 12 0.5 11 C0.5 12 -1 15 -3 14 C-7 11 -3 7 1.5 2 Z")
    val sakuraPetal4 = parseSvgPath("M-2 1 C-8 4 -12 7 -14 3 C-15 1 -12 0 -11 0 C-12 0 -15 -2 -14 -4 C-11 -7 -8 -3 -2 1 Z")

    val summerShadesFrames = parseSvgPath("m43 85 48 8-4 21-34-7zm65 8 49-9-8 24-35 6z")
    val summerShadesBridge = parseSvgPath("m89 95 20-1m-65-8-8-2m121 0 9-4")
    val summerShadesGlint = parseSvgPath("m55 92 12 2.5m48-3.5 12-2.5")

    val autumnLeaf = parseSvgPath(
        "M0 -14 L3.5 -6 L11 -9 L8 -1 L15 2 L8 6 L10 11 L2 9 L0 15 L-2 9 L-10 11 L-8 6 L-15 2 L-8 -1 L-11 -9 L-3.5 -6 Z",
    )
    val autumnLeafVeins = parseSvgPath("M0 -8 V9 M0 1 L6 -3 M0 2 L-6 -2")

    val witchHatBrim = parseSvgPath("M62 39 Q97 31 132 39 Q135 44 127 45 Q97 38 67 45 Q59 44 62 39 Z")
    val witchHatCone = parseSvgPath("M74 37 L92 6 Q98 1 116 12 Q107 14 108 21 L120 37 Z")
    val witchHatBand = parseSvgPath("M76 34 Q97 29 118 34 L119 38 Q97 33 75 38 Z")

    // Outer floating glitch accents
    val outerCurBars = parseSvgPath(
        "M15 69h13v3H15m-7 24h16v2H8m161-40h18v3h-18m-11 62h24v2h-24M23 193h19v2H23m124 11h26v2h-26",
    )
    val outerCurPixels = parseSvgPath("M20 74h4v4h-4m159 20h5v5h-5M31 182h5v5h-5")
    val outerGlitchLines = parseSvgPath("M12 71h10m153-11h17m-15 68h12M22 198h16m104 14h27")
}

private fun DrawScope.drawCyberNoiseOverlay(
    cur: Color,
    glitch: Color,
    noisePaint: Paint,
    minX: Float,
    minY: Float,
    maxX: Float,
    maxY: Float,
) {
    val curLine = cur.copy(alpha = 0.22f)
    val glitchRect = glitch.copy(alpha = 0.22f)
    noisePaint.color = cur.copy(alpha = 0.18f).toArgb()
    var y = (minY / 37f).toInt() * 37f
    while (y < maxY) {
        var x = (minX / 43f).toInt() * 43f
        while (x < maxX) {
            drawLine(curLine, Offset(x, y + 4f), Offset(x + 18f, y + 4f), strokeWidth = 0.6f)
            drawLine(curLine, Offset(x + 27f, y + 6f), Offset(x + 39f, y + 6f), strokeWidth = 0.6f)
            drawLine(curLine, Offset(x + 8f, y + 19f), Offset(x + 35f, y + 19f), strokeWidth = 0.6f)
            drawLine(curLine, Offset(x + 29f, y + 22f), Offset(x + 43f, y + 22f), strokeWidth = 0.6f)
            drawLine(curLine, Offset(x, y + 33f), Offset(x + 11f, y + 33f), strokeWidth = 0.6f)
            drawRect(glitchRect, Offset(x + 4f, y + 6f), Size(7f, 2f))
            drawRect(glitchRect, Offset(x + 26f, y + 26f), Size(10f, 2f))
            drawIntoCanvas { canvas ->
                canvas.nativeCanvas.drawText("0101", x + 8f, y + 15f, noisePaint)
            }
            x += 43f
        }
        y += 37f
    }
}

private fun DrawScope.drawEyeScanlines(ink: Color, left: Float, top: Float, right: Float, bottom: Float) {
    val scanCol = ink.copy(alpha = 0.13f)
    var y = top
    while (y <= bottom) {
        drawLine(scanCol, Offset(left, y), Offset(right, y), strokeWidth = 0.5f)
        y += 3f
    }
}

private fun DrawScope.drawSeasonalAccessory(
    effect: SeasonalEffect?,
    pose: MascotPose,
    edge: Color,
) {
    when (effect) {
        SeasonalEffect.SNOW -> {
            drawPath(MascotPaths.santaHatBody, Color(0xFFDC2626))
            drawPath(MascotPaths.santaHatBody, edge, style = STROKE_ROUND_1_5_JOIN)
            drawPath(MascotPaths.santaHatShade, Color(0xFF991B1B).copy(alpha = 0.42f))
            drawPath(MascotPaths.santaHatBrim, Color(0xFFF1F7FF))
            drawPath(MascotPaths.santaHatBrim, edge, style = STROKE_ROUND_1_35_JOIN)
            drawCircle(Color(0xFFF1F7FF), radius = 5.4f, center = Offset(127f, 18f))
            drawCircle(edge, radius = 5.4f, center = Offset(127f, 18f), style = STROKE_1_35)
            drawCircle(Color.White.copy(alpha = 0.9f), radius = 1.7f, center = Offset(125.5f, 16.5f))
        }
        SeasonalEffect.HEARTS -> {
            drawOval(
                color = Color(0xFFF472B6).copy(alpha = 0.30f),
                topLeft = Offset(47f - 8.5f, 117f - 4.2f),
                size = Size(17f, 8.4f),
            )
            drawOval(
                color = Color(0xFFF472B6).copy(alpha = 0.30f),
                topLeft = Offset(151f - 8.5f, 116f - 4.2f),
                size = Size(17f, 8.4f),
            )
            translate(106f, 16f) {
                rotate(12f, pivot = Offset.Zero) {
                    drawPath(MascotPaths.heartAccessory, Color(0xFFF472B6))
                    drawPath(MascotPaths.heartAccessory, edge, style = STROKE_ROUND_1_35_JOIN)
                    drawPath(
                        MascotPaths.heartGlint,
                        Color.White.copy(alpha = 0.8f),
                        style = STROKE_ROUND_1_3_CAP,
                    )
                }
            }
        }
        SeasonalEffect.SAKURA -> {
            translate(131f, 35f) {
                rotate(14f, pivot = Offset.Zero) {
                    drawPath(MascotPaths.sakuraPetal1, Color(0xFFF9A8D4))
                    drawPath(MascotPaths.sakuraPetal1, edge, style = STROKE_1_1)
                    drawPath(MascotPaths.sakuraPetal2, Color(0xFFFBCFE8))
                    drawPath(MascotPaths.sakuraPetal2, edge, style = STROKE_1_1)
                    drawPath(MascotPaths.sakuraPetal3, Color(0xFFF9A8D4))
                    drawPath(MascotPaths.sakuraPetal3, edge, style = STROKE_1_1)
                    drawPath(MascotPaths.sakuraPetal4, Color(0xFFFBCFE8))
                    drawPath(MascotPaths.sakuraPetal4, edge, style = STROKE_1_1)
                    drawCircle(Color(0xFFFCD34D), radius = 3.2f, center = Offset.Zero)
                    drawCircle(edge, radius = 3.2f, center = Offset.Zero, style = STROKE_1_0)
                }
            }
        }
        SeasonalEffect.FIREFLIES -> {
            if (pose != MascotPose.COOL) {
                drawPath(MascotPaths.summerShadesFrames, Color(0xFF0B1F1C).copy(alpha = 0.88f))
                drawPath(MascotPaths.summerShadesFrames, Color(0xFFFBBF24), style = STROKE_1_8)
                drawPath(MascotPaths.summerShadesBridge, Color(0xFFFBBF24), style = STROKE_2_4)
                drawPath(MascotPaths.summerShadesGlint, Color(0xFF2DD4BF).copy(alpha = 0.75f), style = STROKE_2_2)
            }
            drawCircle(Color(0xFFFBBF24).copy(alpha = 0.22f), radius = 7.5f, center = Offset(144f, 22f))
            drawCircle(Color(0xFFFEF08A), radius = 3.2f, center = Offset(144f, 22f))
            drawCircle(Color(0xFFFBBF24), radius = 3.2f, center = Offset(144f, 22f), style = STROKE_1_0)
        }
        SeasonalEffect.LEAVES -> {
            translate(97f, 26f) {
                rotate(-14f, pivot = Offset.Zero) {
                    drawPath(MascotPaths.autumnLeaf, Color(0xFFF59E0B))
                    drawPath(MascotPaths.autumnLeaf, edge, style = STROKE_ROUND_1_35_JOIN)
                    drawPath(
                        MascotPaths.autumnLeafVeins,
                        Color(0xFF92400E).copy(alpha = 0.7f),
                        style = STROKE_ROUND_1_1_CAP,
                    )
                }
            }
        }
        SeasonalEffect.SPOOKY -> {
            drawPath(MascotPaths.witchHatBrim, Color(0xFF2E1065))
            drawPath(MascotPaths.witchHatBrim, edge, style = STROKE_ROUND_1_5_JOIN)
            drawPath(MascotPaths.witchHatCone, Color(0xFF3B0764))
            drawPath(MascotPaths.witchHatCone, edge, style = STROKE_ROUND_1_5_JOIN)
            drawPath(MascotPaths.witchHatBand, Color(0xFFFB923C))
            drawPath(MascotPaths.witchHatBand, edge, style = STROKE_1_1)
            drawRoundRect(
                color = Color(0xFFFBBF24),
                topLeft = Offset(92.5f, 30.5f),
                size = Size(9f, 6.5f),
                cornerRadius = CornerRadius(1.2f, 1.2f),
                style = STROKE_1_6,
            )
        }
        null -> Unit
    }
}

private fun DrawScope.drawPoseProp(
    pose: MascotPose,
    cur: Color,
    paws: Color,
    tag: Color,
    edge: Color,
    glitch: Color,
) {
    when (pose) {
        MascotPose.NAVIGATE -> {
            drawPath(MascotPaths.navTablet, tag)
            drawPath(MascotPaths.navTablet, cur, style = STROKE_1_8)
            drawPath(MascotPaths.navTabletLines, edge.copy(alpha = 0.55f), style = STROKE_1_0)
            drawPath(MascotPaths.navPawL, paws)
            drawPath(MascotPaths.navPawL, edge, style = STROKE_1_6)
            drawPath(MascotPaths.navPawR, paws)
            drawPath(MascotPaths.navPawR, edge, style = STROKE_1_6)
            drawPath(MascotPaths.navClaws, edge, style = STROKE_1_2)
            drawPath(MascotPaths.navArrow, cur, style = STROKE_MITER_2_7)
            drawPath(MascotPaths.navGlitch, glitch, style = STROKE_2_0)
        }
        MascotPose.FILE -> {
            rotate(-9f, pivot = Offset(105f, 179f)) {
                drawPath(MascotPaths.fileDoc, tag)
                drawPath(MascotPaths.fileDoc, cur, style = STROKE_1_8)
                drawPath(MascotPaths.fileLines, cur, style = STROKE_2_0)
                drawPath(MascotPaths.filePaws, paws)
                drawPath(MascotPaths.filePaws, edge, style = STROKE_1_6)
            }
        }
        MascotPose.GUARD -> {
            drawPath(MascotPaths.guardShieldOuter, tag)
            drawPath(MascotPaths.guardShieldOuter, cur, style = STROKE_2_0)
            drawPath(MascotPaths.guardShieldInner, cur.copy(alpha = 0.15f))
            drawPath(MascotPaths.guardCheck, cur, style = STROKE_3_0)
            drawPath(MascotPaths.guardPaws, paws)
            drawPath(MascotPaths.guardPaws, edge, style = STROKE_1_6)
        }
        MascotPose.POWER -> {
            drawCircle(tag, radius = 23f, center = Offset(112f, 178f))
            drawCircle(cur, radius = 23f, center = Offset(112f, 178f), style = STROKE_1_8)
            drawPath(MascotPaths.powerSymbol, cur, style = STROKE_3_0)
            drawPath(MascotPaths.powerPaw, paws)
            drawPath(MascotPaths.powerPaw, edge, style = STROKE_1_7)
            drawPath(MascotPaths.powerBolt, glitch)
        }
        MascotPose.CONFUSED -> {
            drawPath(MascotPaths.confusedPaws, paws)
            drawPath(MascotPaths.confusedPaws, edge, style = STROKE_1_7)
            drawPath(MascotPaths.confusedQuestion, cur, style = STROKE_2_7)
        }
        MascotPose.PEACE -> {
            drawPath(MascotPaths.peacePaw, paws)
            drawPath(MascotPaths.peacePaw, edge, style = STROKE_1_7)
            drawPath(MascotPaths.peaceAccent, cur, style = STROKE_1_5)
        }
        MascotPose.SMIRK, MascotPose.COOL -> Unit
    }
}

/**
 * Renders the original vector Cyber-Glitch Cat Tour Mascot (`Цифрик` / `Digi`) with theme-adaptive
 * colors, 8 poses, seasonal accessories, and collar name tag.
 */
@Composable
fun TourMascot(
    pose: MascotPose,
    mascotName: String,
    height: Dp = 120.dp,
    modifier: Modifier = Modifier,
    colors: QzyriumColors = LocalQzyriumColors.current,
    seasonalEffect: SeasonalEffect? = colors.seasonalEffect,
) {
    val width = height * (200f / 220f)
    val labelPaint = remember {
        Paint(Paint.ANTI_ALIAS_FLAG).apply {
            textAlign = Paint.Align.CENTER
            textSize = 8f
            typeface = Typeface.create(Typeface.SANS_SERIF, Typeface.BOLD)
        }
    }
    val noisePaint = remember {
        Paint(Paint.ANTI_ALIAS_FLAG).apply {
            textSize = 5f
            typeface = Typeface.MONOSPACE
        }
    }

    val furBrush = remember(colors.mascotFurTop, colors.mascotFurBottom) {
        Brush.linearGradient(
            colors = listOf(colors.mascotFurTop, colors.mascotFurBottom),
            start = Offset(0f, 0f),
            end = Offset(160f, 220f),
        )
    }
    val earBrush = remember(colors.mascotGlitch, colors.primary, colors.mascotFurBottom) {
        Brush.linearGradient(
            0f to colors.mascotGlitch,
            0.55f to colors.primary,
            1f to colors.mascotFurBottom,
            start = Offset(32f, 29f),
            end = Offset(171f, 68f),
        )
    }

    Canvas(modifier = modifier.size(width = width, height = height)) {
        val uniformScale = minOf(size.width / 200f, size.height / 220f)
        val dx = (size.width - 200f * uniformScale) * 0.5f
        val dy = (size.height - 220f * uniformScale) * 0.5f

        val cur = colors.primary
        val paws = colors.mascotPaws
        val tag = colors.mascotTag
        val ink = colors.mascotInk
        val edge = colors.mascotEdge
        val visor = colors.mascotVisor
        val eyeWhite = colors.mascotEyeWhite
        val glitch = colors.mascotGlitch

        val tired = pose == MascotPose.PEACE
        val tilt = when (pose) {
            MascotPose.CONFUSED -> 9f
            MascotPose.SMIRK -> -6f
            MascotPose.NAVIGATE -> -4f
            MascotPose.PEACE -> 5f
            else -> 0f
        }
        val (eyeL, eyeR) = when (pose) {
            MascotPose.CONFUSED -> MascotPaths.eyeLConfused to MascotPaths.eyeRConfused
            MascotPose.GUARD, MascotPose.POWER -> MascotPaths.eyeLGuard to MascotPaths.eyeRGuard
            MascotPose.PEACE, MascotPose.NAVIGATE -> MascotPaths.eyeLPeace to MascotPaths.eyeRPeace
            else -> MascotPaths.eyeLDefault to MascotPaths.eyeRDefault
        }
        val brows = when (pose) {
            MascotPose.GUARD -> MascotPaths.browsGuard
            MascotPose.CONFUSED -> MascotPaths.browsConfused
            else -> MascotPaths.browsDefault
        }
        val mouth = when (pose) {
            MascotPose.CONFUSED -> MascotPaths.mouthConfused
            MascotPose.PEACE -> MascotPaths.mouthPeace
            else -> MascotPaths.mouthDefault
        }

        translate(left = dx, top = dy) {
            scale(scaleX = uniformScale, scaleY = uniformScale, pivot = Offset.Zero) {
                // Ground shadow
                drawOval(
                    color = cur.copy(alpha = 0.12f),
                    topLeft = Offset(103f - 79f, 213f - 5f),
                    size = Size(158f, 10f),
                )

                // Tail + glitch lines
                val tailPath = if (tired) MascotPaths.tailTired else MascotPaths.tailNormal
                drawPath(tailPath, brush = furBrush)
                drawPath(tailPath, color = edge, style = STROKE_2_0)
                drawPath(MascotPaths.tailGlitch, color = glitch, style = STROKE_2_0)

                // Body group (slightly tilted when tired/Peace)
                rotate(degrees = if (tired) 4f else 0f, pivot = Offset(100f, 180f)) {
                    drawPath(MascotPaths.body, brush = furBrush)
                    drawPath(MascotPaths.body, color = edge, style = STROKE_2_0)
                    clipPath(MascotPaths.body) {
                        drawCyberNoiseOverlay(cur, glitch, noisePaint, 44f, 124f, 160f, 220f)
                        drawPath(MascotPaths.bodyPawsPatch, color = paws.copy(alpha = 0.7f))
                        drawPath(MascotPaths.bodyCurStripes, color = cur.copy(alpha = 0.7f))
                        drawPath(MascotPaths.bodyGlitchLines, color = glitch, style = STROKE_2_0)
                    }
                    if (pose != MascotPose.NAVIGATE) {
                        drawPath(MascotPaths.defaultPawL, color = paws)
                        drawPath(MascotPaths.defaultPawL, color = edge, style = STROKE_1_6)
                        drawPath(MascotPaths.defaultPawR, color = paws)
                        drawPath(MascotPaths.defaultPawR, color = edge, style = STROKE_1_6)
                        drawPath(MascotPaths.defaultPawClaws, color = edge.copy(alpha = 0.65f), style = STROKE_1_3)
                    }
                }

                // Head group
                val headOffsetY = if (pose == MascotPose.NAVIGATE) 7f else 0f
                translate(left = 0f, top = headOffsetY) {
                    rotate(degrees = tilt, pivot = Offset(100f, 98f)) {
                        // Chromatic glitch outlines
                        translate(-1.8f, 1f) {
                            drawPath(MascotPaths.head, color = glitch.copy(alpha = 0.75f), style = STROKE_2_3)
                        }
                        translate(1.6f, -0.6f) {
                            drawPath(MascotPaths.head, color = cur.copy(alpha = 0.8f), style = STROKE_2_2)
                        }

                        // Head fill + rim
                        drawPath(MascotPaths.head, brush = furBrush)
                        drawPath(MascotPaths.head, color = edge, style = STROKE_1_6)

                        // Ears
                        drawPath(MascotPaths.ears, brush = earBrush)
                        drawPath(MascotPaths.earInner, color = eyeWhite.copy(alpha = 0.7f), style = STROKE_1_3)

                        // Clipped head cyber texture & stripes
                        clipPath(MascotPaths.head) {
                            drawCyberNoiseOverlay(cur, glitch, noisePaint, 16f, 18f, 188f, 152f)
                            drawPath(MascotPaths.headCurStripes, color = cur.copy(alpha = 0.8f))
                            drawPath(MascotPaths.headGlitchLines, color = glitch, style = STROKE_2_1)
                            drawPath(MascotPaths.headWhiteHighlights, color = eyeWhite.copy(alpha = 0.6f))
                        }

                        // Left eye
                        drawPath(eyeL, color = eyeWhite)
                        drawPath(eyeL, color = ink, style = STROKE_2_0)
                        clipPath(eyeL) {
                            drawOval(color = cur, topLeft = Offset(72f - 8f, 98f - 14f), size = Size(16f, 28f))
                            drawOval(color = ink, topLeft = Offset(73f - 2.8f, 98f - 11f), size = Size(5.6f, 22f))
                            drawLine(Color.White, Offset(67f, 94f), Offset(67f, 98f), strokeWidth = 2f)
                            drawEyeScanlines(ink, 45f, 80f, 90f, 122f)
                        }

                        // Right eye
                        drawPath(eyeR, color = eyeWhite)
                        drawPath(eyeR, color = ink, style = STROKE_2_0)
                        clipPath(eyeR) {
                            drawOval(color = cur, topLeft = Offset(132f - 8f, 98f - 14f), size = Size(16f, 28f))
                            drawOval(color = ink, topLeft = Offset(133f - 2.8f, 98f - 11f), size = Size(5.6f, 22f))
                            drawLine(Color.White, Offset(127f, 94f), Offset(127f, 98f), strokeWidth = 2f)
                            drawEyeScanlines(ink, 110f, 80f, 156f, 122f)
                        }

                        // Brows, nose, mouth, fang, whiskers, glitch curls
                        drawPath(brows, color = edge, style = STROKE_2_5)
                        drawPath(MascotPaths.nose, color = cur)
                        drawPath(mouth, color = edge, style = STROKE_1_8)
                        if (!tired && pose != MascotPose.CONFUSED) {
                            drawPath(MascotPaths.fang, color = eyeWhite)
                        }
                        drawPath(MascotPaths.whiskers, color = edge, style = STROKE_1_3)
                        drawPath(MascotPaths.glitchCurls, color = glitch, style = STROKE_2_0)

                        // Cool sunglasses
                        if (pose == MascotPose.COOL) {
                            drawPath(MascotPaths.shadesFrames, color = ink)
                            drawPath(MascotPaths.shadesFrames, color = cur, style = STROKE_2_0)
                            drawPath(MascotPaths.shadesBridge, color = cur, style = STROKE_3_0)
                            drawPath(MascotPaths.shadesGlint, color = eyeWhite, style = STROKE_3_0)
                        }

                        // Cyber collar + studs + localized name tag
                        drawPath(MascotPaths.visor, color = visor)
                        drawPath(MascotPaths.visor, color = edge, style = STROKE_1_5)
                        drawPath(MascotPaths.collarStuds, color = paws)
                        drawPath(MascotPaths.collarStuds, color = edge, style = STROKE_1_0)
                        drawPath(MascotPaths.collarTag, color = tag)
                        drawPath(MascotPaths.collarTag, color = cur, style = STROKE_1_3)

                        rotate(-3f, pivot = Offset(103f, 150f)) {
                            labelPaint.color = cur.toArgb()
                            drawIntoCanvas { canvas ->
                                canvas.nativeCanvas.drawText(mascotName, 103f, 150f, labelPaint)
                            }
                        }

                        // Seasonal accessory (hat / hearts / sakura / summer shades / maple leaf / witch hat)
                        drawSeasonalAccessory(effect = seasonalEffect, pose = pose, edge = edge)
                    }
                }

                // Pose prop
                drawPoseProp(pose = pose, cur = cur, paws = paws, tag = tag, edge = edge, glitch = glitch)

                // Floating vector crown when no seasonal accessory is active
                if (seasonalEffect == null && (pose == MascotPose.SMIRK || pose == MascotPose.COOL || pose == MascotPose.PEACE)) {
                    rotate(-9f, pivot = Offset(99f, 16f)) {
                        drawPath(MascotPaths.crown, color = cur, style = STROKE_1_8)
                    }
                }

                // Surrounding floating glitch bars & pixel accents
                drawPath(MascotPaths.outerCurBars, color = cur)
                drawPath(MascotPaths.outerCurPixels, color = cur.copy(alpha = 0.7f))
                drawPath(MascotPaths.outerGlitchLines, color = glitch.copy(alpha = 0.8f), style = STROKE_2_0)
            }
        }
    }
}
