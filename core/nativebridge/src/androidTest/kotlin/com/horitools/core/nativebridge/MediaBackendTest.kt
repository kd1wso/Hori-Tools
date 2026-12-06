package com.horitools.core.nativebridge

import android.media.MediaCodec
import android.media.MediaExtractor
import android.media.MediaFormat
import android.media.MediaMuxer
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.io.IOException
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicReference
import kotlin.concurrent.thread
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.sin
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class MediaBackendTest {
    private val context get() = InstrumentationRegistry.getInstrumentation().targetContext
    private fun directory(): File = File(context.cacheDir, "media-${System.nanoTime()}").apply { mkdirs() }
    private fun wave(dir: File): File {
        val samples = 48000
        val b = ByteBuffer.allocate(44 + samples * 2).order(ByteOrder.LITTLE_ENDIAN)
        b.put("RIFF".toByteArray()).putInt(36 + samples * 2).put("WAVEfmt ".toByteArray())
        b.putInt(16).putShort(1).putShort(1).putInt(48000).putInt(96000).putShort(2).putShort(16)
        b.put("data".toByteArray()).putInt(samples * 2)
        repeat(samples) { b.putShort((sin(2 * PI * 440 * it / 48000) * 12000).toInt().toShort()) }
        return File(dir, "input.wav").apply { writeBytes(b.array()) }
    }
    @Test fun audioRoundTripsAndInspection() {
        val dir = directory()
        try {
            val input = wave(dir)
            for (format in MediaBackend.AudioFormat.entries) {
                val compressed = File(dir, "encoded-${format.wire}")
                MediaBackend.newJob().use { job ->
                    job.convertAudio(input, compressed, MediaBackend.AudioSettings(format, 44100, 2, acceptLossy = format.lossy))
                    assertEquals(100, job.progressPercent)
                    val info = job.inspect(compressed)
                    assertEquals(44100, info.streams.single().sampleRate)
                    assertEquals(2, info.streams.single().channels)
                    assertTrue("duration: $info", abs(info.durationUs - 1000000) < 150000)
                }
                val restored = File(dir, "restored-${format.wire}.wav")
                MediaBackend.newJob().use { it.convertAudio(compressed, restored,
                    MediaBackend.AudioSettings(MediaBackend.AudioFormat.WAV, 48000, 1)) }
                val bytes = restored.readBytes()
                assertEquals("RIFF", String(bytes.copyOfRange(0, 4)))
                assertTrue(bytes.size > 90000)
                assertTrue(bytes.drop(128).any { it.toInt() != 0 })
            }
        } finally { dir.deleteRecursively() }
    }
    @Test fun flacPreservesPcmSamples() {
        val dir = directory()
        try {
            val input = wave(dir)
            val flac = File(dir, "lossless.flac")
            val restored = File(dir, "lossless.wav")
            MediaBackend.newJob().use { it.convertAudio(input, flac,
                MediaBackend.AudioSettings(MediaBackend.AudioFormat.FLAC, 48000, 1)) }
            MediaBackend.newJob().use { it.convertAudio(flac, restored,
                MediaBackend.AudioSettings(MediaBackend.AudioFormat.WAV, 48000, 1)) }
            fun pcm(file: File): ByteArray {
                val bytes = file.readBytes()
                var offset = 12
                while (offset + 8 <= bytes.size) {
                    val size = ByteBuffer.wrap(bytes, offset + 4, 4).order(ByteOrder.LITTLE_ENDIAN).int
                    require(size >= 0 && offset.toLong() + 8 + size <= bytes.size)
                    if (String(bytes.copyOfRange(offset, offset + 4)) == "data")
                        return bytes.copyOfRange(offset + 8, offset + 8 + size)
                    offset += 8 + size + size % 2
                }
                error("Missing WAV data")
            }
            assertArrayEquals(pcm(input), pcm(restored))
        } finally { dir.deleteRecursively() }
    }
    @Test fun noOverwriteCancellationAndMalformedInput() {
        val dir = directory()
        try {
            val input = wave(dir)
            val output = File(dir, "protected.flac").apply { writeText("keep") }
            MediaBackend.newJob().use { job ->
                assertThrows(IOException::class.java) { job.convertAudio(input, output,
                    MediaBackend.AudioSettings(MediaBackend.AudioFormat.FLAC)) }
            }
            assertEquals("keep", output.readText())
            val cancelled = File(dir, "cancelled.flac")
            MediaBackend.newJob().use { job ->
                job.cancel()
                assertThrows(IOException::class.java) { job.convertAudio(input, cancelled,
                    MediaBackend.AudioSettings(MediaBackend.AudioFormat.FLAC)) }
            }
            assertFalse(cancelled.exists())
            val bad = File(dir, "bad.mp4").apply { writeText("not media") }
            MediaBackend.newJob().use { assertThrows(IOException::class.java) { it.inspect(bad) } }
            assertFalse(dir.listFiles()!!.any { ".hori-" in it.name })
            assertThrows(IllegalArgumentException::class.java) { MediaBackend.AudioSettings(MediaBackend.AudioFormat.AAC) }
        } finally { dir.deleteRecursively() }
    }
    private fun videoFixture(dir: File, asset: String = "media-fixture.mp4"): File = File(dir, asset).also { input ->
        InstrumentationRegistry.getInstrumentation().context.assets.open(asset).use { source ->
            input.outputStream().use { source.copyTo(it) }
        }
    }

    private data class Packet(val timeUs: Long, val bytes: ByteArray)
    private fun audioPackets(file: File): List<Packet> {
        val extractor = MediaExtractor()
        try {
            extractor.setDataSource(file.absolutePath)
            val track = (0 until extractor.trackCount).single {
                extractor.getTrackFormat(it).getString(MediaFormat.KEY_MIME)!!.startsWith("audio/")
            }
            extractor.selectTrack(track)
            val buffer = ByteBuffer.allocate(1024 * 1024)
            val packets = mutableListOf<Packet>()
            while (true) {
                buffer.clear()
                val size = extractor.readSampleData(buffer, 0)
                if (size < 0) break
                val bytes = ByteArray(size)
                buffer.position(0)
                buffer.get(bytes)
                packets += Packet(extractor.sampleTime, bytes)
                extractor.advance()
            }
            assertTrue("Audio must contain packets", packets.isNotEmpty())
            return packets
        } finally { extractor.release() }
    }

    private data class DecodedTrack(val mime: String, val timestamps: List<Long>)
    /** Drain every track to decoder EOS, including delayed frames, with a bounded stall timeout. */
    private fun decodeAllTracks(file: File, width: Int, height: Int): List<DecodedTrack> {
        val probe = MediaExtractor()
        val count = try {
            probe.setDataSource(file.absolutePath)
            probe.trackCount
        } finally { probe.release() }
        return (0 until count).map { track ->
            val extractor = MediaExtractor()
            var decoder: MediaCodec? = null
            try {
                extractor.setDataSource(file.absolutePath)
                val format = extractor.getTrackFormat(track)
                val mime = format.getString(MediaFormat.KEY_MIME)!!
                val video = mime.startsWith("video/")
                assertTrue("Unexpected track: $mime", video || mime.startsWith("audio/"))
                extractor.selectTrack(track)
                val codec = MediaCodec.createDecoderByType(mime)
                decoder = codec
                codec.configure(format, null, null, 0)
                codec.start()
                var inputEnded = false
                var outputEnded = false
                var lastActivity = System.nanoTime()
                val timestamps = mutableListOf<Long>()
                val info = MediaCodec.BufferInfo()
                while (!outputEnded) {
                    assertTrue("Decoder stalled before EOS for $mime", System.nanoTime() - lastActivity < 30_000_000_000L)
                    if (!inputEnded) {
                        val index = codec.dequeueInputBuffer(10_000)
                        if (index >= 0) {
                            val buffer = codec.getInputBuffer(index)!!
                            buffer.clear()
                            val size = extractor.readSampleData(buffer, 0)
                            if (size < 0) {
                                codec.queueInputBuffer(index, 0, 0, 0, MediaCodec.BUFFER_FLAG_END_OF_STREAM)
                                inputEnded = true
                            } else {
                                codec.queueInputBuffer(index, 0, size, extractor.sampleTime, 0)
                                extractor.advance()
                            }
                            lastActivity = System.nanoTime()
                        }
                    }
                    val index = codec.dequeueOutputBuffer(info, 10_000)
                    if (index >= 0) {
                        if (info.size > 0 && info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG == 0) {
                            assertTrue("Nonmonotonic decoded timestamps for $mime",
                                timestamps.isEmpty() || info.presentationTimeUs > timestamps.last())
                            timestamps += info.presentationTimeUs
                            assertNotNull("Decoded bytes missing", codec.getOutputBuffer(index))
                        }
                        outputEnded = info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM != 0
                        codec.releaseOutputBuffer(index, false)
                        lastActivity = System.nanoTime()
                    } else if (index == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED) {
                        if (video) {
                            val decodedFormat = codec.outputFormat
                            // Some codecs expose aligned buffers with a crop rectangle for visible pixels.
                            val visibleWidth = if (decodedFormat.containsKey("crop-right") && decodedFormat.containsKey("crop-left"))
                                decodedFormat.getInteger("crop-right") - decodedFormat.getInteger("crop-left") + 1
                                else decodedFormat.getInteger(MediaFormat.KEY_WIDTH)
                            val visibleHeight = if (decodedFormat.containsKey("crop-bottom") && decodedFormat.containsKey("crop-top"))
                                decodedFormat.getInteger("crop-bottom") - decodedFormat.getInteger("crop-top") + 1
                                else decodedFormat.getInteger(MediaFormat.KEY_HEIGHT)
                            assertEquals(width, visibleWidth)
                            assertEquals(height, visibleHeight)
                        }
                        lastActivity = System.nanoTime()
                    }
                }
                assertTrue("Decoder produced no frames for $mime", timestamps.isNotEmpty())
                DecodedTrack(mime, timestamps)
            } finally {
                try { decoder?.release() } finally { extractor.release() }
            }
        }
    }

    @Test fun videoTranscodeDownsizesAndChangesFrameRateWithoutLosingAudioOrDuration() {
        val dir = directory()
        try {
            val input = videoFixture(dir)
            val before = MediaBackend.newJob().use { it.inspect(input) }
            val sourceVideo = before.streams.single { it.type == "video" }
            val sourceAudio = before.streams.single { it.type == "audio" }
            assertEquals(160, sourceVideo.width)
            assertEquals(120, sourceVideo.height)
            assertEquals(12.0, sourceVideo.frameRate, 0.01)
            val sourcePackets = audioPackets(input)
            // Same rate, frame dropping, frame duplication and a non-integral ratio to the source.
            for (fps in listOf(12, 6, 24, 17)) {
                val output = File(dir, "scaled-$fps.mp4")
                MediaBackend.newJob().use { job ->
                    job.transcodeVideo(input, output, MediaBackend.VideoSettings(80, 60, 256_000, fps, true))
                    assertEquals(100, job.progressPercent)
                    val after = job.inspect(output)
                    assertTrue(after.format.split(',').contains("mp4"))
                    assertEquals(2, after.streams.size)
                    val video = after.streams.single { it.type == "video" }
                    val audio = after.streams.single { it.type == "audio" }
                    assertEquals("mpeg4", video.codec)
                    assertEquals(80, video.width)
                    assertEquals(60, video.height)
                    assertEquals(fps.toDouble(), video.frameRate, 0.01)
                    assertTrue("Missing encoded bitrate", video.bitrate > 0)
                    assertEquals(sourceAudio.codec, audio.codec)
                    assertEquals(sourceAudio.sampleRate, audio.sampleRate)
                    assertEquals(sourceAudio.channels, audio.channels)
                    assertTrue("Duration changed: ${after.durationUs}", abs(after.durationUs - before.durationUs) < 200_000)
                    assertTrue("A/V start offset changed", abs((video.startUs - audio.startUs) -
                        (sourceVideo.startUs - sourceAudio.startUs)) < 50_000)
                    assertThrows(IllegalStateException::class.java) {
                        job.transcodeVideo(input, File(dir, "reused-$fps.mp4"),
                            MediaBackend.VideoSettings(80, 60, fps = fps, acceptLossy = true))
                    }
                }
                val copiedPackets = audioPackets(output)
                assertEquals("Audio packet count changed", sourcePackets.size, copiedPackets.size)
                sourcePackets.zip(copiedPackets).forEach { (source, copied) ->
                    assertArrayEquals("Audio must be copied without re-encoding", source.bytes, copied.bytes)
                    assertTrue("Audio timestamp changed", abs(source.timeUs - copied.timeUs) < 1000)
                }
                val decoded = decodeAllTracks(output, 80, 60)
                val video = decoded.single { it.mime.startsWith("video/") }.timestamps
                val audio = decoded.single { it.mime.startsWith("audio/") }.timestamps
                assertTrue("Incomplete video: ${video.size} frames at $fps fps", abs(video.size - 2 * fps) <= 1)
                video.zipWithNext().forEach { (a, b) ->
                    assertEquals("Incorrect frame cadence", 1_000_000.0 / fps, (b - a).toDouble(), 2.0)
                }
                assertTrue("Decoded A/V start drift", abs(video.first() - audio.first()) < 100_000)
                assertTrue("Decoded A/V end drift", abs(video.last() + 1_000_000 / fps - audio.last()) < 150_000)
                assertTrue("Decoded duration changed", abs(video.last() - video.first() + 1_000_000 / fps - 2_000_000) < 200_000)
            }
            assertFalse(dir.listFiles()!!.any { ".hori-" in it.name })
        } finally { dir.deleteRecursively() }
    }

    @Test fun videoTranscodeAcceptsVideoWithoutAudio() {
        val dir = directory()
        try {
            val fixture = videoFixture(dir)
            val input = File(dir, "video-only.mp4")
            val extractor = MediaExtractor()
            try {
                extractor.setDataSource(fixture.absolutePath)
                val videoTrack = (0 until extractor.trackCount).single {
                    extractor.getTrackFormat(it).getString(MediaFormat.KEY_MIME)!!.startsWith("video/")
                }
                extractor.selectTrack(videoTrack)
                val muxer = MediaMuxer(input.absolutePath, MediaMuxer.OutputFormat.MUXER_OUTPUT_MPEG_4)
                try {
                    val destination = muxer.addTrack(extractor.getTrackFormat(videoTrack))
                    muxer.start()
                    val buffer = ByteBuffer.allocate(1024 * 1024)
                    val info = MediaCodec.BufferInfo()
                    while (true) {
                        buffer.clear()
                        val size = extractor.readSampleData(buffer, 0)
                        if (size < 0) break
                        val flags = if (extractor.sampleFlags and MediaExtractor.SAMPLE_FLAG_SYNC != 0)
                            MediaCodec.BUFFER_FLAG_KEY_FRAME else 0
                        info.set(0, size, extractor.sampleTime, flags)
                        muxer.writeSampleData(destination, buffer, info)
                        extractor.advance()
                    }
                    muxer.stop()
                } finally { muxer.release() }
            } finally { extractor.release() }
            val output = File(dir, "video-only-output.mp4")
            MediaBackend.newJob().use { job ->
                job.transcodeVideo(input, output, MediaBackend.VideoSettings(80, 60, 256_000, 24, true))
                assertEquals("video", job.inspect(output).streams.single().type)
            }
            val decoded = decodeAllTracks(output, 80, 60).single()
            assertEquals("video/mp4v-es", decoded.mime)
            assertEquals(48, decoded.timestamps.size)
        } finally { dir.deleteRecursively() }
    }

    @Test fun videoTranscodePreservesDelayedAudioAndDrainsBFrames() {
        val dir = directory()
        try {
            val input = videoFixture(dir, "media-offset.mp4")
            val before = MediaBackend.newJob().use { it.inspect(input) }
            val originalOffset = before.streams.single { it.type == "audio" }.startUs -
                before.streams.single { it.type == "video" }.startUs
            assertTrue("Fixture must have delayed audio", originalOffset in 200_000..300_000)
            val sourcePackets = audioPackets(input)
            // Android's MPEG-4 decoder on this emulator does not return ordered PTS
            // for the Advanced Simple Profile B-frame source. Read the source timeline
            // from its sample table; the FFmpeg-transcoded output must still decode
            // to EOS with strictly increasing timestamps and the full frame count.
            val extractor = MediaExtractor()
            val sourceVideo = try {
                extractor.setDataSource(input.absolutePath)
                val track = (0 until extractor.trackCount).single {
                    extractor.getTrackFormat(it).getString(MediaFormat.KEY_MIME)!!.startsWith("video/")
                }
                extractor.selectTrack(track)
                val times = mutableListOf<Long>()
                while (extractor.sampleTime >= 0) {
                    times += extractor.sampleTime
                    extractor.advance()
                }
                times.sorted()
            } finally { extractor.release() }
            val sourceAudio = sourcePackets.map { it.timeUs }
            assertEquals("Fixture must contain every B-frame sample", 24, sourceVideo.size)
            for (fps in listOf(6, 24)) {
                val output = File(dir, "offset-$fps.mp4")
                MediaBackend.newJob().use { job ->
                    job.transcodeVideo(input, output, MediaBackend.VideoSettings(80, 60, 256_000, fps, true))
                    val after = job.inspect(output)
                    val offset = after.streams.single { it.type == "audio" }.startUs -
                        after.streams.single { it.type == "video" }.startUs
                    assertTrue("A/V offset was normalized away", abs(offset - originalOffset) <= 1_000_000 / fps + 30_000)
                    assertTrue("Offset fixture duration changed", abs(after.durationUs - before.durationUs) < 200_000)
                }
                val copied = audioPackets(output)
                assertEquals(sourcePackets.size, copied.size)
                sourcePackets.zip(copied).forEach { (source, result) ->
                    assertArrayEquals(source.bytes, result.bytes)
                    assertTrue(abs(source.timeUs - result.timeUs) < 1000)
                }
                val decoded = decodeAllTracks(output, 80, 60)
                val video = decoded.single { it.mime.startsWith("video/") }.timestamps
                val audio = decoded.single { it.mime.startsWith("audio/") }.timestamps
                assertTrue("B-frame tail lost", abs(video.size - 2 * fps) <= 1)
                assertTrue("Decoded start offset changed", abs((audio.first() - video.first()) -
                    (sourceAudio.first() - sourceVideo.first())) <= 1_000_000 / fps + 30_000)
                val originalEndOffset = sourceAudio.last() - (sourceVideo.last() + 1_000_000 / 12)
                val endOffset = audio.last() - (video.last() + 1_000_000 / fps)
                assertTrue("Decoded end offset changed", abs(endOffset - originalEndOffset) <= 1_000_000 / fps + 30_000)
            }
        } finally { dir.deleteRecursively() }
    }

    /** Wait for real packet processing AND flushed encoded data, never merely worker startup. */
    private fun awaitEncoding(dir: File, output: File, job: MediaJob, done: CountDownLatch) {
        val deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(30)
        while (System.nanoTime() < deadline) {
            val progress = job.progressPercent
            val encodedBytes = dir.listFiles()!!.any {
                it.name.startsWith(output.name + ".hori-") && it.length() > 32_768
            }
            if (progress in 1..95 && encodedBytes) {
                assertEquals("Conversion finished before intervention", 1L, done.count)
                assertFalse("Output published before intervention", output.exists())
                return
            }
            if (done.await(2, TimeUnit.MILLISECONDS)) fail("Conversion ended before encoding was observed")
        }
        fail("No active encoding with flushed packets observed within 30 seconds")
    }

    @Test fun cancellationDuringVideoEncodingRemovesTemporaryAndAllowsRetry() {
        val dir = directory()
        try {
            val input = videoFixture(dir, "media-long.mp4")
            for (release in listOf(false, true)) {
                val output = File(dir, "interrupted-$release.mp4")
                val job = MediaBackend.newJob()
                val done = CountDownLatch(1)
                val failure = AtomicReference<Throwable?>()
                val worker = thread(name = "jni-cancellation") {
                    try {
                        job.transcodeVideo(input, output, MediaBackend.VideoSettings(1920, 1080, 8_000_000, 60, true))
                    } catch (error: Throwable) { failure.set(error) }
                    finally { done.countDown() }
                }
                try {
                    awaitEncoding(dir, output, job, done)
                    if (release) job.close() else job.cancel()
                    assertTrue("Native cancellation did not terminate", done.await(30, TimeUnit.SECONDS))
                    assertTrue("Expected IOException, got ${failure.get()}", failure.get() is IOException)
                    if (!release) assertTrue(job.progressPercent < 100)
                    assertFalse(output.exists())
                    assertFalse(dir.listFiles()!!.any { ".hori-" in it.name })
                } finally {
                    job.cancel()
                    job.close()
                    worker.join(30_000)
                    assertFalse("JNI worker leaked", worker.isAlive)
                }
                // A fresh job can publish to the same destination after cleanup.
                MediaBackend.newJob().use {
                    it.transcodeVideo(videoFixture(dir), output,
                        MediaBackend.VideoSettings(80, 60, 256_000, 12, true))
                }
                assertEquals(24, decodeAllTracks(output, 80, 60).single { it.mime.startsWith("video/") }.timestamps.size)
            }
        } finally { dir.deleteRecursively() }
    }

    @Test fun destinationCreatedDuringEncodingIsNeverOverwritten() {
        val dir = directory()
        val job = MediaBackend.newJob()
        var worker: Thread? = null
        try {
            // Small output makes the full conversion bounded while still leaving time to race publication.
            val input = videoFixture(dir, "media-long.mp4")
            val output = File(dir, "raced.mp4")
            val done = CountDownLatch(1)
            val failure = AtomicReference<Throwable?>()
            worker = thread(name = "jni-output-collision") {
                try {
                    job.transcodeVideo(input, output, MediaBackend.VideoSettings(640, 480, 2_000_000, 60, true))
                } catch (error: Throwable) { failure.set(error) }
                finally { done.countDown() }
            }
            awaitEncoding(dir, output, job, done)
            assertTrue("Destination must still be free", output.createNewFile())
            output.writeText("created while encoding")
            assertTrue("Conversion did not finish", done.await(120, TimeUnit.SECONDS))
            assertTrue("Expected publication failure, got ${failure.get()}", failure.get() is IOException)
            assertEquals("created while encoding", output.readText())
            assertTrue(job.progressPercent < 100)
            assertFalse(dir.listFiles()!!.any { ".hori-" in it.name })
        } finally {
            job.cancel()
            job.close()
            worker?.join(30_000)
            assertFalse("JNI worker leaked", worker?.isAlive == true)
            dir.deleteRecursively()
        }
    }

    @Test fun fractionalRateAndNonzeroStartKeepCfrBoundaries() {
        val dir = directory()
        try {
            val input = videoFixture(dir, "media-timeline.mp4")
            val before = MediaBackend.newJob().use { it.inspect(input) }
            assertEquals("Fixture must retain the exact 30-source-tick offset", 1_001_000L,
                before.streams.single().startUs)
            for (fps in listOf(30, 60, 17)) {
                val output = File(dir, "timeline-$fps.mp4")
                MediaBackend.newJob().use {
                    it.transcodeVideo(input, output, MediaBackend.VideoSettings(80, 60, 256_000, fps, true))
                }
                val times = decodeAllTracks(output, 80, 60).single().timestamps
                val start = before.streams.single().startUs
                assertTrue("Start was rebased or rounded backwards", times.first() >= start - 2)
                assertTrue("Start rounding exceeded a frame", times.first() - start < 1_000_000.0 / fps + 2)
                times.zipWithNext().forEach { (a, b) ->
                    assertEquals(1_000_000.0 / fps, (b - a).toDouble(), 2.0)
                }
                // Fixture contains 60 frames at 30000/1001, lasting exactly 2.002 seconds.
                val end = start + 2_002_000
                // CFR includes every grid tick in [first source PTS, source end).
                // Integer ceiling keeps this expectation independent of FFmpeg's rescaler.
                val firstTick = (start * fps + 999_999) / 1_000_000
                val stopTick = (end * fps + 999_999) / 1_000_000
                val detail = "fps=$fps start=$start end=$end first=${times.first()} last=${times.last()} frames=${times.size}"
                assertEquals("CFR frame count: $detail", stopTick - firstTick, times.size.toLong())
                // MP4's default millisecond movie timescale can round the edit-list start.
                assertEquals("First CFR tick: $detail", firstTick * 1_000_000.0 / fps, times.first().toDouble(), 1_000.0)
                assertTrue("Tail lost or extended: $detail", abs(times.last() + 1_000_000.0 / fps - end) < 1_000_000.0 / fps + 2)
            }
        } finally { dir.deleteRecursively() }
    }

    @Test fun emptyCorruptAndUnsupportedInputsFailWithoutArtifacts() {
        val dir = directory()
        try {
            val valid = videoFixture(dir)
            val empty = File(dir, "empty.mp4").apply { writeBytes(byteArrayOf()) }
            val corrupt = File(dir, "truncated.mp4").apply { writeBytes(valid.readBytes().copyOf(64)) }
            val unsupported = File(dir, "unsupported.txt").apply { writeText("not a media container") }
            for (input in listOf(empty, corrupt, unsupported)) {
                MediaBackend.newJob().use { assertThrows(IOException::class.java) { it.inspect(input) } }
                val output = File(dir, "rejected-${input.name}")
                MediaBackend.newJob().use { job ->
                    assertThrows(IOException::class.java) {
                        job.transcodeVideo(input, output, MediaBackend.VideoSettings(80, 60, acceptLossy = true))
                    }
                }
                assertFalse(output.exists())
            }
            // A valid recognized input with an incompatible target must fail in JNI too.
            val output = File(dir, "unsupported.webm")
            MediaBackend.newJob().use { job ->
                assertThrows(IOException::class.java) { job.remux(valid, output, MediaBackend.Container.WEBM) }
            }
            assertFalse(output.exists())
            val headerOnly = wave(dir).apply {
                val header = readBytes().copyOf(44)
                ByteBuffer.wrap(header).order(ByteOrder.LITTLE_ENDIAN).putInt(4, 36).putInt(40, 0)
                writeBytes(header)
            }
            MediaBackend.newJob().use { job ->
                assertThrows(IOException::class.java) {
                    job.convertAudio(headerOnly, File(dir, "empty.flac"), MediaBackend.AudioSettings(MediaBackend.AudioFormat.FLAC))
                }
            }
            assertFalse(File(dir, "empty.flac").exists())
            assertFalse(dir.listFiles()!!.any { ".hori-" in it.name })
        } finally { dir.deleteRecursively() }
    }

    @Test fun videoSettingsRejectInvalidValuesAndRequireLossyConsent() {
        assertThrows(IllegalArgumentException::class.java) { MediaBackend.VideoSettings(80, 60) }
        val valid = MediaBackend.VideoSettings(80, 60, acceptLossy = true)
        for (width in listOf(Int.MIN_VALUE, 0, 1, 3, 1919, 1921, 1922, Int.MAX_VALUE))
            assertThrows(IllegalArgumentException::class.java) { valid.copy(width = width) }
        for (height in listOf(Int.MIN_VALUE, 0, 1, 3, 1079, 1081, 1082, Int.MAX_VALUE))
            assertThrows(IllegalArgumentException::class.java) { valid.copy(height = height) }
        for (bitrate in listOf(Int.MIN_VALUE, 0, 63_999, 20_000_001, Int.MAX_VALUE))
            assertThrows(IllegalArgumentException::class.java) { valid.copy(bitrate = bitrate) }
        for (fps in listOf(Int.MIN_VALUE, 0, 61, Int.MAX_VALUE))
            assertThrows(IllegalArgumentException::class.java) { valid.copy(fps = fps) }
        assertThrows(IllegalArgumentException::class.java) { valid.copy(acceptLossy = false) }
        assertEquals(2, valid.copy(width = 2, height = 2, bitrate = 64_000, fps = 1).width)
        assertEquals(60, valid.copy(width = 1920, height = 1080, bitrate = 20_000_000, fps = 60).fps)
    }

    @Test fun videoTranscodeFailuresNeverOverwriteOrLeavePartialOutput() {
        val dir = directory()
        try {
            val input = videoFixture(dir)
            val original = input.readBytes()
            val settings = MediaBackend.VideoSettings(80, 60, fps = 12, acceptLossy = true)
            val existing = File(dir, "protected.mp4").apply { writeText("keep") }
            MediaBackend.newJob().use { job ->
                assertThrows(IOException::class.java) { job.transcodeVideo(input, existing, settings) }
            }
            assertEquals("keep", existing.readText())
            MediaBackend.newJob().use { job ->
                assertThrows(IllegalArgumentException::class.java) { job.transcodeVideo(input, input, settings) }
            }
            val cancelled = File(dir, "cancelled.mp4")
            MediaBackend.newJob().use { job ->
                job.cancel()
                assertThrows(IOException::class.java) { job.transcodeVideo(input, cancelled, settings) }
                assertTrue(job.progressPercent < 100)
            }
            assertFalse(cancelled.exists())
            for (bad in listOf(File(dir, "malformed.mp4").apply { writeText("not media") }, wave(dir))) {
                val output = File(dir, "rejected-${bad.name}.mp4")
                MediaBackend.newJob().use { job ->
                    assertThrows(IOException::class.java) { job.transcodeVideo(bad, output, settings) }
                }
                assertFalse(output.exists())
            }
            val closed = MediaBackend.newJob()
            closed.close()
            assertThrows(IllegalStateException::class.java) {
                closed.transcodeVideo(input, File(dir, "closed.mp4"), settings)
            }
            assertArrayEquals(original, input.readBytes())
            assertFalse(dir.listFiles()!!.any { ".hori-" in it.name })
        } finally { dir.deleteRecursively() }
    }

    @Test fun videoRemuxThumbnailAndAudioExtraction() {
        val dir = directory()
        try {
            val input = File(dir, "?????-??.mp4")
            InstrumentationRegistry.getInstrumentation().context.assets.open("media-fixture.mp4").use { source ->
                input.outputStream().use { source.copyTo(it) }
            }
            val output = File(dir, "result.mkv")
            MediaBackend.newJob().use { job ->
                val before = job.inspect(input)
                job.remux(input, output, MediaBackend.Container.MKV)
                val after = job.inspect(output)
                assertEquals(before.streams.map { it.codec }, after.streams.map { it.codec })
                assertEquals(2, after.streams.size)
                assertEquals("???? ??", before.metadata["title"])
                assertEquals(before.metadata["title"], after.metadata.entries.firstOrNull { it.key.equals("title", ignoreCase = true) }?.value)
                val initialOffset = before.streams[0].startUs - before.streams[1].startUs
                val finalOffset = after.streams[0].startUs - after.streams[1].startUs
                assertTrue("A/V offset changed", abs(initialOffset - finalOffset) < 30000)
                assertTrue(abs(before.durationUs - after.durationUs) < 100000)
            }
            val jpeg = File(dir, "thumbnail.jpg")
            MediaBackend.newJob().use { it.thumbnail(input, jpeg) }
            assertArrayEquals(byteArrayOf(0xff.toByte(), 0xd8.toByte()), jpeg.readBytes().copyOfRange(0, 2))
            val audio = File(dir, "extracted.wav")
            MediaBackend.newJob().use { job ->
                job.convertAudio(input, audio, MediaBackend.AudioSettings(MediaBackend.AudioFormat.WAV))
                assertTrue(abs(job.inspect(audio).durationUs - 2000000) < 100000)
            }
        } finally { dir.deleteRecursively() }
    }
}
