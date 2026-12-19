package com.qzyrium.vpn

import android.app.Activity
import android.content.Intent
import android.os.Bundle

/**
 * Non-exported internal trampoline activity invoked exclusively by [com.qzyrium.vpn.vpn.QzyriumTileService]
 * to authorize one-shot VPN auto-connect in [MainActivity] without exposing an auto-connect
 * extra on the exported launcher/deep-link activity.
 */
class TileAutoConnectActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val launch = MainActivity.createInternalAutoConnectIntent(this).apply {
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
        }
        startActivity(launch)
        finish()
    }
}
