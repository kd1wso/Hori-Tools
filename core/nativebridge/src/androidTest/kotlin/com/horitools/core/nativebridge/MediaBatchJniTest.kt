package com.horitools.core.nativebridge

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.ByteArrayInputStream
import java.io.File
import java.nio.file.Files
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class MediaBatchJniTest {
    private val instrumentation get() = InstrumentationRegistry.getInstrumentation()
    private fun root() = Files.createTempDirectory(instrumentation.targetContext.cacheDir.toPath(), "jni-batch-test-").toFile()
    private fun input() = instrumentation.context.assets.open("media-fixture.mp4")
    private fun awaitItem(queue: MediaBatchController, id: String, state: MediaBatchState): MediaBatchItem = runBlocking {
        withTimeout(120_000) {
            queue.snapshots.first { rows -> rows.any { it.id == id && it.state == state } }.first { it.id == id }
        }
    }
    private fun finish(queue: MediaBatchController, root: File) {
        queue.close()
        assertTrue("JNI worker must finish before cleanup", queue.awaitTermination(30, TimeUnit.SECONDS))
        assertTrue("All owned files removed", root.listFiles()!!.isEmpty())
        root.delete()
    }

    @Test fun realBatchContinuesPastMalformedInputAndProducesAllOperationTypes() {
        val root = root()
        val queue = MediaBatchController(root)
        try {
            val audio = queue.enqueue("same.mp4", MediaOperation.Audio(
                MediaBackend.AudioSettings(MediaBackend.AudioFormat.FLAC)), ::input)
            val bad = queue.enqueue("broken", MediaOperation.Thumbnail) { ByteArrayInputStream("bad media".toByteArray()) }
            val remux = queue.enqueue("same.mp4", MediaOperation.Remux(MediaBackend.Container.MKV), ::input)
            val thumb = queue.enqueue("same.mp4", MediaOperation.Thumbnail, ::input)
            val video = queue.enqueue("same.mp4", MediaOperation.Video(
                MediaBackend.VideoSettings(160, 120, fps = 15, acceptLossy = true)), ::input)
            val inspected = queue.enqueue("same.mp4", MediaOperation.Inspect, ::input)
            awaitItem(queue, inspected, MediaBatchState.SUCCEEDED)
            assertEquals(MediaBatchState.FAILED, queue.snapshots.value.first { it.id == bad }.state)
            for (id in listOf(audio, remux, thumb, video)) {
                val item = awaitItem(queue, id, MediaBatchState.SUCCEEDED)
                val result = requireNotNull(item.result)
                assertTrue(result.length() > 0)
                assertEquals(100, item.progressPercent)
                assertNotNull(item.inspection)
                assertFalse(File(result.parentFile, "input").exists())
            }
            val outputs = queue.snapshots.value.mapNotNull { it.result }
            assertEquals(4, outputs.toSet().size)
            MediaBackend.newJob().use { job ->
                val info = job.inspect(queue.snapshots.value.first { it.id == video }.result!!)
                val stream = info.streams.single { it.type == "video" }
                assertEquals(160, stream.width)
                assertEquals(120, stream.height)
            }
            queue.cancelAll()
            assertTrue(outputs.all { it.exists() })
            assertEquals(4, root.walkTopDown().count { it.isFile })
        } finally { finish(queue, root) }
    }

    @Test fun nativeCancellationWhileTranscodingCleansPartialAndContinuesQueue() {
        val root = root()
        val queue = MediaBatchController(root)
        try {
            val long = queue.enqueue("long.mp4", MediaOperation.Video(
                MediaBackend.VideoSettings(1920, 1080, fps = 60, acceptLossy = true))) {
                instrumentation.context.assets.open("media-long.mp4")
            }
            val next = queue.enqueue("next.mp4", MediaOperation.Thumbnail, ::input)
            // Positive progress demonstrates JNI has entered its blocking conversion loop.
            runBlocking {
                withTimeout(60_000) {
                    queue.snapshots.first { rows -> rows.any {
                        it.id == long && it.state == MediaBatchState.RUNNING && it.progressPercent > 0
                    } }
                }
            }
            queue.cancel(long)
            awaitItem(queue, next, MediaBatchState.SUCCEEDED)
            assertEquals(MediaBatchState.CANCELLED, queue.snapshots.value.first { it.id == long }.state)
            assertNull(queue.snapshots.value.first { it.id == long }.result)
            assertEquals(1, root.walkTopDown().count { it.isFile })
        } finally { finish(queue, root) }
    }

    @Test fun cancelAllDuringStagingSkipsQueuedNativeJobs() {
        val root = root()
        val queue = MediaBatchController(root)
        val entered = CountDownLatch(1)
        val release = CountDownLatch(1)
        try {
            queue.enqueue("staging", MediaOperation.Thumbnail) {
                entered.countDown()
                check(release.await(10, TimeUnit.SECONDS))
                input()
            }
            assertTrue(entered.await(10, TimeUnit.SECONDS))
            queue.enqueue("queued", MediaOperation.Thumbnail, ::input)
            queue.cancelAll()
            release.countDown()
            val next = queue.enqueue("new batch", MediaOperation.Thumbnail, ::input)
            awaitItem(queue, next, MediaBatchState.SUCCEEDED)
            assertEquals(listOf(MediaBatchState.CANCELLED, MediaBatchState.CANCELLED, MediaBatchState.SUCCEEDED),
                queue.snapshots.value.map { it.state })
            assertEquals(1, root.walkTopDown().count { it.isFile })
        } finally { release.countDown(); finish(queue, root) }
    }
}
