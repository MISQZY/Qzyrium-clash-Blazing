package com.qzyrium.vpn.vpn

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.content.res.Configuration
import android.os.Build
import android.util.Log
import androidx.annotation.StringRes
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import com.qzyrium.vpn.MainActivity
import com.qzyrium.vpn.R
import com.qzyrium.vpn.core.AppConstants
import com.qzyrium.vpn.data.RoutingMode
import java.util.Locale

internal fun localizedContext(context: Context, language: String): Context {
    val lang = language.trim().lowercase(Locale.US)
    if (lang != "ru" && lang != "en") return context
    val config = Configuration(context.resources.configuration).apply {
        setLocale(Locale.forLanguageTag(lang))
    }
    return runCatching { context.createConfigurationContext(config) }.getOrDefault(context)
}

/**
 * Manages the foreground service notification channel, PendingIntents, and debounced status updates
 * for [QzyriumVpnService].
 */
internal class VpnNotificationHelper(
    private val service: QzyriumVpnService,
) {
    companion object {
        private const val TAG = "QzyriumVpnService"
        private const val NOTIFICATION_ID = 1042
    }

    internal val openAppPendingIntent: PendingIntent = PendingIntent.getActivity(
        service,
        0,
        Intent(service, MainActivity::class.java).apply {
            addFlags(
                Intent.FLAG_ACTIVITY_NEW_TASK or
                    Intent.FLAG_ACTIVITY_CLEAR_TOP or
                    Intent.FLAG_ACTIVITY_SINGLE_TOP,
            )
        },
        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
    )

    private val stopVpnPendingIntent: PendingIntent = PendingIntent.getService(
        service,
        1,
        Intent(service, QzyriumVpnService::class.java).setAction(QzyriumVpnService.ACTION_STOP),
        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
    )

    @Volatile
    private var lastNotificationTitle: String = ""

    @Volatile
    private var lastNotificationDetail: String = ""

    @Volatile
    private var currentLanguage: String = ""

    fun setLanguage(language: String) {
        val normalized = language.trim().lowercase(Locale.US)
        if (normalized != currentLanguage) {
            currentLanguage = normalized
            lastNotificationTitle = ""
            lastNotificationDetail = ""
        }
    }

    private fun localized(): Context = localizedContext(service, currentLanguage)

    fun getString(@StringRes resId: Int): String = localized().getString(resId)

    fun getString(@StringRes resId: Int, vararg formatArgs: Any): String =
        localized().getString(resId, *formatArgs)

    fun createChannel() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val nm = service.getSystemService(NotificationManager::class.java) ?: return
            val ctx = localized()
            val channel = NotificationChannel(
                AppConstants.VPN_NOTIFICATION_CHANNEL_ID,
                ctx.getString(R.string.vpn_channel_name),
                NotificationManager.IMPORTANCE_LOW,
            ).apply {
                description = ctx.getString(R.string.vpn_channel_desc)
                setShowBadge(false)
            }
            nm.createNotificationChannel(channel)
        }
    }

    fun build(title: String, detail: String): Notification {
        val ctx = localized()
        return NotificationCompat.Builder(service, AppConstants.VPN_NOTIFICATION_CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_vpn_tile)
            .setContentTitle(title)
            .setContentText(detail.ifBlank { ctx.getString(R.string.app_name) })
            .setCategory(NotificationCompat.CATEGORY_SERVICE)
            .setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_IMMEDIATE)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setContentIntent(openAppPendingIntent)
            .addAction(0, ctx.getString(R.string.action_disconnect), stopVpnPendingIntent)
            .build()
    }

    fun enterForeground(title: String, detail: String): Boolean {
        val notification = build(title, detail)
        val fgType = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE
        } else {
            0
        }
        return runCatching {
            ServiceCompat.startForeground(service, NOTIFICATION_ID, notification, fgType)
            true
        }.onFailure {
            Log.e(TAG, "startForeground failed: ${it.message}")
        }.getOrDefault(false)
    }

    fun update(title: String, detail: String, force: Boolean = false) {
        if (!force && title == lastNotificationTitle && detail == lastNotificationDetail) return
        lastNotificationTitle = title
        lastNotificationDetail = detail
        val nm = service.getSystemService(NotificationManager::class.java) ?: return
        runCatching { nm.notify(NOTIFICATION_ID, build(title, detail)) }
    }

    fun updateConnected(
        profileName: String,
        mode: RoutingMode,
        enableTun: Boolean,
        mixedPort: Int,
    ) {
        val ctx = localized()
        val modeDetail = if (enableTun) {
            "TUN · ${mode.wireValue.uppercase(Locale.US)}"
        } else {
            ctx.getString(R.string.vpn_notif_proxy_port, mixedPort)
        }
        update(
            title = "${ctx.getString(R.string.vpn_status_connected)} · $profileName",
            detail = modeDetail,
            force = true,
        )
    }

    fun resetCache() {
        lastNotificationTitle = ""
        lastNotificationDetail = ""
    }
}
