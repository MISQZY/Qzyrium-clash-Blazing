package com.qzyrium.vpn

import com.qzyrium.vpn.data.InstalledAppItem
import com.qzyrium.vpn.ui.screens.SplitAppFilter
import com.qzyrium.vpn.ui.screens.filterSplitTunnelApps
import org.junit.Assert.assertEquals
import org.junit.Test

class SplitTunnelFilterTest {

    private val apps = listOf(
        InstalledAppItem("com.telegram.messenger", "Telegram", isSystem = false),
        InstalledAppItem("com.android.chrome", "Chrome", isSystem = true),
        InstalledAppItem("com.google.android.youtube", "YouTube", isSystem = true),
        InstalledAppItem("org.mozilla.firefox", "Firefox", isSystem = false),
    )

    @Test
    fun userFilterShowsUserAppsPlusInitiallySelectedSystemApps() {
        val result = filterSplitTunnelApps(
            installedApps = apps,
            query = "",
            filter = SplitAppFilter.USER,
            selectedPackages = setOf("com.google.android.youtube"),
            initialSelected = setOf("com.google.android.youtube"),
        )
        assertEquals(
            listOf("com.google.android.youtube", "org.mozilla.firefox", "com.telegram.messenger"),
            result.map { it.packageName },
        )
    }

    @Test
    fun systemAndSelectedFiltersRestrictCorrectly() {
        val systemOnly = filterSplitTunnelApps(
            installedApps = apps,
            query = "",
            filter = SplitAppFilter.SYSTEM,
            selectedPackages = setOf("com.telegram.messenger"),
            initialSelected = emptySet(),
        )
        assertEquals(
            listOf("com.android.chrome", "com.google.android.youtube"),
            systemOnly.map { it.packageName },
        )

        val selectedOnly = filterSplitTunnelApps(
            installedApps = apps,
            query = "",
            filter = SplitAppFilter.SELECTED,
            selectedPackages = setOf("com.telegram.messenger", "com.android.chrome"),
            initialSelected = setOf("com.telegram.messenger"),
        )
        assertEquals(
            listOf("com.telegram.messenger", "com.android.chrome"),
            selectedOnly.map { it.packageName },
        )
    }

    @Test
    fun searchQueryMatchesPackageOrLabelAcrossSystemAppsInUserMode() {
        val result = filterSplitTunnelApps(
            installedApps = apps,
            query = "chrome",
            filter = SplitAppFilter.USER,
            selectedPackages = emptySet(),
            initialSelected = emptySet(),
        )
        assertEquals(listOf("com.android.chrome"), result.map { it.packageName })
    }
}
