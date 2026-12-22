package com.qzyrium.vpn.vpn

import android.app.Application
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.net.VpnService
import android.os.Build
import android.util.Log
import android.widget.RemoteViews
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat
import com.qzyrium.vpn.MainActivity
import com.qzyrium.vpn.R
import com.qzyrium.vpn.TileAutoConnectActivity
import com.qzyrium.vpn.core.AppConstants
import com.qzyrium.vpn.core.localizedContext
import com.qzyrium.vpn.data.AppRepository
import com.qzyrium.vpn.data.AppSettings
import com.qzyrium.vpn.data.VpnConnectionState
import com.qzyrium.vpn.data.isActive
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import java.io.File
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Home-screen VPN status & one-tap connect/disconnect AppWidget.
 * Runs in `:vpn` alongside [QzyriumVpnService] so status updates require zero IPC.
 */
class QzyriumAppWidgetProvider : AppWidgetProvider() {

    companion object {
        const val ACTION_WIDGET_TOGGLE = "com.qzyrium.vpn.action.WIDGET_TOGGLE"
        private const val TAG = "QzyriumAppWidget"
        private const val WIDGET_FALLBACK_NOTIFICATION_ID = 1043
        internal val widgetScope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

        internal fun isVpnProcess(): Boolean {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                return Application.getProcessName()?.endsWith(":vpn") == true
            }
            return runCatching {
                File("/proc/self/cmdline").readText(Charsets.US_ASCII)
                    .trim('\u0000', ' ', '\n', '\r')
                    .endsWith(":vpn")
            }.getOrDefault(false)
        }

        fun requestWidgetSync(context: Context) {
            val appCtx = context.applicationContext
            widgetScope.launch {
                runCatching {
                    val mgr = AppWidgetManager.getInstance(appCtx) ?: return@launch
                    val ids = mgr.getAppWidgetIds(
                        ComponentName(appCtx, QzyriumAppWidgetProvider::class.java),
                    )
                    if (ids.isEmpty()) return@launch
                    val views = buildRemoteViews(appCtx)
                    for (id in ids) {
                        mgr.updateAppWidget(id, views)
                    }
                }
            }
        }

        internal fun showConnectFallbackNotification(
            context: Context,
            hasProfile: Boolean,
            language: String? = null,
        ) {
            val appCtx = context.applicationContext
            val resolvedLang = language ?: runCatching { AppRepository(appCtx).loadSettings().language }.getOrDefault("")
            val locCtx = localizedContext(appCtx, resolvedLang)
            val nm = appCtx.getSystemService(NotificationManager::class.java) ?: return
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                val channel = NotificationChannel(
                    AppConstants.VPN_NOTIFICATION_CHANNEL_ID,
                    locCtx.getString(R.string.vpn_channel_name),
                    NotificationManager.IMPORTANCE_LOW,
                ).apply {
                    description = locCtx.getString(R.string.vpn_channel_desc)
                    setShowBadge(false)
                }
                nm.createNotificationChannel(channel)
            }
            val launchIntent = if (hasProfile) {
                Intent(appCtx, TileAutoConnectActivity::class.java).apply {
                    addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                }
            } else {
                Intent(appCtx, MainActivity::class.java).apply {
                    addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP)
                }
            }
            val pi = PendingIntent.getActivity(
                appCtx,
                204,
                launchIntent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
            val notification = NotificationCompat.Builder(appCtx, AppConstants.VPN_NOTIFICATION_CHANNEL_ID)
                .setSmallIcon(R.drawable.ic_vpn_tile)
                .setContentTitle(locCtx.getString(R.string.widget_open_to_connect_title))
                .setContentText(locCtx.getString(R.string.widget_open_to_connect_body))
                .setAutoCancel(true)
                .setContentIntent(pi)
                .build()
            runCatching { nm.notify(WIDGET_FALLBACK_NOTIFICATION_ID, notification) }
        }

        private fun buildRemoteViews(context: Context): RemoteViews {
            // Read the authoritative snapshot for the current process so main-process profile
            // updates never clobber a live `:vpn` connection with an empty default snapshot.
            val snap = if (isVpnProcess()) {
                QzyriumVpnService.snapshot.value
            } else {
                VpnIpcClient.snapshot.value
            }
            val repo = AppRepository(context)
            val settings = runCatching { repo.loadSettings() }.getOrElse { AppSettings() }
            val locCtx = localizedContext(context, settings.language)
            val (activeId, profiles) = runCatching { repo.loadProfiles() }.getOrDefault(null to emptyList())
            val activeProfile = profiles.firstOrNull { it.id == activeId } ?: profiles.firstOrNull()
            val hasProfile = activeProfile != null &&
                runCatching { repo.profileYamlFile(activeProfile.id).isFile }.getOrDefault(false)
            val needsVpnPerm = settings.enableTun &&
                runCatching { VpnService.prepare(context) != null }.getOrDefault(false)

            val views = RemoteViews(context.packageName, R.layout.widget_qzyrium_vpn)

            val title = if (snap.state.isActive && snap.activeProfileName.isNotBlank()) {
                snap.activeProfileName
            } else {
                activeProfile?.name?.takeIf { it.isNotBlank() }
                    ?: snap.activeProfileName.ifBlank { locCtx.getString(R.string.app_name) }
            }
            val visual = when (snap.state) {
                VpnConnectionState.CONNECTED -> WidgetVisual(
                    statusText = locCtx.getString(R.string.vpn_status_connected),
                    statusColor = ContextCompat.getColor(context, R.color.widget_status_connected),
                    buttonText = locCtx.getString(R.string.action_disconnect),
                    buttonBg = R.drawable.bg_widget_button_active,
                    buttonTextColor = ContextCompat.getColor(context, R.color.widget_btn_active_text),
                )
                VpnConnectionState.CONNECTING -> WidgetVisual(
                    statusText = locCtx.getString(R.string.vpn_status_connecting),
                    statusColor = ContextCompat.getColor(context, R.color.widget_status_connecting),
                    buttonText = locCtx.getString(R.string.action_disconnect),
                    buttonBg = R.drawable.bg_widget_button_idle,
                    buttonTextColor = ContextCompat.getColor(context, R.color.widget_text_primary),
                )
                VpnConnectionState.ERROR -> WidgetVisual(
                    statusText = locCtx.getString(R.string.vpn_status_error),
                    statusColor = ContextCompat.getColor(context, R.color.widget_status_error),
                    buttonText = locCtx.getString(R.string.action_connect),
                    buttonBg = R.drawable.bg_widget_button_idle,
                    buttonTextColor = ContextCompat.getColor(context, R.color.widget_text_primary),
                )
                VpnConnectionState.DISCONNECTED -> WidgetVisual(
                    statusText = locCtx.getString(R.string.vpn_status_disconnected),
                    statusColor = ContextCompat.getColor(context, R.color.widget_status_disconnected),
                    buttonText = locCtx.getString(R.string.action_connect),
                    buttonBg = R.drawable.bg_widget_button_idle,
                    buttonTextColor = ContextCompat.getColor(context, R.color.widget_text_primary),
                )
            }

            views.setTextViewText(R.id.widget_title, title)
            views.setTextViewText(R.id.widget_status, visual.statusText)
            views.setTextColor(R.id.widget_status, visual.statusColor)
            views.setTextViewText(R.id.widget_toggle_btn, visual.buttonText)
            views.setTextColor(R.id.widget_toggle_btn, visual.buttonTextColor)
            views.setInt(R.id.widget_toggle_btn, "setBackgroundResource", visual.buttonBg)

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

            // When disconnected and user interaction is required (missing profile or VPN consent),
            // bind directly to an Activity PendingIntent so Android 14/15 BAL never blocks it.
            // Route auto-connect through the non-exported TileAutoConnectActivity trampoline.
            val actionPi = if (!snap.state.isActive && (!hasProfile || needsVpnPerm)) {
                val connectIntent = if (hasProfile) {
                    Intent(context, TileAutoConnectActivity::class.java).apply {
                        addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                    }
                } else {
                    Intent(context, MainActivity::class.java).apply {
                        addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP)
                    }
                }
                PendingIntent.getActivity(
                    context,
                    203,
                    connectIntent,
                    PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
                )
            } else {
                // Deliver toggle clicks only to our non-exported action receiver so external apps
                // cannot spoof broadcasts to toggle VPN state.
                val toggleIntent = Intent(context, QzyriumWidgetActionReceiver::class.java).apply {
                    action = ACTION_WIDGET_TOGGLE
                }
                PendingIntent.getBroadcast(
                    context,
                    202,
                    toggleIntent,
                    PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
                )
            }
            views.setOnClickPendingIntent(R.id.widget_toggle_btn, actionPi)
            return views
        }
    }

    private data class WidgetVisual(
        val statusText: String,
        val statusColor: Int,
        val buttonText: String,
        val buttonBg: Int,
        val buttonTextColor: Int,
    )

    override fun onUpdate(
        context: Context,
        appWidgetManager: AppWidgetManager,
        appWidgetIds: IntArray,
    ) {
        if (appWidgetIds.isEmpty()) return
        val appCtx = context.applicationContext
        val pending = goAsync()
        widgetScope.launch {
            try {
                val views = buildRemoteViews(appCtx)
                for (id in appWidgetIds) {
                    appWidgetManager.updateAppWidget(id, views)
                }
            } catch (t: Throwable) {
                Log.e(TAG, "Widget update failed", t)
            } finally {
                pending.finish()
            }
        }
    }
}

/**
 * Non-exported broadcast receiver executing widget toggle actions via our own [PendingIntent].
 */
class QzyriumWidgetActionReceiver : BroadcastReceiver() {
    companion object {
        private const val TAG = "QzyriumWidgetReceiver"
        private val actionInFlight = AtomicBoolean(false)
    }

    override fun onReceive(context: Context, intent: Intent?) {
        if (intent?.action != QzyriumAppWidgetProvider.ACTION_WIDGET_TOGGLE) return
        if (!actionInFlight.compareAndSet(false, true)) return

        val appCtx = context.applicationContext
        if (QzyriumVpnService.snapshot.value.state.isActive) {
            try {
                QzyriumVpnService.stopVpn(appCtx)
            } finally {
                actionInFlight.set(false)
            }
            return
        }

        val pending = goAsync()
        QzyriumAppWidgetProvider.widgetScope.launch {
            try {
                val repo = AppRepository(appCtx)
                val settings = repo.loadSettings()
                val hasProfile = repo.getActiveProfileWithYaml() != null
                val needsVpnPerm = settings.enableTun && VpnService.prepare(appCtx) != null
                if (!hasProfile || needsVpnPerm) {
                    QzyriumAppWidgetProvider.showConnectFallbackNotification(
                        appCtx,
                        hasProfile = hasProfile,
                        language = settings.language,
                    )
                } else {
                    val started = QzyriumVpnService.startVpn(appCtx)
                    if (!started) {
                        QzyriumAppWidgetProvider.showConnectFallbackNotification(
                            appCtx,
                            hasProfile = true,
                            language = settings.language,
                        )
                    }
                }
                QzyriumAppWidgetProvider.requestWidgetSync(appCtx)
            } catch (t: Throwable) {
                Log.e(TAG, "Widget toggle action failed", t)
                runCatching { QzyriumAppWidgetProvider.requestWidgetSync(appCtx) }
            } finally {
                actionInFlight.set(false)
                pending.finish()
            }
        }
    }
}
