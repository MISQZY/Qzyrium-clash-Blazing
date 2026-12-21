package com.qzyrium.vpn

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class MobilePowerConfigTest {
    @Test
    fun fallbackConfigEnforcesMobilePowerDirectivesAndStripsOverrides() {
        val profile = """
            disable-keep-alive: false
            geosite-matcher: hybrid
            profile:
              store-selected: true
              store-fake-ip: true
            tcp-concurrent: true
            keep-alive-idle: 15
            keep-alive-interval: 10
            proxies: []
            rules:
              - MATCH,DIRECT
        """.trimIndent()

        val rendered = NativeCore.buildFallbackConfig(
            profileYaml = profile,
            mixedPort = 7895,
            controllerPort = 9095,
        )

        assertTrue(rendered.contains("disable-keep-alive: true"))
        assertTrue(rendered.contains("geosite-matcher: succinct"))
        assertTrue(rendered.contains("profile:\n  store-selected: false\n  store-fake-ip: false") ||
            rendered.contains("profile:\r\n  store-selected: false\r\n  store-fake-ip: false"))
        assertTrue(rendered.contains("tcp-concurrent: false"))
        assertTrue(rendered.contains("keep-alive-idle: 600"))
        assertTrue(rendered.contains("keep-alive-interval: 60"))
        assertFalse(rendered.contains("disable-keep-alive: false"))
        assertFalse(rendered.contains("geosite-matcher: hybrid"))
        assertFalse(rendered.contains("store-selected: true"))
        assertFalse(rendered.contains("store-fake-ip: true"))
    }
}
