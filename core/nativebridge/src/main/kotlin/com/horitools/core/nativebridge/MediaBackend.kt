package com.horitools.core.nativebridge

import java.io.Closeable
import java.io.File
import java.util.concurrent.atomic.AtomicBoolean
import org.json.JSONObject

/** In-process FFmpeg. Stage 6/7 API is separate from the deterministic byte engine.
 * Call blocking operations on Dispatchers.IO. Inputs/outputs must be staged in app-private storage.
 * SAF callers copy their URI into a private file first, then export only successful results.
 */
object MediaBackend {
    enum class AudioFormat(val wire: String, val lossy: Boolean) {
        WAV("wav", false), AIFF("aiff", false), FLAC("flac", false),
        AAC("aac", true), M4A("m4a", true), ALAC("alac", false),
    }
    enum class Container(val wire: String) {
        MP4("mp4"), MKV("matroska"), MOV("mov"), AVI("avi"), WEBM("webm"), TS("mpegts"),
    }
    enum class Quality(val bitrate: Int) { COMPACT(96000), STANDARD(192000), HIGH(320000) }
    data class AudioSettings(
        val format: AudioFormat,
        val sampleRate: Int = 48000,
        val channels: Int = 2,
        val bitrate: Int = Quality.STANDARD.bitrate,
        /** -1 accepts a single audio stream; multiple audio streams require an explicit index. */
        val streamIndex: Int = -1,
        /** Required for AAC/M4A. UI must display these selected settings before opting in. */
        val acceptLossy: Boolean = false,
    ) {
        init {
            require(sampleRate in setOf(8000, 16000, 22050, 32000, 44100, 48000, 96000))
            require(channels in 1..2 && bitrate in 32000..320000 && streamIndex >= -1)
            require(!format.lossy || acceptLossy) { "Explicit lossy output consent is required" }
        }
        /** Container overhead and variable bitrate make this approximate. */
        fun estimatedBytes(durationUs: Long): Long? {
            if (durationUs < 0 || format == AudioFormat.FLAC || format == AudioFormat.ALAC) return null
            val bits = if (format == AudioFormat.WAV || format == AudioFormat.AIFF) sampleRate * channels * 16 else bitrate
            return durationUs / 1000 * bits / 8000
        }
    }
    /** Software MPEG-4 video in MP4; all compatible audio streams are copied unchanged. */
    data class VideoSettings(
        val width: Int,
        val height: Int,
        val bitrate: Int = 2_000_000,
        val fps: Int = 30,
        /** UI must display the selected settings before explicitly accepting lossy encoding. */
        val acceptLossy: Boolean = false,
    ) {
        init {
            require(width in 2..1920 && width % 2 == 0) { "Width must be even and in 2..1920" }
            require(height in 2..1080 && height % 2 == 0) { "Height must be even and in 2..1080" }
            require(bitrate in 64_000..20_000_000) { "Bitrate must be in 64000..20000000" }
            require(fps in 1..60) { "Frame rate must be in 1..60" }
            require(acceptLossy) { "Explicit lossy output consent is required" }
        }
    }
    data class Stream(val index: Int, val type: String, val codec: String, val sampleRate: Int,
                      val channels: Int, val width: Int, val height: Int, val startUs: Long,
                      val fpsNumerator: Int = 0, val fpsDenominator: Int = 0, val bitrate: Long = 0) {
        /** Zero means unavailable (including non-video streams). */
        val frameRate: Double get() = if (fpsNumerator > 0 && fpsDenominator > 0)
            fpsNumerator.toDouble() / fpsDenominator else 0.0
    }
    data class Inspection(val durationUs: Long, val format: String, val streams: List<Stream>, val metadata: Map<String, String>)
    fun newJob(): MediaJob = MediaJob(MediaNative.create())
}

/** A single-use conversion job. Cancellation is safe from another thread; close releases its handle. */
class MediaJob internal constructor(private val handle: Long) : Closeable {
    private val closed = AtomicBoolean(false)
    private val used = AtomicBoolean(false)
    val progressPercent: Int get() { check(!closed.get()); return MediaNative.progress(handle) }
    fun cancel() { if (!closed.get()) MediaNative.cancel(handle) }
    override fun close() { if (closed.compareAndSet(false, true)) MediaNative.release(handle) }
    fun inspect(input: File): MediaBackend.Inspection {
        check(!closed.get())
        val json = JSONObject(MediaNative.inspect(handle, input.canonicalPath))
        val items = json.getJSONArray("streams")
        val streams = (0 until items.length()).map { i ->
            val s = items.getJSONObject(i)
            MediaBackend.Stream(s.getInt("index"), s.getString("type"), s.getString("codec"),
                s.getInt("sampleRate"), s.getInt("channels"), s.getInt("width"), s.getInt("height"), s.getLong("startUs"),
                s.getInt("fpsNumerator"), s.getInt("fpsDenominator"), s.getLong("bitrate"))
        }
        val tags = json.getJSONObject("metadata")
        return MediaBackend.Inspection(json.getLong("durationUs"), json.getString("format"), streams,
            tags.keys().asSequence().associateWith { tags.getString(it) })
    }
    /** Explicitly extracts selected audio, discarding video by request. Metadata is best effort. */
    fun convertAudio(input: File, output: File, settings: MediaBackend.AudioSettings) =
        run(input, output, settings.format.wire, false, settings.sampleRate, settings.channels, settings.bitrate, settings.streamIndex)
    /** Preserves every audio/video stream and timestamps; incompatible codecs or other stream types fail. */
    fun remux(input: File, output: File, container: MediaBackend.Container) =
        run(input, output, container.wire, true)
    /**
     * Encodes one progressive SDR, square-pixel video stream as MPEG-4 in MP4 at the exact
     * requested dimensions and constant frame rate. Scaling does not preserve aspect ratio
     * automatically. Copies all compatible audio; extra video, non-A/V streams, rotation and
     * unsupported inputs fail rather than silently dropping content. Output must not exist.
     */
    fun transcodeVideo(input: File, output: File, settings: MediaBackend.VideoSettings) {
        check(!closed.get() && used.compareAndSet(false, true)) { "Media job is closed or already used" }
        require(input.canonicalPath != output.canonicalPath) { "Input and output must differ" }
        MediaNative.transcodeVideo(handle, input.canonicalPath, output.canonicalPath,
            settings.width, settings.height, settings.bitrate, settings.fps)
    }
    /** First decodable frame, JPEG, scaled to at most 1280 pixels wide; no orientation transform. */
    fun thumbnail(input: File, output: File) = run(input, output, "jpeg", false)
    private fun run(input: File, output: File, format: String, copy: Boolean,
                    rate: Int = 48000, channels: Int = 2, bitrate: Int = 192000, stream: Int = -1) {
        check(!closed.get() && used.compareAndSet(false, true)) { "Media job is closed or already used" }
        require(input.canonicalPath != output.canonicalPath) { "Input and output must differ" }
        MediaNative.convert(handle, input.canonicalPath, output.canonicalPath, format, copy, rate, channels, bitrate, stream)
    }
}

internal object MediaNative {
    init { System.loadLibrary("hori_media") }
    external fun create(): Long
    external fun release(handle: Long)
    external fun cancel(handle: Long)
    external fun progress(handle: Long): Int
    external fun inspect(handle: Long, input: String): String
    external fun transcodeVideo(handle: Long, input: String, output: String,
                                width: Int, height: Int, bitrate: Int, fps: Int)
    external fun convert(handle: Long, input: String, output: String, format: String, copy: Boolean,
                         rate: Int, channels: Int, bitrate: Int, stream: Int)
}
