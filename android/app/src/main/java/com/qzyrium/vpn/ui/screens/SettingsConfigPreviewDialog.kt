package com.qzyrium.vpn.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.ContentCopy
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.os.Build
import android.os.PersistableBundle
import com.qzyrium.vpn.NativeCore
import com.qzyrium.vpn.ui.components.QzyriumFocusableChip
import com.qzyrium.vpn.ui.components.QzyriumModalDialog
import com.qzyrium.vpn.ui.components.tvFocusableListRow
import com.qzyrium.vpn.ui.theme.LocalDeviceClass
import com.qzyrium.vpn.ui.theme.LocalIsRussian
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.tonalWellBg
import com.qzyrium.vpn.ui.theme.UiDeviceClass
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import com.qzyrium.vpn.R
import com.qzyrium.vpn.ui.theme.resStr
import com.qzyrium.vpn.ui.theme.resPlural

@Composable
internal fun RenderedConfigPreviewDialog(
    onLoadConfig: suspend () -> Result<String>,
    onDismiss: () -> Unit,
) {
    val c = LocalQzyriumColors.current
    val isTv = LocalDeviceClass.current == UiDeviceClass.TV
    val isRu = LocalIsRussian.current
    val fallbackRenderError = resStr(R.string.settings_config_preview_failed_to_render_configuration)
    val context = LocalContext.current
    var loading by remember { mutableStateOf(true) }
    var yamlText by remember { mutableStateOf<String?>(null) }
    var yamlChunks by remember { mutableStateOf<List<String>>(emptyList()) }
    var lineCount by remember { mutableIntStateOf(0) }
    var errorText by remember { mutableStateOf<String?>(null) }
    var copied by remember { mutableStateOf(false) }

    LaunchedEffect(isTv, isRu) {
        loading = true
        onLoadConfig()
            .onSuccess { yaml ->
                val chunkSize = if (isTv) 10 else 20
                val (count, chunks) = withContext(Dispatchers.Default) {
                    val lines = yaml.lines()
                    lines.size to lines.chunked(chunkSize).map { it.joinToString("\n") }
                }
                yamlText = yaml
                lineCount = count
                yamlChunks = chunks
                errorText = null
            }
            .onFailure { err ->
                yamlText = null
                lineCount = 0
                yamlChunks = emptyList()
                val msg = err.message?.takeIf { it.isNotBlank() }
                errorText = if (msg != null) {
                    NativeCore.localizeCoreError(msg, isRu)
                } else {
                    fallbackRenderError
                }
            }
        loading = false
    }

    QzyriumModalDialog(
        title = resStr(R.string.settings_config_preview_rendered_config_preview),
        onDismiss = onDismiss,
        maxWidth = 580.dp,
        scrollable = false,
    ) {
        when {
            loading -> {
                Text(
                    text = resStr(R.string.settings_config_preview_rendering_active_configuration),
                    fontSize = 14.sp,
                    color = c.mutedForeground,
                )
            }
            errorText != null -> {
                Text(
                    text = errorText!!,
                    fontSize = 14.sp,
                    color = c.destructive,
                )
            }
            else -> {
                val rendered = yamlText.orEmpty()
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = resPlural(R.plurals.settings_config_preview_lines_count, lineCount, lineCount),
                        fontSize = 12.sp,
                        fontFamily = FontFamily.Monospace,
                        color = c.mutedForeground,
                    )
                    QzyriumFocusableChip(
                        label = if (copied) resStr(R.string.common_copied) else resStr(R.string.settings_config_preview_copy_yaml),
                        icon = Icons.Rounded.ContentCopy,
                        active = copied,
                        onClick = {
                            val cm = context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
                            if (cm != null) {
                                val clip = ClipData.newPlainText("Mihomo config", rendered)
                                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                                    clip.description.extras = PersistableBundle().apply {
                                        putBoolean(ClipDescription.EXTRA_IS_SENSITIVE, true)
                                    }
                                }
                                cm.setPrimaryClip(clip)
                                copied = true
                            }
                        },
                    )
                }
                val previewList: @Composable () -> Unit = {
                    LazyColumn(
                        modifier = Modifier
                            .fillMaxWidth()
                            .heightIn(min = 160.dp, max = 380.dp)
                            .clip(RoundedCornerShape(10.dp))
                            .background(tonalWellBg(c)),
                        contentPadding = PaddingValues(vertical = 8.dp, horizontal = 6.dp),
                        verticalArrangement = Arrangement.spacedBy(2.dp),
                    ) {
                        itemsIndexed(
                            items = yamlChunks,
                            key = { idx, _ -> idx },
                            contentType = { _, _ -> "yaml-chunk" },
                        ) { _, chunk ->
                            Text(
                                text = chunk,
                                fontSize = 12.sp,
                                lineHeight = 16.sp,
                                fontFamily = FontFamily.Monospace,
                                color = c.foreground,
                                modifier = Modifier
                                    .tvFocusableListRow(
                                        focusableWhenReadOnly = isTv,
                                        cornerRadius = 6.dp,
                                        surfaceColor = c.popover,
                                        focusedBorderWidth = 1.5.dp,
                                    )
                                    .padding(horizontal = 6.dp, vertical = 2.dp),
                            )
                        }
                    }
                }
                if (isTv) {
                    previewList()
                } else {
                    SelectionContainer { previewList() }
                }
            }
        }
    }
}
