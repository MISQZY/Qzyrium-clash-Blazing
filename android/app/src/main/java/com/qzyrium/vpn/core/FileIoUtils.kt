package com.qzyrium.vpn.core

import android.content.ContentResolver
import android.net.Uri
import android.os.Build
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import java.nio.file.Files
import java.nio.file.StandardCopyOption

/**
 * Shared atomic file replacement and size-bounded stream/URI I/O helpers.
 */
object FileIoUtils {
    private const val COPY_BUFFER_SIZE = 16 * 1024

    fun replaceAtomically(
        tmp: File,
        dest: File,
        allowCopyFallback: Boolean = false,
    ) {
        if (tmp.renameTo(dest)) return
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val moved = runCatching {
                Files.move(
                    tmp.toPath(),
                    dest.toPath(),
                    StandardCopyOption.REPLACE_EXISTING,
                    StandardCopyOption.ATOMIC_MOVE,
                )
                true
            }.getOrDefault(false)
            if (moved) return
        }
        if (tmp.renameTo(dest)) return
        if (allowCopyFallback) {
            tmp.copyTo(dest, overwrite = true)
            tmp.delete()
            return
        }
        throw IOException("Failed to atomically replace ${dest.name}")
    }

    fun writeAtomic(
        target: File,
        syncFd: Boolean = false,
        allowCopyFallback: Boolean = false,
        writer: (OutputStream) -> Unit,
    ) {
        val parent = target.parentFile ?: error("Missing parent dir for ${target.path}")
        parent.mkdirs()
        val tmp = File.createTempFile("${target.name}-", ".tmp", parent)
        try {
            FileOutputStream(tmp).use { fos ->
                writer(fos)
                fos.flush()
                if (syncFd) {
                    runCatching { fos.fd.sync() }
                }
            }
            replaceAtomically(tmp, target, allowCopyFallback = allowCopyFallback)
        } catch (t: Throwable) {
            tmp.delete()
            throw t
        }
    }

    fun writeTextAtomic(
        target: File,
        content: String,
        syncFd: Boolean = false,
        allowCopyFallback: Boolean = false,
    ) {
        writeAtomic(target, syncFd = syncFd, allowCopyFallback = allowCopyFallback) { out ->
            out.write(content.toByteArray(Charsets.UTF_8))
        }
    }

    fun copyBounded(
        input: InputStream,
        output: OutputStream,
        maxBytes: Long,
        limitErrorMessage: (() -> String)? = null,
    ): Long {
        var total = 0L
        val buf = ByteArray(COPY_BUFFER_SIZE)
        while (true) {
            val n = input.read(buf)
            if (n < 0) break
            if (n == 0) continue
            total += n
            if (total > maxBytes) {
                throw IllegalArgumentException(
                    limitErrorMessage?.invoke()
                        ?: "Response exceeds ${maxBytes / (1024 * 1024)} MiB limit",
                )
            }
            output.write(buf, 0, n)
        }
        return total
    }

    fun readBytesBounded(
        input: InputStream,
        maxBytes: Long,
        limitErrorMessage: (() -> String)? = null,
    ): ByteArray {
        val out = ByteArrayOutputStream()
        copyBounded(input, out, maxBytes, limitErrorMessage)
        return out.toByteArray()
    }

    fun readUriUtf8Bounded(
        contentResolver: ContentResolver,
        uri: Uri,
        maxBytes: Long,
        limitErrorMessage: (() -> String)? = null,
    ): String? {
        return contentResolver.openInputStream(uri)?.use { input ->
            readBytesBounded(input, maxBytes, limitErrorMessage).toString(Charsets.UTF_8)
        }
    }
}
