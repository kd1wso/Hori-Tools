package com.horitools.core.nativebridge

import java.io.Closeable
import java.io.File
import java.io.InputStream
import java.nio.file.Files
import java.util.UUID
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

sealed class MediaOperation(val outputExtension: String, val mimeType: String) {
    data class Audio(val settings: MediaBackend.AudioSettings) : MediaOperation(
        if (settings.format == MediaBackend.AudioFormat.ALAC) "m4a" else settings.format.wire,
        when (settings.format) {
            MediaBackend.AudioFormat.WAV -> "audio/wav"
            MediaBackend.AudioFormat.AIFF -> "audio/aiff"
            MediaBackend.AudioFormat.FLAC -> "audio/flac"
            MediaBackend.AudioFormat.AAC -> "audio/aac"
            else -> "audio/mp4"
        })
    data class Video(val settings: MediaBackend.VideoSettings) : MediaOperation("mp4", "video/mp4")
    data class Remux(val container: MediaBackend.Container) : MediaOperation(
        when (container) {
            MediaBackend.Container.MKV -> "mkv"
            MediaBackend.Container.TS -> "ts"
            else -> container.wire
        }, when (container) {
            MediaBackend.Container.MKV -> "video/x-matroska"
            MediaBackend.Container.MOV -> "video/quicktime"
            MediaBackend.Container.AVI -> "video/x-msvideo"
            MediaBackend.Container.WEBM -> "video/webm"
            MediaBackend.Container.TS -> "video/mp2t"
            else -> "video/mp4"
        })
    data object Thumbnail : MediaOperation("jpg", "image/jpeg")
    data object Inspect : MediaOperation("", "application/octet-stream")
}

enum class MediaBatchState { QUEUED, STAGING, RUNNING, SUCCEEDED, FAILED, CANCELLED }

data class MediaBatchItem(
    val id: String,
    val name: String,
    val operation: MediaOperation,
    val state: MediaBatchState = MediaBatchState.QUEUED,
    val progressPercent: Int = 0,
    val error: String? = null,
    val result: File? = null,
    val inspection: MediaBackend.Inspection? = null,
)

/** Operations block; cancel must be quick and safe concurrently with execute. The controller
 * serializes cancel/progress/close and never closes a job until execute has returned. */
interface MediaBatchJob : Closeable {
    val progressPercent: Int
    fun cancel()
    fun execute(input: File, output: File?, operation: MediaOperation): MediaBackend.Inspection?
}

fun interface MediaBatchBackend { fun newJob(): MediaBatchJob }

class JniMediaBatchBackend : MediaBatchBackend {
    override fun newJob(): MediaBatchJob = object : MediaBatchJob {
        private val job = MediaBackend.newJob()
        private val cancelled = java.util.concurrent.atomic.AtomicBoolean(false)
        override val progressPercent get() = job.progressPercent
        override fun cancel() { cancelled.set(true); job.cancel() }
        override fun close() = job.close()
        override fun execute(input: File, output: File?, operation: MediaOperation): MediaBackend.Inspection? {
            val inspection = job.inspect(input)
            check(!cancelled.get()) { "Media job cancelled" }
            when (operation) {
                is MediaOperation.Audio -> job.convertAudio(input, requireNotNull(output), operation.settings)
                is MediaOperation.Video -> job.transcodeVideo(input, requireNotNull(output), operation.settings)
                is MediaOperation.Remux -> job.remux(input, requireNotNull(output), operation.container)
                MediaOperation.Thumbnail -> job.thumbnail(input, requireNotNull(output))
                MediaOperation.Inspect -> Unit
            }
            return inspection
        }
    }
}

/** Sequential private-file queue. Source names are display-only, never filesystem paths.
 * Successful files stay available until explicit cancel(id) or close; cancelAll retains successes.
 * close only signals cancellation and schedules cleanup: awaitTermination must run off the UI thread.
 * Source stream factories run on the worker. A provider blocked in read must eventually return;
 * the queue checks cancellation between reads and always closes the stream it acquired.
 * privateRoot must be app-private and exclusively controlled by the app.
 */
class MediaBatchController(
    privateRoot: File,
    private val backend: MediaBatchBackend = JniMediaBatchBackend(),
) : Closeable {
    private class Entry(var item: MediaBatchItem, val openInput: () -> InputStream) {
        var cancelled = false
        var directory: File? = null
        var job: MediaBatchJob? = null
    }
    private val lock = Any()
    private val entries = linkedMapOf<String, Entry>()
    private var closed = false
    private val root: File
    private val worker = Executors.newSingleThreadExecutor { Thread(it, "media-batch-worker") }
    private val polling = Executors.newSingleThreadScheduledExecutor { Thread(it, "media-batch-progress") }
    private val mutableSnapshots = MutableStateFlow<List<MediaBatchItem>>(emptyList())
    val snapshots: StateFlow<List<MediaBatchItem>> = mutableSnapshots.asStateFlow()

    init {
        require(privateRoot.isDirectory || privateRoot.mkdirs()) { "Cannot create private media directory" }
        root = Files.createTempDirectory(privateRoot.toPath(), "batch-").toFile()
        polling.scheduleWithFixedDelay({ pollProgress() }, 0, 100, TimeUnit.MILLISECONDS)
    }

    fun enqueue(name: String, operation: MediaOperation, openInput: () -> InputStream): String = synchronized(lock) {
        check(!closed) { "Media queue is closed" }
        val id = UUID.randomUUID().toString()
        val entry = Entry(MediaBatchItem(id, name, operation), openInput)
        entries[id] = entry
        publish()
        worker.execute { process(entry) }
        id
    }

    /** May also retract a success. Export consumers should finish reading before cancelling it. */
    fun cancel(id: String) = synchronized(lock) {
        if (closed) return@synchronized
        entries[id]?.let { entry ->
            cancelEntry(entry)
            // Runs after the active native call, so deletion never races native output writes.
            worker.execute { synchronized(lock) { cleanup(entry); publish() } }
        }
        publish()
    }

    fun cancelAll() = synchronized(lock) {
        if (closed) return@synchronized
        entries.values.filter { !it.item.state.isTerminal() }.forEach { cancelEntry(it) }
        publish()
    }

    override fun close() = synchronized(lock) {
        if (closed) return@synchronized
        closed = true
        entries.values.forEach { cancelEntry(it) }
        publish()
        polling.shutdown()
        worker.execute {
            synchronized(lock) {
                entries.values.forEach { cleanup(it) }
                if (!root.deleteRecursively()) {
                    entries.values.forEach { it.item = it.item.copy(error = "Could not remove private media files") }
                }
                publish()
            }
        }
        worker.shutdown()
    }

    /** Call after close, from a background thread. Never interrupts or releases a running JNI job. */
    fun awaitTermination(timeout: Long, unit: TimeUnit): Boolean = worker.awaitTermination(timeout, unit)

    private fun MediaBatchState.isTerminal() = this == MediaBatchState.SUCCEEDED ||
        this == MediaBatchState.FAILED || this == MediaBatchState.CANCELLED

    private fun cancelEntry(entry: Entry) {
        entry.cancelled = true
        // This lock protects handle lifetime, but execute never holds it. JNI cancel therefore
        // reaches the native flag immediately even while the worker is blocked inside FFmpeg.
        runCatching { entry.job?.cancel() }
        entry.item = entry.item.copy(state = MediaBatchState.CANCELLED, result = null, inspection = null)
    }

    private fun publish() { mutableSnapshots.value = entries.values.map { it.item } }
    private fun checkCancelled(entry: Entry) = synchronized(lock) {
        if (entry.cancelled) throw BatchCancelled()
    }
    private class BatchCancelled : RuntimeException()

    private fun pollProgress() = synchronized(lock) {
        entries.values.firstOrNull { it.item.state == MediaBatchState.RUNNING }?.let { entry ->
            runCatching { entry.job?.progressPercent }.getOrNull()?.let { progress ->
                entry.item = entry.item.copy(progressPercent = maxOf(entry.item.progressPercent, progress.coerceIn(0, 99)))
                publish()
            }
        }
    }

    private fun process(entry: Entry) {
        var inspection: MediaBackend.Inspection? = null
        var output: File? = null
        var failure: Throwable? = null
        try {
            synchronized(lock) {
                checkCancelled(entry)
                entry.item = entry.item.copy(state = MediaBatchState.STAGING)
                publish()
            }
            val directory = Files.createTempDirectory(root.toPath(), "item-").toFile()
            entry.directory = directory
            val input = File(directory, "input")
            check(input.createNewFile()) { "Staged input already exists" }
            entry.openInput().use { source ->
                input.outputStream().use { target ->
                    val buffer = ByteArray(64 * 1024)
                    var total = 0L
                    while (true) {
                        checkCancelled(entry)
                        val count = source.read(buffer)
                        checkCancelled(entry)
                        if (count < 0) break
                        total += count
                        require(total <= 512L * 1024 * 1024) { "Media input exceeds 512 MiB limit" }
                        target.write(buffer, 0, count)
                    }
                }
            }
            checkCancelled(entry)
            if (entry.item.operation != MediaOperation.Inspect) {
                output = File(directory, "output.${entry.item.operation.outputExtension}")
                check(!output.exists()) { "Output already exists" }
            }
            synchronized(lock) {
                checkCancelled(entry)
                entry.job = backend.newJob()
                entry.item = entry.item.copy(state = MediaBatchState.RUNNING)
                publish()
            }
            inspection = requireNotNull(entry.job).execute(input, output, entry.item.operation)
            checkCancelled(entry)
            if (output != null) check(output.isFile && output.length() > 0) { "Media backend produced no output" }
            check(input.delete()) { "Cannot remove staged input" }
        } catch (error: Throwable) {
            failure = error
        } finally {
            synchronized(lock) {
                try {
                    entry.job?.close()
                } catch (error: Throwable) {
                    if (failure == null) failure = error
                } finally {
                    entry.job = null
                }
                // Cancellation and publication share the same lock: cancellation cannot leave
                // an untracked output or resurrect a result after a cancellation snapshot.
                if (entry.cancelled || failure != null) {
                    val cleanupError = cleanup(entry)
                    entry.item = entry.item.copy(
                        state = if (entry.cancelled) MediaBatchState.CANCELLED else MediaBatchState.FAILED,
                        error = listOfNotNull(
                            if (entry.cancelled) null else failure?.message ?: failure?.javaClass?.simpleName,
                            cleanupError,
                        ).takeIf { it.isNotEmpty() }?.joinToString("; "),
                        result = null, inspection = null,
                    )
                } else {
                    if (output == null) cleanup(entry)
                    entry.item = entry.item.copy(state = MediaBatchState.SUCCEEDED,
                        progressPercent = 100, result = output, inspection = inspection)
                }
                publish()
            }
        }
    }

    private fun cleanup(entry: Entry): String? {
        val directory = entry.directory ?: return null
        if (runCatching { directory.deleteRecursively() }.getOrDefault(false)) return null
        val message = "Could not remove private media files"
        entry.item = entry.item.copy(error = message)
        return message
    }
}
