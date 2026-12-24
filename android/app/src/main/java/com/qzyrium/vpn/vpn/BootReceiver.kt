package com.qzyrium.vpn.vpn

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.net.VpnService
import com.qzyrium.vpn.data.AppRepository
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch

/**
 * Automatically reconnects VPN on device boot (essential for Android TV boxes).
 */
class BootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent?) {
        val action = intent?.action ?: return
        if (action != Intent.ACTION_BOOT_COMPLETED && action != Intent.ACTION_MY_PACKAGE_REPLACED) {
            return
        }
        val pendingResult = goAsync()
        val appContext = context.applicationContext
        CoroutineScope(Dispatchers.IO).launch {
            try {
                val repo = AppRepository(appContext)
                val settings = repo.loadSettings()
                if (!settings.autoConnectOnBoot) return@launch
                if (repo.getActiveProfileWithYaml() == null) return@launch
                if (!settings.enableTun || VpnService.prepare(appContext) == null) {
                    QzyriumVpnService.startVpn(appContext)
                }
            } catch (e: Exception) {
                // Swallow background FGS restrictions on Android 12–15 so boot never crashes.
                android.util.Log.w("QzyriumBootReceiver", "Auto-connect on boot failed: ${e.message}")
            } finally {
                runCatching { QzyriumTileService.requestTileSync(appContext) }
                pendingResult.finish()
            }
        }
    }
}
