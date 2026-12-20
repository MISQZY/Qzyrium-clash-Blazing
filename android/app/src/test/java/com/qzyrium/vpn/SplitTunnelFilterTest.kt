package com.qzyrium.vpn

import com.qzyrium.vpn.data.InstalledAppItem
import com.qzyrium.vpn.ui.screens.SplitAppFilter
import com.qzyrium.vpn.ui.screens.filterSplitTunnelApps
import com.qzyrium.vpn.ui.screens.findStaleSplitTunnelPackages
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class SplitTunnelFilterTest {

    private val apps = listOf(
        InstalledAppItem("com.telegram.messenger", "Telegram", isSystem = false),
        InstalledAppItem("com.android.chrome", "Chrome", isSystem = true),
        InstalledAppItem("com.google.android.youtube", "YouTube", isSystem = true),
        InstalledAppItem("org.mozilla.firefox", "Firefox", isSystem = false),
    )

    @Test
    fun userFilterShowsUserAppsPlusInitialAndNewlySelectedSystemApps() {
        val result = filterSplitTunnelApps(
            installedApps = apps,
            query = "",
            filter = SplitAppFilter.USER,
            selectedPackages = setOf("com.google.android.youtube", "com.android.chrome"),
            initialSelected = setOf("com.google.android.youtube"),
        )
        assertEquals(
            listOf(
                "com.google.android.youtube",
                "com.android.chrome",
                "org.mozilla.firefox",
                "com.telegram.messenger",
            ),
            result.map { it.packageName },
        )
    }

    @Test
    fun systemAndSelectedFiltersRestrictCorrectlyAndKeepUncheckedRowsDuringTabVisit() {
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
            tabSelected = setOf("com.telegram.messenger", "com.android.chrome"),
        )
        assertEquals(
            listOf("com.telegram.messenger", "com.android.chrome"),
            selectedOnly.map { it.packageName },
        )

        // Unchecking Chrome while still on the SELECTED tab keeps it visible via tabSelected snapshot
        val afterUncheckSameVisit = filterSplitTunnelApps(
            installedApps = apps,
            query = "",
            filter = SplitAppFilter.SELECTED,
            selectedPackages = setOf("com.telegram.messenger"),
            initialSelected = setOf("com.telegram.messenger"),
            tabSelected = setOf("com.telegram.messenger", "com.android.chrome"),
        )
        assertEquals(
            listOf("com.telegram.messenger", "com.android.chrome"),
            afterUncheckSameVisit.map { it.packageName },
        )

        // Revisiting SELECTED refreshes tabSelected so the unchecked app is now excluded
        val nextVisit = filterSplitTunnelApps(
            installedApps = apps,
            query = "",
            filter = SplitAppFilter.SELECTED,
            selectedPackages = setOf("com.telegram.messenger"),
            initialSelected = setOf("com.telegram.messenger"),
            tabSelected = setOf("com.telegram.messenger"),
        )
        assertEquals(
            listOf("com.telegram.messenger"),
            nextVisit.map { it.packageName },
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

    @Test
    fun findStaleSplitTunnelPackagesDetectsUninstalledEntriesOnlyWhenAppsLoaded() {
        assertTrue(
            findStaleSplitTunnelPackages(
                installedApps = emptyList(),
                selectedPackages = setOf("com.removed.app"),
            ).isEmpty(),
        )
        val stale = findStaleSplitTunnelPackages(
            installedApps = apps,
            selectedPackages = setOf("com.telegram.messenger", "com.removed.zeta", "com.removed.alpha"),
        )
        assertEquals(listOf("com.removed.alpha", "com.removed.zeta"), stale)
    }
}
