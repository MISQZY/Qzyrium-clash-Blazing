package com.qzyrium.vpn.vpn

import android.annotation.SuppressLint
import android.app.PendingIntent
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.graphics.drawable.Icon
import android.net.VpnService
import android.os.Build
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService
import com.qzyrium.vpn.MainActivity
import com.qzyrium.vpn.R
import com.qzyrium.vpn.TileAutoConnectActivity
import com.qzyrium.vpn.core.localizedContext
import com.qzyrium.vpn.data.AppRepository
import com.qzyrium.vpn.data.VpnConnectionState
import com.qzyrium.vpn.data.VpnServiceSnapshot
import com.qzyrium.vpn.data.isActive
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.util.concurrent.atomic.AtomicBoolean

internal data class TilePresentation(
    val isActive: Boolean,
    val subtitle: String,
)

internal fun resolveTilePresentation(
    snap: VpnServiceSnapshot,
    connectedLabel: String,
    connectingLabel: String,
    disconnectedLabel: String,
    errorLabel: String,
): TilePresentation = when (snap.state) {
    VpnConnectionState.CONNECTED -> TilePresentation(
        isActive = true,
        subtitle = snap.activeProfileName.ifBlank { connectedLabel },
    )
    VpnConnectionState.CONNECTING -> TilePresentation(
        isActive = true,
        subtitle = connectingLabel,
    )
    VpnConnectionState.ERROR -> TilePresentation(
        isActive = false,
        subtitle = errorLabel,
    )
    VpnConnectionState.DISCONNECTED -> TilePresentation(
        isActive = false,
        subtitle = disconnectedLabel,
    )
}

/**
 * Android Quick Settings Tile for one-tap VPN connect/disconnect.
 */
class QzyriumTileService : TileService() {

    companion object {
        private const val LANGUAGE_SYNC_TTL_MS = 60_000L

        fun requestTileSync(context: Context) {
            runCatching {
                requestListeningState(
                    context,
                    ComponentName(context, QzyriumTileService::class.java),
                )
            }
            QzyriumAppWidgetProvider.requestWidgetSync(context)
        }
    }

    private val tileScope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val clickInFlight = AtomicBoolean(false)
    private var snapshotObserveJob: Job? = null

    @Volatile
    private var cachedLanguage: String = ""

    @Volatile
    private var lastLanguageSyncElapsedMs: Long = 0L

    override fun onTileAdded() {
        super.onTileAdded()
        syncTileState()
    }

    override fun onStartListening() {
        super.onStartListening()
        syncTileState()
        snapshotObserveJob?.cancel()
        snapshotObserveJob = tileScope.launch {
            QzyriumVpnService.snapshot.collect { snap ->
                applyTileState(cachedLanguage, snap)
            }
        }
    }

    override fun onStopListening() {
        snapshotObserveJob?.cancel()
        snapshotObserveJob = null
        super.onStopListening()
    }

    override fun onDestroy() {
        snapshotObserveJob?.cancel()
        snapshotObserveJob = null
        tileScope.cancel()
        super.onDestroy()
    }

    override fun onClick() {
        super.onClick()
        if (isLocked) {
            unlockAndRun { handleTileClick() }
        } else {
            handleTileClick()
        }
    }

    private fun handleTileClick() {
        if (!clickInFlight.compareAndSet(false, true)) return
        val state = QzyriumVpnService.snapshot.value.state
        if (state.isActive) {
            try {
                QzyriumVpnService.stopVpn(applicationContext)
                applyTileState(cachedLanguage, QzyriumVpnService.snapshot.value)
            } finally {
                clickInFlight.set(false)
            }
            return
        }

        tileScope.launch {
            try {
                val (settings, hasProfile) = withContext(Dispatchers.IO) {
                    val repo = AppRepository(applicationContext)
                    repo.loadSettings() to (repo.getActiveProfileWithYaml() != null)
                }
                cachedLanguage = settings.language
                lastLanguageSyncElapsedMs = System.nanoTime() / 1_000_000L
                val currentSnap = QzyriumVpnService.snapshot.value
                if (currentSnap.state.isActive) {
                    applyTileState(cachedLanguage, currentSnap)
                    return@launch
                }
                val needsVpnPermission = settings.enableTun && VpnService.prepare(applicationContext) != null

                if (!hasProfile || needsVpnPermission) {
                    applyTileState(cachedLanguage, QzyriumVpnService.snapshot.value)
                    openMainActivity(autoConnect = hasProfile)
                } else {
                    val started = QzyriumVpnService.startVpn(applicationContext)
                    if (!started) {
                        applyTileState(cachedLanguage, QzyriumVpnService.snapshot.value)
                        openMainActivity(autoConnect = true)
                    } else {
                        applyTileState(cachedLanguage, QzyriumVpnService.snapshot.value)
                    }
                }
            } finally {
                clickInFlight.set(false)
            }
        }
    }

    private fun openMainActivity(autoConnect: Boolean) {
        val (targetClass, requestCode, flags) = if (autoConnect) {
            Triple(
                TileAutoConnectActivity::class.java,
                101,
                Intent.FLAG_ACTIVITY_NEW_TASK,
            )
        } else {
            Triple(
                MainActivity::class.java,
                102,
                Intent.FLAG_ACTIVITY_NEW_TASK or
                    Intent.FLAG_ACTIVITY_CLEAR_TOP or
                    Intent.FLAG_ACTIVITY_SINGLE_TOP,
            )
        }
        val launch = Intent(applicationContext, targetClass).apply {
            addFlags(flags)
        }
        if (isLocked) {
            unlockAndRun { launchMainActivity(launch, requestCode) }
        } else {
            launchMainActivity(launch, requestCode)
        }
    }

    @SuppressLint("StartActivityAndCollapseDeprecated")
    private fun launchMainActivity(launch: Intent, requestCode: Int) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            val pi = PendingIntent.getActivity(
                this,
                requestCode,
                launch,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
            startActivityAndCollapse(pi)
        } else {
            @Suppress("DEPRECATION")
            startActivityAndCollapse(launch)
        }
    }

    private fun syncTileState() {
        val immediateLang = cachedLanguage
        applyTileState(immediateLang, QzyriumVpnService.snapshot.value)
        val nowMs = System.nanoTime() / 1_000_000L
        if (immediateLang.isNotEmpty() && (nowMs - lastLanguageSyncElapsedMs) < LANGUAGE_SYNC_TTL_MS) {
            return
        }
        tileScope.launch {
            val lang = withContext(Dispatchers.IO) {
                runCatching { AppRepository(applicationContext).loadSettings().language }.getOrDefault("")
            }
            lastLanguageSyncElapsedMs = System.nanoTime() / 1_000_000L
            if (lang != immediateLang) {
                cachedLanguage = lang
                applyTileState(lang, QzyriumVpnService.snapshot.value)
            }
        }
    }

    private fun applyTileState(
        language: String,
        snap: VpnServiceSnapshot = QzyriumVpnService.snapshot.value,
    ) {
        val tile = qsTile ?: return
        val locCtx = localizedContext(this, language)
        val presentation = resolveTilePresentation(
            snap = snap,
            connectedLabel = locCtx.getString(R.string.vpn_status_connected),
            connectingLabel = locCtx.getString(R.string.vpn_status_connecting),
            disconnectedLabel = locCtx.getString(R.string.vpn_status_disconnected),
            errorLabel = locCtx.getString(R.string.vpn_status_error),
        )
        tile.icon = Icon.createWithResource(this, R.drawable.ic_vpn_tile)
        tile.label = locCtx.getString(R.string.app_name)
        tile.state = if (presentation.isActive) Tile.STATE_ACTIVE else Tile.STATE_INACTIVE
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            tile.subtitle = presentation.subtitle
        }
        tile.contentDescription = "${tile.label}, ${presentation.subtitle}"
        tile.updateTile()
    }
}
