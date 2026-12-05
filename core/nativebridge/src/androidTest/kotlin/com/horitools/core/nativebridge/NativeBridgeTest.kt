package com.horitools.core.nativebridge

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Color
import android.os.Looper
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.util.UUID
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class NativeBridgeTest {
    private fun directory(): File = File(
        InstrumentationRegistry.getInstrumentation().targetContext.cacheDir, UUID.randomUUID().toString(),
    ).apply { check(mkdirs()) }

    @Test fun imageSettingsAndDocumentPageSelectionCrossJni() = runBlocking {
        val bridge = NativeBridge()
        val dir = directory()
        try {
            val ids = bridge.initialize().capabilities.map { it.id }
            assertTrue(ids.containsAll(listOf("png.jpeg", "text.pdf", "pdf.pages", "markdown.html")))
            val input = File(dir, "pixels.bin")
            val bitmap = Bitmap.createBitmap(12, 8, Bitmap.Config.ARGB_8888)
            bitmap.eraseColor(Color.argb(128, 255, 0, 0))
            input.outputStream().use { assertTrue(bitmap.compress(Bitmap.CompressFormat.PNG, 100, it)) }
            bitmap.recycle()
            val jpeg = File(dir, "converted.bin")
            val imageResult = bridge.convert(ConversionRequest("png.jpeg", input.path, jpeg.path,
                options = ConversionOptions(image = ImageOptions(width = 6, rotation = 90, quality = 90))))
            assertTrue(imageResult is ConversionOutcome.Success)
            assertTrue((imageResult as ConversionOutcome.Success).result.warnings.isNotEmpty())
            val decoded = BitmapFactory.decodeFile(jpeg.path)
            assertNotNull(decoded)
            assertEquals(4, decoded.width)
            assertEquals(6, decoded.height)
            decoded.recycle()
            val source = File(dir, "text").apply { writeText("Hello document") }
            val pdf = File(dir, "document")
            val documentResult = bridge.convert(ConversionRequest("text.pdf", source.path, pdf.path,
                options = ConversionOptions(document = DocumentOptions(pageWidthPt = 400f, pageHeightPt = 600f))))
            assertTrue(documentResult is ConversionOutcome.Success)
            val selected = File(dir, "selected")
            assertTrue(bridge.convert(ConversionRequest("pdf.pages", pdf.path, selected.path,
                options = ConversionOptions(document = DocumentOptions(pages = listOf(1))))) is ConversionOutcome.Success)
            val text = File(dir, "extracted")
            assertTrue(bridge.convert(ConversionRequest("pdf.text", selected.path, text.path)) is ConversionOutcome.Success)
            assertTrue(text.readText().contains("Hello document"))
            val bad = bridge.convert(ConversionRequest("pdf.pages", pdf.path, File(dir, "bad").path,
                options = ConversionOptions(document = DocumentOptions(pages = listOf(999)))))
            assertTrue(bad is ConversionOutcome.Failure)
            assertFalse(File(dir, "bad").exists())
        } finally {
            bridge.shutdown()
            dir.deleteRecursively()
        }
    }

    @Test fun capabilityConversionAndConcurrentOwnership() = runBlocking {
        val bridge = NativeBridge()
        val dir = directory()
        try {
            assertEquals(1, bridge.initialize().protocolVersion)
            assertEquals(1, JSONObject(bridge.engineInfo()).getInt("protocolVersion"))
            val input = File(dir, "input").apply { writeText("{\"hello\":\"世界\"}") }
            val work = (1..8).map { index -> async {
                val stages = mutableListOf<ProgressStage>()
                val result = bridge.convert(ConversionRequest("json.pretty", input.path, File(dir, "$index").path)) {
                    assertNotEquals(Looper.getMainLooper().thread, Thread.currentThread())
                    stages += it.stage
                }
                assertTrue(result is ConversionOutcome.Success)
                assertEquals(ProgressStage.COMPLETE, stages.last())
                assertEquals("世界", JSONObject(File(dir, "$index").readText()).getString("hello"))
            } }
            work.forEach { it.await() }
            val missing = bridge.convert(ConversionRequest("json.pretty", File(dir, "absent").path, File(dir, "out").path))
            assertEquals(ConversionErrorCode.INPUT_MISSING, (missing as ConversionOutcome.Failure).error.code)
        } finally {
            bridge.shutdown()
            dir.deleteRecursively()
        }
    }

    @Test fun cancellationDuringBlockingJniReleasesAndAllowsReinitialize() = runBlocking {
        val bridge = NativeBridge()
        val dir = directory()
        val entered = CountDownLatch(1)
        val unblock = CountDownLatch(1)
        try {
            bridge.initialize()
            val input = File(dir, "input").apply { writeText("hello") }
            val output = File(dir, "output")
            val job = launch(Dispatchers.Default) {
                bridge.convert(ConversionRequest("text.html", input.path, output.path)) {
                    if (it.stage == ProgressStage.READING) {
                        entered.countDown()
                        check(unblock.await(10, TimeUnit.SECONDS))
                    }
                }
            }
            try {
                assertTrue(withContext(Dispatchers.IO) { entered.await(10, TimeUnit.SECONDS) })
                job.cancel()
            } finally {
                unblock.countDown()
                job.cancelAndJoin()
            }
            assertFalse(output.exists())
            bridge.shutdown()
            bridge.initialize()
            assertTrue(bridge.convert(ConversionRequest("text.html", input.path, output.path)) is ConversionOutcome.Success)
        } finally {
            unblock.countDown()
            bridge.shutdown()
            dir.deleteRecursively()
        }
    }

    @Test fun boundedCallbackReferencesAndIndependentShutdown() = runBlocking {
        val first = NativeBridge()
        val second = NativeBridge()
        val dir = directory()
        try {
            first.initialize()
            second.initialize()
            first.shutdown()
            var rejected = false
            val input = File(dir, "input").apply { writeText("x".repeat(8 * 1024 * 1024)) }
            val request = ConversionRequest("text.html", input.path, File(dir, "output").path)
            try {
                first.convert(request)
            } catch (_: IllegalStateException) {
                rejected = true
            }
            assertTrue(rejected)
            var events = 0
            assertTrue(second.convert(request) { events++ } is ConversionOutcome.Success)
            assertTrue("Thousands of callbacks must not exhaust JNI local references", events > 2000)
        } finally {
            first.shutdown()
            second.shutdown()
            dir.deleteRecursively()
        }
    }

    @Test fun malformedStaleCancelledAndThrowingCallbacks() = runBlocking {
        val bridge = NativeBridge()
        val dir = directory()
        try {
            bridge.initialize()
            val callback = NativeProgressCallback {}
            val handle = NativeBindings.createJob()
            try {
                val malformed = JSONObject(NativeBindings.convert(handle, "{", callback))
                assertEquals("invalidRequest", malformed.getJSONObject("error").getString("code"))
                val reused = JSONObject(NativeBindings.convert(handle, "{}", callback))
                assertEquals("jobAlreadyUsed", reused.getJSONObject("error").getString("code"))
            } finally { NativeBindings.release(handle) }
            NativeBindings.release(handle)
            val stale = JSONObject(NativeBindings.convert(handle, "{}", callback))
            assertEquals("invalidHandle", stale.getJSONObject("error").getString("code"))
            val input = File(dir, "input").apply { writeText("hello") }
            val output = File(dir, "output")
            val request = ConversionRequest("text.html", input.path, output.path)
            val cancelled = NativeBindings.createJob()
            try {
                NativeBindings.cancel(cancelled)
                assertEquals("cancelled", JSONObject(NativeBindings.convert(cancelled, request.encode(), callback))
                    .getJSONObject("error").getString("code"))
            } finally { NativeBindings.release(cancelled) }
            val failed = bridge.convert(request) { throw IllegalArgumentException("listener") }
            assertEquals(ConversionErrorCode.CALLBACK_FAILED, (failed as ConversionOutcome.Failure).error.code)
            assertFalse(output.exists())
            assertTrue(bridge.convert(request) is ConversionOutcome.Success)
        } finally {
            bridge.shutdown()
            dir.deleteRecursively()
        }
    }
}
