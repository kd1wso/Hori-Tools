package com.horitools.core.nativebridge

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.UUID
import kotlinx.coroutines.runBlocking
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class AudioBridgeTest {
    private fun wav(): ByteArray {
        val samples = shortArrayOf(Short.MIN_VALUE, -1, 0, 1, 12345, Short.MAX_VALUE)
        return ByteBuffer.allocate(44 + samples.size * 2).order(ByteOrder.LITTLE_ENDIAN).apply {
            put("RIFF".toByteArray(Charsets.US_ASCII))
            putInt(36 + samples.size * 2)
            put("WAVEfmt ".toByteArray(Charsets.US_ASCII))
            putInt(16)
            putShort(1)
            putShort(2)
            putInt(48000)
            putInt(192000)
            putShort(4)
            putShort(16)
            put("data".toByteArray(Charsets.US_ASCII))
            putInt(samples.size * 2)
            samples.forEach { putShort(it) }
        }.array()
    }

    @Test fun pcmRoundtripInspectionAndFailuresCrossJni() = runBlocking {
        val bridge = NativeBridge()
        val dir = File(InstrumentationRegistry.getInstrumentation().targetContext.cacheDir,
            "audio-${UUID.randomUUID()}").apply { check(mkdirs()) }
        try {
            val ids = bridge.initialize().capabilities.map { it.id }
            assertTrue(ids.containsAll(listOf("wav-to-aiff", "aiff-to-wav", "wav-inspect", "aiff-inspect")))
            val original = wav()
            val input = File(dir, "misleading.mp3").apply { writeBytes(original) }
            val aiff = File(dir, "audio.aiff")
            val stages = mutableListOf<ProgressStage>()
            val converted = bridge.convert(ConversionRequest("wav-to-aiff", input.path, aiff.path)) {
                stages += it.stage
            } as ConversionOutcome.Success
            assertEquals("wav-to-aiff", converted.result.converterId)
            assertTrue(converted.result.warnings.any { it.contains("discarded") })
            assertEquals(ProgressStage.COMPLETE, stages.last())
            assertArrayEquals("FORM".toByteArray(Charsets.US_ASCII), aiff.readBytes().copyOfRange(0, 4))
            assertArrayEquals(byteArrayOf(0x80.toByte(), 0, 0xff.toByte(), 0xff.toByte()),
                aiff.readBytes().copyOfRange(54, 58))
            val restored = File(dir, "restored.wav")
            assertTrue(bridge.convert(ConversionRequest("aiff-to-wav", aiff.path, restored.path)) is ConversionOutcome.Success)
            assertArrayEquals(original, restored.readBytes())
            for ((route, source) in listOf("wav-inspect" to input, "aiff-inspect" to aiff)) {
                val report = File(dir, "$route.json")
                assertTrue(bridge.convert(ConversionRequest(route, source.path, report.path)) is ConversionOutcome.Success)
                val info = JSONObject(report.readText())
                assertEquals(48000, info.getInt("sampleRate"))
                assertEquals(2, info.getInt("channels"))
                assertEquals(3, info.getInt("frames"))
                assertEquals(3.0 / 48000, info.getDouble("durationSeconds"), 1e-12)
                assertEquals(original.size.toLong(), info.getLong("wavOutputBytes"))
                assertFalse(info.getBoolean("metadataPreserved"))
            }
            val limited = File(dir, "limited")
            val failure = bridge.convert(ConversionRequest("wav-to-aiff", input.path, limited.path,
                limits = ConversionLimits(outputBytes = 55))) as ConversionOutcome.Failure
            assertEquals(ConversionErrorCode.OUTPUT_LIMIT, failure.error.code)
            assertFalse(limited.exists())
            val broken = File(dir, "broken.wav").apply { writeBytes(original.copyOf(original.size - 1)) }
            val rejected = File(dir, "rejected")
            assertEquals(ConversionErrorCode.INVALID_INPUT,
                (bridge.convert(ConversionRequest("wav-to-aiff", broken.path, rejected.path)) as ConversionOutcome.Failure).error.code)
            assertFalse(rejected.exists())
            val before = aiff.readBytes()
            assertEquals(ConversionErrorCode.OUTPUT_EXISTS,
                (bridge.convert(ConversionRequest("wav-to-aiff", input.path, aiff.path)) as ConversionOutcome.Failure).error.code)
            assertArrayEquals(before, aiff.readBytes())
        } finally {
            bridge.shutdown()
            dir.deleteRecursively()
        }
    }
}