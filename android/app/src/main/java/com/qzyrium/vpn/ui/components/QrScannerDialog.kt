package com.qzyrium.vpn.ui.components

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.provider.Settings
import android.util.Size
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.Preview
import androidx.camera.core.resolutionselector.ResolutionSelector
import androidx.camera.core.resolutionselector.ResolutionStrategy
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.google.zxing.BarcodeFormat
import com.google.zxing.BinaryBitmap
import com.google.zxing.DecodeHintType
import com.google.zxing.MultiFormatReader
import com.google.zxing.PlanarYUVLuminanceSource
import com.google.zxing.common.HybridBinarizer
import com.qzyrium.vpn.ui.theme.LocalQzyriumColors
import com.qzyrium.vpn.ui.theme.tr
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicReference

/**
 * Pure open-source CameraX + ZXing QR Code scanner dialog for phones & tablets.
 * Supports subscription URLs, share URIs (vless/ss/vmess/hy2), clash:// deep links,
 * and Android TV LAN Web Import QR codes.
 */
@Composable
fun QrScannerDialog(
    onScanned: (String) -> Unit,
    onDismiss: () -> Unit,
) {
    val context = LocalContext.current
    val lifecycleOwner = LocalLifecycleOwner.current
    val c = LocalQzyriumColors.current
    val currentOnScanned by rememberUpdatedState(onScanned)

    var hasCameraPermission by remember {
        mutableStateOf(
            ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) ==
                PackageManager.PERMISSION_GRANTED,
        )
    }
    var cameraError by remember { mutableStateOf<String?>(null) }

    val permissionLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) { granted ->
        hasCameraPermission = granted
        if (granted) cameraError = null
    }

    LaunchedEffect(Unit) {
        if (!hasCameraPermission) {
            permissionLauncher.launch(Manifest.permission.CAMERA)
        }
    }

    // Re-check Camera permission automatically when returning from Android App Settings
    DisposableEffect(lifecycleOwner) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_RESUME) {
                val granted = ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) ==
                    PackageManager.PERMISSION_GRANTED
                hasCameraPermission = granted
                if (granted) cameraError = null
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose { lifecycleOwner.lifecycle.removeObserver(observer) }
    }

    val analyzerExecutor = remember { Executors.newSingleThreadExecutor() }
    val delivered = remember { AtomicBoolean(false) }
    val disposed = remember { AtomicBoolean(false) }
    val boundProvider = remember { AtomicReference<ProcessCameraProvider?>(null) }

    DisposableEffect(Unit) {
        onDispose {
            disposed.set(true)
            analyzerExecutor.shutdown()
        }
    }

    QzyriumModalDialog(
        title = tr("Сканировать QR-код", "Scan QR Code"),
        onDismiss = onDismiss,
    ) {
        Column(
            modifier = Modifier.fillMaxWidth(),
            verticalArrangement = Arrangement.spacedBy(10.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            if (!hasCameraPermission) {
                Text(
                    text = tr(
                        "Для сканирования QR-кода подписки требуется доступ к камере.",
                        "Camera permission is required to scan a subscription QR code.",
                    ),
                    fontSize = 15.sp,
                    color = c.mutedForeground,
                )
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    QzyriumFocusableChip(
                        label = tr("Разрешить камеру", "Grant Camera"),
                        active = true,
                        onClick = { permissionLauncher.launch(Manifest.permission.CAMERA) },
                    )
                    QzyriumFocusableChip(
                        label = tr("Настройки", "App Settings"),
                        active = false,
                        onClick = {
                            runCatching {
                                context.startActivity(
                                    Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS).apply {
                                        data = Uri.fromParts("package", context.packageName, null)
                                    },
                                )
                            }
                        },
                    )
                }
            } else if (cameraError != null) {
                Text(
                    text = cameraError.orEmpty(),
                    fontSize = 15.sp,
                    color = c.destructive,
                )
                QzyriumFocusableChip(
                    label = tr("Повторить", "Retry"),
                    active = true,
                    onClick = {
                        delivered.set(false)
                        cameraError = null
                    },
                )
            } else {
                DisposableEffect(lifecycleOwner) {
                    onDispose {
                        runCatching { boundProvider.getAndSet(null)?.unbindAll() }
                    }
                }
                val unavailableMsg = tr(
                    "Не удалось открыть камеру на этом устройстве.",
                    "Could not open a camera on this device.",
                )
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(280.dp)
                        .clip(RoundedCornerShape(14.dp)),
                    contentAlignment = Alignment.Center,
                ) {
                    AndroidView(
                        modifier = Modifier.fillMaxSize(),
                        factory = { ctx ->
                            val previewView = PreviewView(ctx)
                            val cameraProviderFuture = ProcessCameraProvider.getInstance(ctx)
                            val reader = MultiFormatReader().apply {
                                setHints(
                                    mapOf(
                                        DecodeHintType.POSSIBLE_FORMATS to listOf(BarcodeFormat.QR_CODE),
                                    ),
                                )
                            }
                            var yPlaneReusable = ByteArray(0)

                            cameraProviderFuture.addListener(
                                {
                                    if (disposed.get()) return@addListener
                                    runCatching {
                                        val provider = cameraProviderFuture.get()
                                        if (disposed.get()) return@runCatching
                                        val selector = when {
                                            provider.hasCamera(CameraSelector.DEFAULT_BACK_CAMERA) ->
                                                CameraSelector.DEFAULT_BACK_CAMERA
                                            provider.hasCamera(CameraSelector.DEFAULT_FRONT_CAMERA) ->
                                                CameraSelector.DEFAULT_FRONT_CAMERA
                                            else -> error("No camera available")
                                        }
                                        val preview = Preview.Builder().build().also {
                                            it.surfaceProvider = previewView.surfaceProvider
                                        }
                                        val resolutionSelector = ResolutionSelector.Builder()
                                            .setResolutionStrategy(
                                                ResolutionStrategy(
                                                    Size(1280, 720),
                                                    ResolutionStrategy.FALLBACK_RULE_CLOSEST_HIGHER_THEN_LOWER,
                                                ),
                                            )
                                            .build()
                                        val analysis = ImageAnalysis.Builder()
                                            .setResolutionSelector(resolutionSelector)
                                            .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
                                            .build()
                                        analysis.setAnalyzer(analyzerExecutor) { imageProxy ->
                                            try {
                                                if (delivered.get() || disposed.get()) return@setAnalyzer
                                                val plane = imageProxy.planes.firstOrNull() ?: return@setAnalyzer
                                                val width = imageProxy.width
                                                val height = imageProxy.height
                                                if (width <= 0 || height <= 0) return@setAnalyzer

                                                val needed = width * height
                                                if (yPlaneReusable.size < needed) {
                                                    yPlaneReusable = ByteArray(needed)
                                                }
                                                val buffer = plane.buffer
                                                val rowStride = plane.rowStride
                                                val pixelStride = plane.pixelStride
                                                if (rowStride == width && pixelStride == 1 && buffer.remaining() >= needed) {
                                                    buffer.get(yPlaneReusable, 0, needed)
                                                } else {
                                                    // Copy row-by-row safely handling trailing stride padding on the last row.
                                                    val limit = buffer.limit()
                                                    for (row in 0 until height) {
                                                        val rowStart = row * rowStride
                                                        if (rowStart !in 0 until limit) break
                                                        if (pixelStride == 1) {
                                                            val available = (limit - rowStart).coerceIn(0, width)
                                                            if (available > 0) {
                                                                buffer.position(rowStart)
                                                                buffer.get(yPlaneReusable, row * width, available)
                                                            }
                                                        } else {
                                                            for (col in 0 until width) {
                                                                val pos = rowStart + col * pixelStride
                                                                if (pos in 0 until limit) {
                                                                    yPlaneReusable[row * width + col] = buffer.get(pos)
                                                                }
                                                            }
                                                        }
                                                    }
                                                }

                                                val source = PlanarYUVLuminanceSource(
                                                    yPlaneReusable,
                                                    width,
                                                    height,
                                                    0,
                                                    0,
                                                    width,
                                                    height,
                                                    false,
                                                )
                                                val bitmap = BinaryBitmap(HybridBinarizer(source))
                                                val result = runCatching { reader.decodeWithState(bitmap) }.getOrNull()
                                                reader.reset()
                                                val text = result?.text?.trim()
                                                if (!text.isNullOrBlank() && delivered.compareAndSet(false, true)) {
                                                    ContextCompat.getMainExecutor(ctx).execute {
                                                        if (!disposed.get()) {
                                                            currentOnScanned(text)
                                                        }
                                                    }
                                                }
                                            } catch (_: Throwable) {
                                                runCatching { reader.reset() }
                                            } finally {
                                                imageProxy.close()
                                            }
                                        }
                                        provider.unbindAll()
                                        provider.bindToLifecycle(
                                            lifecycleOwner,
                                            selector,
                                            preview,
                                            analysis,
                                        )
                                        boundProvider.set(provider)
                                    }.onFailure {
                                        if (!disposed.get()) {
                                            cameraError = unavailableMsg
                                        }
                                    }
                                },
                                ContextCompat.getMainExecutor(ctx),
                            )
                            previewView
                        },
                    )
                    // Visual target reticle
                    Box(
                        modifier = Modifier
                            .size(180.dp)
                            .border(2.5.dp, c.primary, RoundedCornerShape(16.dp)),
                    )
                }
                Text(
                    text = tr(
                        "Наведите камеру на QR-код подписки, URI-ссылки или экран Android TV.",
                        "Point the camera at a subscription QR, proxy URI, or Android TV screen.",
                    ),
                    fontSize = 14.sp,
                    color = c.mutedForeground,
                )
            }
        }
    }
}
