package com.qzyrium.vpn.ui

import androidx.lifecycle.viewModelScope
import com.qzyrium.vpn.NativeCore
import com.qzyrium.vpn.core.GeoDatabaseKind
import com.qzyrium.vpn.core.GeoDatabaseUpdater
import com.qzyrium.vpn.core.GeoUpdateResult
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.util.Locale

internal fun QzyriumViewModel.performRefreshGeoFileSizes() {
    viewModelScope.launch(Dispatchers.IO) {
        val sizes = GeoDatabaseUpdater.inspectGeoFileSizes(repository.runDir)
        _uiState.update { it.copy(geoFileSizes = sizes) }
    }
}

internal fun QzyriumViewModel.performUpdateGeoDatabase(kind: GeoDatabaseKind) {
    var acquired = false
    _uiState.update { cur ->
        if (kind in cur.geoUpdatingKinds) {
            acquired = false
            cur
        } else {
            acquired = true
            cur.copy(geoUpdatingKinds = cur.geoUpdatingKinds + kind)
        }
    }
    if (!acquired) return

    showToast(
        msg(
            "Загрузка ${kind.displayName}…",
            "Downloading ${kind.displayName}…",
        ),
    )

    viewModelScope.launch {
        try {
            val result = GeoDatabaseUpdater.update(
                kind = kind,
                runDir = repository.runDir,
                mirror = _uiState.value.settings.geoDownloadMirror,
                proxyPort = activeVpnMixedPort(),
            )
            val refreshedSizes = withContext(Dispatchers.IO) {
                GeoDatabaseUpdater.inspectGeoFileSizes(repository.runDir)
            }
            _uiState.update { cur ->
                cur.copy(
                    geoFileSizes = refreshedSizes,
                    geoUpdatingKinds = cur.geoUpdatingKinds - kind,
                )
            }
            when (result) {
                is GeoUpdateResult.Success -> {
                    val sizeText = formatGeoToastSize(result.bytesWritten, isRu())
                    showToast(
                        msg(
                            "Обновлено ${kind.displayName} ($sizeText)",
                            "Updated ${kind.displayName} ($sizeText)",
                        ),
                    )
                }
                is GeoUpdateResult.BlockedByPolicy -> {
                    val localizedReason = NativeCore.localizeCoreError(result.reason, isRu())
                    showToast(
                        msg(
                            "Обновление ${kind.displayName} заблокировано политикой безопасности: $localizedReason",
                            "Update of ${kind.displayName} blocked by security policy: $localizedReason",
                        ),
                    )
                }
                is GeoUpdateResult.Error -> {
                    val localizedReason = NativeCore.localizeCoreError(result.reason, isRu())
                    showToast(
                        msg(
                            "Ошибка обновления ${kind.displayName}: $localizedReason",
                            "Failed to update ${kind.displayName}: $localizedReason",
                        ),
                    )
                }
            }
        } catch (e: CancellationException) {
            _uiState.update { cur -> cur.copy(geoUpdatingKinds = cur.geoUpdatingKinds - kind) }
            throw e
        } finally {
            if (kind in _uiState.value.geoUpdatingKinds) {
                _uiState.update { cur -> cur.copy(geoUpdatingKinds = cur.geoUpdatingKinds - kind) }
            }
        }
    }
}

private fun formatGeoToastSize(bytes: Long, isRu: Boolean): String {
    if (bytes >= 1024L * 1024L) {
        val mb = bytes.toDouble() / (1024.0 * 1024.0)
        return String.format(Locale.US, "%.2f %s", mb, if (isRu) "МБ" else "MB")
    }
    val kb = (bytes / 1024L).coerceAtLeast(1L)
    return "$kb ${if (isRu) "КБ" else "KB"}"
}
