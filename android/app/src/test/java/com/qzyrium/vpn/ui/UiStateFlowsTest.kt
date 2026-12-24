package com.qzyrium.vpn.ui

import com.qzyrium.vpn.data.AppSettings
import com.qzyrium.vpn.data.ConnectionEntry
import com.qzyrium.vpn.data.CustomThemePack
import com.qzyrium.vpn.data.NavDestination
import com.qzyrium.vpn.data.ProxyGroup
import com.qzyrium.vpn.data.RoutingMode
import com.qzyrium.vpn.data.ThemePreference
import com.qzyrium.vpn.data.VpnConnectionState
import com.qzyrium.vpn.data.VpnServiceSnapshot
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class UiStateFlowsTest {

    @Test
    fun rootThemeStateFromMapsAllThemeAndLanguageFields() {
        val customTheme = CustomThemePack(id = "ocean", name = "Ocean")
        val state = QzyriumUiState(
            settings = AppSettings(
                activeThemeId = "ocean",
                theme = ThemePreference.LIGHT,
                language = "en",
                useDynamicTheme = false,
            ),
            customThemes = listOf(customTheme),
        )

        val mapped = RootThemeState.from(state)

        assertEquals("ocean", mapped.activeThemeId)
        assertEquals(ThemePreference.LIGHT, mapped.theme)
        assertEquals(listOf(customTheme), mapped.customThemes)
        assertEquals("en", mapped.language)
        assertFalse(mapped.useDynamicTheme)
    }

    @Test
    fun asRootThemeStateFlowSuppressesUnrelatedStateUpdatesAndEmitsThemeChanges() = runBlocking {
        val base = QzyriumUiState(
            settings = AppSettings(
                activeThemeId = "dark",
                theme = ThemePreference.DARK,
                language = "ru",
                useDynamicTheme = true,
            ),
        )
        val unrelatedNav = base.copy(activeDestination = NavDestination.PROXIES)
        val unrelatedVpn = unrelatedNav.copy(
            vpn = VpnServiceSnapshot(
                state = VpnConnectionState.CONNECTED,
                connectedSinceMs = 12345L,
            ),
        )
        val unrelatedToastAndProgress = unrelatedVpn.copy(
            toastMessage = "Copied",
            appUpdateDownloadProgress = 42,
            proxyGroups = listOf(ProxyGroup(name = "PROXY", now = "Node A")),
            settings = base.settings.copy(
                mode = RoutingMode.GLOBAL,
                enableTun = true,
            ),
        )
        val langChange = unrelatedToastAndProgress.copy(
            settings = unrelatedToastAndProgress.settings.copy(language = "en"),
        )
        val themeIdChange = langChange.copy(
            settings = langChange.settings.copy(activeThemeId = "light", theme = ThemePreference.LIGHT),
        )
        val dynamicToggle = themeIdChange.copy(
            settings = themeIdChange.settings.copy(useDynamicTheme = false),
        )

        val emitted = flowOf(
            base,
            unrelatedNav,
            unrelatedVpn,
            unrelatedToastAndProgress,
            langChange,
            themeIdChange,
            dynamicToggle,
        ).asRootThemeStateFlow().toList()

        assertEquals(
            listOf(
                RootThemeState(
                    activeThemeId = "dark",
                    theme = ThemePreference.DARK,
                    language = "ru",
                    useDynamicTheme = true,
                ),
                RootThemeState(
                    activeThemeId = "dark",
                    theme = ThemePreference.DARK,
                    language = "en",
                    useDynamicTheme = true,
                ),
                RootThemeState(
                    activeThemeId = "light",
                    theme = ThemePreference.LIGHT,
                    language = "en",
                    useDynamicTheme = true,
                ),
                RootThemeState(
                    activeThemeId = "light",
                    theme = ThemePreference.LIGHT,
                    language = "en",
                    useDynamicTheme = false,
                ),
            ),
            emitted,
        )
    }

    @Test
    fun connectionsSnapshotDefaultsAndValueEquality() {
        val empty = ConnectionsSnapshot()
        assertTrue(empty.items.isEmpty())
        assertEquals(0L, empty.downloadTotal)
        assertEquals(0L, empty.uploadTotal)

        val entry = ConnectionEntry(id = "1", host = "example.com", download = 10L, upload = 20L)
        val first = ConnectionsSnapshot(items = listOf(entry), downloadTotal = 100L, uploadTotal = 200L)
        val second = ConnectionsSnapshot(items = listOf(entry), downloadTotal = 100L, uploadTotal = 200L)
        assertEquals(first, second)
        assertEquals(first.hashCode(), second.hashCode())
    }
}
