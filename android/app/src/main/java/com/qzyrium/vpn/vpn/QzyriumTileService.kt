package com.qzyrium.vpn.vpn

import android.annotation.SuppressLint
import android.app.PendingIntent
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.net.VpnService
import android.os.Build
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService
import com.qzyrium.vpn.MainActivity
import com.qzyrium.vpn.R
import com.qzyrium.vpn.TileAutoConnectActivity
import com.qzyrium.vpn.data.AppRepository
import com.qzyrium.vpn.data.VpnConnectionState
import com.qzyrium.vpn.data.isActive
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Android Quick Settings Tile for one-tap VPN connect/disconnect.
 */
class QzyriumTileService : TileService() {

    companion object {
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

    @Volatile
    private var cachedLanguage: String = ""

    override fun onStartListening() {
        super.onStartListening()
        syncTileState()
    }

    override fun onDestroy() {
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
                syncTileState()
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
                val needsVpnPermission = settings.enableTun && VpnService.prepare(applicationContext) != null

                if (!hasProfile || needsVpnPermission) {
                    openMainActivity(autoConnect = hasProfile)
                } else {
                    val started = QzyriumVpnService.startVpn(applicationContext)
                    if (!started) {
                        openMainActivity(autoConnect = true)
                    } else {
                        syncTileState()
                    }
                }
            } finally {
                clickInFlight.set(false)
            }
        }
    }

    private fun openMainActivity(autoConnect: Boolean) {
        val targetClass = if (autoConnect) {
            TileAutoConnectActivity::class.java
        } else {
            MainActivity::class.java
        }
        val launch = Intent(applicationContext, targetClass).apply {
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        if (isLocked) {
            unlockAndRun { launchMainActivity(launch) }
        } else {
            launchMainActivity(launch)
        }
    }

    @SuppressLint("StartActivityAndCollapseDeprecated")
    private fun launchMainActivity(launch: Intent) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            val pi = PendingIntent.getActivity(
                this,
                101,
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
        applyTileState(immediateLang)
        tileScope.launch {
            val lang = withContext(Dispatchers.IO) {
                runCatching { AppRepository(applicationContext).loadSettings().language }.getOrDefault("")
            }
            if (lang != immediateLang) {
                cachedLanguage = lang
                applyTileState(lang)
            }
        }
    }

    private fun applyTileState(language: String) {
        val tile = qsTile ?: return
        val locCtx = localizedContext(this, language)
        val snap = QzyriumVpnService.snapshot.value
        tile.label = locCtx.getString(R.string.app_name)
        when (snap.state) {
            VpnConnectionState.CONNECTED -> {
                tile.state = Tile.STATE_ACTIVE
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                    tile.subtitle = snap.activeProfileName.ifBlank { locCtx.getString(R.string.vpn_status_connected) }
                }
            }
            VpnConnectionState.CONNECTING -> {
                tile.state = Tile.STATE_ACTIVE
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                    tile.subtitle = locCtx.getString(R.string.vpn_status_connecting)
                }
            }
            else -> {
                tile.state = Tile.STATE_INACTIVE
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                    tile.subtitle = locCtx.getString(R.string.vpn_status_disconnected)
                }
            }
        }
        tile.updateTile()
    }
}
