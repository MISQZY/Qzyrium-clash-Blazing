package com.qzyrium.vpn

import com.qzyrium.vpn.data.AppSettings
import com.qzyrium.vpn.ui.SettingsPersistCoalescer
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.sync.Mutex
import org.junit.Assert.assertEquals
import org.junit.Test
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicReference

class SettingsPersistCoalescerTest {

    @Test
    fun tenRapidReloadEnqueuesPersistFinalStateAndReloadOnce() = runBlocking {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        try {
            val current = AtomicReference(AppSettings())
            val lastSaved = AtomicReference<AppSettings?>(null)
            val saveCount = AtomicInteger(0)
            val reloadCount = AtomicInteger(0)

            val coalescer = SettingsPersistCoalescer(
                scope = scope,
                persistMutex = Mutex(),
                saveLatest = { s ->
                    delay(15L)
                    lastSaved.set(s)
                    saveCount.incrementAndGet()
                },
                latestSettings = { current.get() },
                isVpnActive = { true },
                reloadVpn = { reloadCount.incrementAndGet() },
                debounceMs = 80L,
            )

            for (i in 1..10) {
                current.set(current.get().copy(splitTunnelPackages = (1..i).map { "pkg.$it" }.toSet()))
                coalescer.enqueue(reloadVpn = true)
                delay(5L)
            }

            delay(250L)

            assertEquals(1, reloadCount.get())
            assertEquals(
                (1..10).map { "pkg.$it" }.toSet(),
                lastSaved.get()?.splitTunnelPackages,
            )
            assertEquals(true, saveCount.get() < 10)
        } finally {
            scope.cancel()
        }
    }

    @Test
    fun nonReloadEnqueueAfterReloadEnqueueStillReloadsOnce() = runBlocking {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        try {
            val current = AtomicReference(AppSettings())
            val lastSaved = AtomicReference<AppSettings?>(null)
            val reloadCount = AtomicInteger(0)

            val coalescer = SettingsPersistCoalescer(
                scope = scope,
                persistMutex = Mutex(),
                saveLatest = { s -> lastSaved.set(s) },
                latestSettings = { current.get() },
                isVpnActive = { true },
                reloadVpn = { reloadCount.incrementAndGet() },
                debounceMs = 80L,
            )

            current.set(current.get().copy(ipv6 = true))
            coalescer.enqueue(reloadVpn = true)
            delay(10L)
            current.set(current.get().copy(language = "en"))
            coalescer.enqueue(reloadVpn = false)

            delay(200L)

            assertEquals(1, reloadCount.get())
            assertEquals(true, lastSaved.get()?.ipv6)
            assertEquals("en", lastSaved.get()?.language)
        } finally {
            scope.cancel()
        }
    }

    @Test
    fun flushPendingReloadNowFiresOnceWithoutDuplicateAfterDebounce() = runBlocking {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        try {
            val current = AtomicReference(AppSettings())
            val reloadCount = AtomicInteger(0)

            val coalescer = SettingsPersistCoalescer(
                scope = scope,
                persistMutex = Mutex(),
                saveLatest = {},
                latestSettings = { current.get() },
                isVpnActive = { true },
                reloadVpn = { reloadCount.incrementAndGet() },
                debounceMs = 200L,
            )

            current.set(current.get().copy(allowLan = true))
            coalescer.enqueue(reloadVpn = true)
            coalescer.flushPendingReloadNow()

            delay(350L)

            assertEquals(1, reloadCount.get())
        } finally {
            scope.cancel()
        }
    }
}
