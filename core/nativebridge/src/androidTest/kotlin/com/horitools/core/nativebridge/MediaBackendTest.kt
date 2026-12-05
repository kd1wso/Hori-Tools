package com.horitools.core.nativebridge

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.io.IOException
import java.nio.ByteBuffer
import java.nio.ByteOrder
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
