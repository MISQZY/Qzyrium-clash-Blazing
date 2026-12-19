package com.qzyrium.vpn.core

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.suspendCancellableCoroutine
import okhttp3.Call
import okhttp3.Callback
import okhttp3.Response
import java.io.IOException
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException

/**
 * Like Kotlin's [runCatching], but always rethrows [CancellationException] so structured
 * coroutine cancellation is never accidentally swallowed inside `suspend` blocks.
 */
inline fun <T> runCatchingCancellable(block: () -> T): Result<T> = try {
    Result.success(block())
} catch (e: CancellationException) {
    throw e
} catch (t: Throwable) {
    Result.failure(t)
}

/**
 * Awaits an OkHttp [Call] cooperatively with Kotlin coroutine cancellation.
 * Cancelling the calling coroutine immediately cancels the underlying socket/call
 * instead of blocking an IO thread until socket timeout expires.
 */
suspend fun Call.awaitResponse(): Response = suspendCancellableCoroutine { cont ->
    cont.invokeOnCancellation {
        runCatching { cancel() }
    }
    enqueue(object : Callback {
        override fun onResponse(call: Call, response: Response) {
            if (cont.isActive) {
                cont.resume(response) { _, value, _ ->
                    runCatching { value.close() }
                }
            } else {
                runCatching { response.close() }
            }
        }

        override fun onFailure(call: Call, e: IOException) {
            if (cont.isActive) {
                cont.resumeWithException(e)
            }
        }
    })
}
