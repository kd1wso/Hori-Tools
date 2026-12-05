package com.horitools.core.nativebridge

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import org.json.JSONObject
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException

internal object NativeBindings {
    init { System.loadLibrary("hori_jni") }
    external fun engineInfo(): String
    external fun createJob(): Long
    external fun convert(handle: Long, request: String, callback: NativeProgressCallback): String
    external fun cancel(handle: Long)
    external fun release(handle: Long)
}

/** JNI borrows this object only for the synchronous convert call. */
internal class NativeProgressCallback(private val listener: (ConversionProgress) -> Unit) {
    @Suppress("unused")
    fun onProgress(json: String) = listener(ConversionProgress.decode(JSONObject(json)))
}

/** Thread safe; initialize before converting. Each instance owns only its own jobs. */
class NativeBridge {
    private val lock = Any()
    private var initialized = false
    private val jobs = mutableMapOf<Long, CompletableDeferred<Unit>>()

    /** Idempotent while open. A closing instance can reopen once every old job is released. */
    suspend fun initialize(): EngineCapabilities = withContext(Dispatchers.IO) {
        synchronized(lock) {
            check(initialized || jobs.isEmpty()) { "Shutdown is still draining jobs" }
            val info = EngineCapabilities.decode(JSONObject(NativeBindings.engineInfo()))
            check(info.protocolVersion == 1) { "Unsupported native protocol ${info.protocolVersion}" }
            initialized = true
            info
        }
    }

    /** Compatibility entry for the existing activity. Prefer initialize for typed capabilities. */
    fun engineInfo(): String = try {
        NativeBindings.engineInfo()
    } catch (_: LinkageError) {
        "Native engine unavailable"
    } catch (_: RuntimeException) {
        "Native engine initialization failed"
    }

    /**
     * Runs blocking JNI on IO. Progress is synchronous on that worker; keep listeners short.
     * Cancellation signals the native token immediately, then native cleanup finishes on IO.
     * Cancellation can race with final publication: inspect the destination before retrying.
     */
    suspend fun convert(
        request: ConversionRequest,
        onProgress: (ConversionProgress) -> Unit = {},
    ): ConversionOutcome = withContext(Dispatchers.IO) {
        val done = CompletableDeferred<Unit>()
        val handle = synchronized(lock) {
            check(initialized) { "Call initialize before convert" }
            NativeBindings.createJob().also { jobs[it] = done }
        }
        try {
            suspendCancellableCoroutine { continuation ->
                continuation.invokeOnCancellation { NativeBindings.cancel(handle) }
                try {
                    val json = NativeBindings.convert(handle, request.encode(), NativeProgressCallback(onProgress))
                    continuation.resume(ConversionOutcome.decode(JSONObject(json)))
                } catch (failure: Throwable) {
                    continuation.resumeWithException(failure)
                }
            }
        } finally {
            try {
                NativeBindings.release(handle)
            } finally {
                synchronized(lock) { jobs.remove(handle) }
                done.complete(Unit)
            }
        }
    }

    /** Stops admission, cancels this instance's jobs and waits for release, even if caller cancels. */
    suspend fun shutdown(): Unit = withContext(NonCancellable + Dispatchers.IO) {
        val pending = synchronized(lock) {
            initialized = false
            jobs.map { (handle, done) ->
                NativeBindings.cancel(handle)
                done
            }
        }
        pending.forEach { it.await() }
    }
}
