package com.qzyrium.vpn.vpn

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.net.VpnService
import android.widget.RemoteViews
import com.qzyrium.vpn.MainActivity
import com.qzyrium.vpn.R
import com.qzyrium.vpn.TileAutoConnectActivity
import com.qzyrium.vpn.data.AppRepository
import com.qzyrium.vpn.data.VpnConnectionState
import com.qzyrium.vpn.data.isActive
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch

/**
 * Home-screen VPN status & one-tap connect/disconnect AppWidget.
 * Runs in `:vpn` alongside [QzyriumVpnService] so status updates require zero IPC.
 */
class QzyriumAppWidgetProvider : AppWidgetProvider() {

    companion object {
        const val ACTION_WIDGET_TOGGLE = "com.qzyrium.vpn.action.WIDGET_TOGGLE"

        fun requestWidgetSync(context: Context) {
            val appCtx = context.applicationContext
            runCatching {
                val mgr = AppWidgetManager.getInstance(appCtx) ?: return
                val ids = mgr.getAppWidgetIds(
                    ComponentName(appCtx, QzyriumAppWidgetProvider::class.java),
                )
                if (ids.isEmpty()) return
                val views = buildRemoteViews(appCtx)
                for (id in ids) {
                    mgr.updateAppWidget(id, views)
                }
            }
        }

        private fun buildRemoteViews(context: Context): RemoteViews {
            val snap = QzyriumVpnService.snapshot.value
            val views = RemoteViews(context.packageName, R.layout.widget_qzyrium_vpn)

            val title = snap.activeProfileName.ifBlank { context.getString(R.string.app_name) }
            val (statusText, statusColor, buttonText, buttonBg) = when (snap.state) {
                VpnConnectionState.CONNECTED -> WidgetVisual(
                    statusText = context.getString(R.string.vpn_status_connected),
                    statusColor = 0xFF4ADE80.toInt(),
                    buttonText = context.getString(R.string.action_disconnect),
                    buttonBg = R.drawable.bg_widget_button_active,
                )
                VpnConnectionState.CONNECTING -> WidgetVisual(
                    statusText = context.getString(R.string.vpn_status_connecting),
                    statusColor = 0xFFFACC15.toInt(),
                    buttonText = context.getString(R.string.action_disconnect),
                    buttonBg = R.drawable.bg_widget_button_idle,
                )
                else -> WidgetVisual(
                    statusText = context.getString(R.string.vpn_status_disconnected),
                    statusColor = 0xFF94A3B8.toInt(),
                    buttonText = context.getString(R.string.action_connect),
                    buttonBg = R.drawable.bg_widget_button_idle,
                )
            }

            views.setTextViewText(R.id.widget_title, title)
            views.setTextViewText(R.id.widget_status, statusText)
            views.setTextColor(R.id.widget_status, statusColor)
            views.setTextViewText(R.id.widget_toggle_btn, buttonText)
            views.setInt(R.id.widget_toggle_btn, "setBackgroundResource", buttonBg)

            val openIntent = Intent(context, MainActivity::class.java).apply {
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP)
            }
            val openPi = PendingIntent.getActivity(
                context,
                201,
                openIntent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
            views.setOnClickPendingIntent(R.id.widget_root, openPi)

            // Deliver toggle clicks only to our non-exported action receiver so external apps
            // cannot spoof broadcasts to toggle VPN state.
            val toggleIntent = Intent(context, QzyriumWidgetActionReceiver::class.java).apply {
                action = ACTION_WIDGET_TOGGLE
            }
            val togglePi = PendingIntent.getBroadcast(
                context,
                202,
                toggleIntent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
            views.setOnClickPendingIntent(R.id.widget_toggle_btn, togglePi)
            return views
        }
    }

    private data class WidgetVisual(
        val statusText: String,
        val statusColor: Int,
        val buttonText: String,
        val buttonBg: Int,
    )

    override fun onUpdate(
        context: Context,
        appWidgetManager: AppWidgetManager,
        appWidgetIds: IntArray,
    ) {
        val views = buildRemoteViews(context.applicationContext)
        for (id in appWidgetIds) {
            appWidgetManager.updateAppWidget(id, views)
        }
    }
}

/**
 * Non-exported broadcast receiver executing widget toggle actions via our own [PendingIntent].
 */
class QzyriumWidgetActionReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent?) {
        if (intent?.action != QzyriumAppWidgetProvider.ACTION_WIDGET_TOGGLE) return

        val appCtx = context.applicationContext
        if (QzyriumVpnService.snapshot.value.state.isActive) {
            QzyriumVpnService.stopVpn(appCtx)
            QzyriumAppWidgetProvider.requestWidgetSync(appCtx)
            return
        }

        val pending = goAsync()
        CoroutineScope(Dispatchers.IO).launch {
            try {
                val repo = AppRepository(appCtx)
                val settings = repo.loadSettings()
                val hasProfile = repo.getActiveProfileWithYaml() != null
                val needsVpnPerm = settings.enableTun && VpnService.prepare(appCtx) != null
                if (!hasProfile || needsVpnPerm) {
                    val target = if (hasProfile) {
                        TileAutoConnectActivity::class.java
                    } else {
                        MainActivity::class.java
                    }
                    runCatching {
                        appCtx.startActivity(
                            Intent(appCtx, target).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                        )
                    }
                } else {
                    val started = QzyriumVpnService.startVpn(appCtx)
                    if (!started) {
                        runCatching {
                            appCtx.startActivity(
                                Intent(appCtx, TileAutoConnectActivity::class.java)
                                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                            )
                        }
                    }
                }
                QzyriumAppWidgetProvider.requestWidgetSync(appCtx)
            } finally {
                pending.finish()
            }
        }
    }
}
