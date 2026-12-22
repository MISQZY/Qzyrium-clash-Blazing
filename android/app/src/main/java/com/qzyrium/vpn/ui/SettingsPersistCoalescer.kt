package com.qzyrium.vpn.ui

import com.qzyrium.vpn.data.AppSettings
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import java.util.concurrent.atomic.AtomicLong

/**
 * Coalesces rapid settings writes and debounces VPN reload commands so toggling multiple
 * preferences or split-tunnel packages persists the latest state once and triggers at most
 * one VPN service reload after the burst settles.
 */
internal class SettingsPersistCoalescer(
    private val scope: CoroutineScope,
    private val persistMutex: Mutex,
    private val saveLatest: suspend (AppSettings) -> Unit,
    private val latestSettings: () -> AppSettings,
    private val isVpnActive: () -> Boolean,
    private val reloadVpn: () -> Unit,
    private val debounceMs: Long = DEFAULT_DEBOUNCE_MS,
) {
    companion object {
        const val DEFAULT_DEBOUNCE_MS = 450L
    }

    private val lock = Any()
    private val versionCounter = AtomicLong(0L)
    private var lastPersistedVersion: Long = 0L
    private var pendingReloadVersion: Long = 0L
    private var reloadJob: Job? = null

    val currentVersion: Long
        get() = versionCounter.get()

    fun enqueue(reloadVpn: Boolean) {
        val version = versionCounter.incrementAndGet()
        scope.launch {
            persistIfNeeded(version)
        }
        if (reloadVpn) {
            synchronized(lock) {
                pendingReloadVersion = version
                reloadJob?.cancel()
                reloadJob = scope.launch {
                    delay(debounceMs)
                    flushPendingReloadInternal(consumeImmediately = true)
                }
            }
        }
    }

    fun flushPendingReloadNow() {
        val hasPending = synchronized(lock) {
            reloadJob?.cancel()
            reloadJob = null
            pendingReloadVersion > 0L
        }
        if (!hasPending) return
        scope.launch {
            withContext(NonCancellable) {
                flushPendingReloadInternal(consumeImmediately = true)
            }
        }
    }

    /**
     * Records that settings were already persisted externally under [persistMutex]
     * (e.g. backup restore) and clears any queued reload superseded by that restore.
     */
    fun markExternallyPersisted(): Long {
        synchronized(lock) {
            reloadJob?.cancel()
            reloadJob = null
            pendingReloadVersion = 0L
            val ver = versionCounter.incrementAndGet()
            lastPersistedVersion = ver
            return ver
        }
    }

    private suspend fun persistIfNeeded(targetVersion: Long) {
        persistMutex.withLock {
            if (targetVersion > lastPersistedVersion) {
                val latestVersion = versionCounter.get()
                val snapshot = latestSettings()
                saveLatest(snapshot)
                lastPersistedVersion = latestVersion
            }
        }
    }

    private suspend fun flushPendingReloadInternal(consumeImmediately: Boolean) {
        val targetReloadVersion = synchronized(lock) { pendingReloadVersion }
        persistMutex.withLock {
            val latestVersion = versionCounter.get()
            if (latestVersion > lastPersistedVersion) {
                saveLatest(latestSettings())
                lastPersistedVersion = latestVersion
            }
        }
        if (!consumeImmediately) return
        val shouldReload = synchronized(lock) {
            if (pendingReloadVersion > 0L && pendingReloadVersion <= targetReloadVersion) {
                pendingReloadVersion = 0L
                true
            } else {
                false
            }
        }
        if (shouldReload && isVpnActive()) {
            reloadVpn()
        }
    }
}
