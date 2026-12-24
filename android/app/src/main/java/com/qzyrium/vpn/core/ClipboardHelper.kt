package com.qzyrium.vpn.core

import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.os.Build
import android.os.PersistableBundle

internal object ClipboardHelper {
    fun copyText(
        context: Context,
        text: String,
        label: String = "Qzyrium",
        sensitive: Boolean = false,
    ): Boolean {
        val cm = context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager ?: return false
        val clip = ClipData.newPlainText(label, text)
        if (sensitive) {
            val extraKey = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                ClipDescription.EXTRA_IS_SENSITIVE
            } else {
                "android.content.extra.IS_SENSITIVE"
            }
            clip.description.extras = PersistableBundle().apply {
                putBoolean(extraKey, true)
            }
        }
        return runCatching {
            cm.setPrimaryClip(clip)
            true
        }.getOrDefault(false)
    }
}
