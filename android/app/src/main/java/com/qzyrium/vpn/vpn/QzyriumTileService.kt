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
import com.qzyrium.vpn.data.AppRepository
import com.qzyrium.vpn.data.VpnConnectionState
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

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
        }
    }

    private val tileScope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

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
        val state = QzyriumVpnService.snapshot.value.state
        if (state == VpnConnectionState.CONNECTED || state == VpnConnectionState.CONNECTING) {
            QzyriumVpnService.stopVpn(applicationContext)
            syncTileState()
            return
        }

        tileScope.launch {
            val (settings, hasProfile) = withContext(Dispatchers.IO) {
                val repo = AppRepository(applicationContext)
                repo.loadSettings() to (repo.getActiveProfileWithYaml() != null)
            }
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
        }
    }

    private fun openMainActivity(autoConnect: Boolean) {
        val launch = Intent(applicationContext, MainActivity::class.java).apply {
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            if (autoConnect) {
                putExtra(MainActivity.EXTRA_AUTO_CONNECT, true)
            }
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
        val tile = qsTile ?: return
        val snap = QzyriumVpnService.snapshot.value
        tile.label = getString(R.string.app_name)
        when (snap.state) {
            VpnConnectionState.CONNECTED -> {
                tile.state = Tile.STATE_ACTIVE
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                    tile.subtitle = snap.activeProfileName.ifBlank { getString(R.string.vpn_status_connected) }
                }
            }
            VpnConnectionState.CONNECTING -> {
                tile.state = Tile.STATE_ACTIVE
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                    tile.subtitle = getString(R.string.vpn_status_connecting)
                }
            }
            else -> {
                tile.state = Tile.STATE_INACTIVE
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                    tile.subtitle = getString(R.string.vpn_status_disconnected)
                }
            }
        }
        tile.updateTile()
    }
}
