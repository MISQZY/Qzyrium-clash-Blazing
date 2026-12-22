package com.qzyrium.vpn

import com.qzyrium.vpn.ui.components.dynamicSpeedCeiling
import com.qzyrium.vpn.ui.components.formatAxisSpeed
import com.qzyrium.vpn.ui.components.seriesPoints
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class TrafficChartTest {
    @Test
    fun dynamicSpeedCeilingHandlesIdleAndCleanHeadroomSteps() {
        assertEquals(0L, dynamicSpeedCeiling(0L))
        assertEquals(0L, dynamicSpeedCeiling(-5L))

        val bCeiling = dynamicSpeedCeiling(5L)
        assertTrue(bCeiling >= 6L)

        val kb100 = 100L * 1024L
        val kbCeiling = dynamicSpeedCeiling(kb100)
        assertTrue(kbCeiling >= kb100)
        assertTrue(kbCeiling <= 130L * 1024L)

        val mb10 = 10L * 1024L * 1024L
        val mbCeiling = dynamicSpeedCeiling(mb10)
        assertTrue(mbCeiling >= mb10)
        assertTrue(mbCeiling <= 12L * 1024L * 1024L)

        val gb2 = 2L * 1024L * 1024L * 1024L
        val gbCeiling = dynamicSpeedCeiling(gb2)
        assertTrue(gbCeiling >= gb2)
        assertTrue(gbCeiling <= 3L * 1024L * 1024L * 1024L)
    }

    @Test
    fun formatAxisSpeedFormatsEnAndRuLocales() {
        assertEquals("0", formatAxisSpeed(0L, isRu = false))
        assertEquals("0", formatAxisSpeed(0L, isRu = true))

        assertEquals("512 B/s", formatAxisSpeed(512L, isRu = false))
        assertEquals("512 Б/с", formatAxisSpeed(512L, isRu = true))

        assertEquals("1.5 KB/s", formatAxisSpeed(1536L, isRu = false))
        assertEquals("1,5 КБ/с", formatAxisSpeed(1536L, isRu = true))

        assertEquals("12 MB/s", formatAxisSpeed(12L * 1024L * 1024L, isRu = false))
        assertEquals("12 МБ/с", formatAxisSpeed(12L * 1024L * 1024L, isRu = true))
    }

    @Test
    fun seriesPointsRightAlignsAndClampsValues() {
        assertTrue(seriesPoints(emptyList(), capacity = 60, scaleMax = 100L, x0 = 0f, y0 = 0f, w = 100f, h = 50f).isEmpty())

        val pts = seriesPoints(
            values = listOf(0L, 50L, 200L),
            capacity = 5,
            scaleMax = 100L,
            x0 = 10f,
            y0 = 20f,
            w = 100f,
            h = 50f,
        )
        assertEquals(3, pts.size)
        // dx = 100 / 4 = 25; offset = 5 - 3 = 2
        assertEquals(60f, pts[0].first, 0.01f)
        assertEquals(70f, pts[0].second, 0.01f)
        assertEquals(85f, pts[1].first, 0.01f)
        assertEquals(45f, pts[1].second, 0.01f)
        assertEquals(110f, pts[2].first, 0.01f)
        // Clamped to top (y0 = 20)
        assertEquals(20f, pts[2].second, 0.01f)
    }
}
