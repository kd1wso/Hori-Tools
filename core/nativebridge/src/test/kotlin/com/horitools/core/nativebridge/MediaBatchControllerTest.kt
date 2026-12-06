package com.horitools.core.nativebridge

import java.io.ByteArrayInputStream
import java.io.File
import java.io.IOException
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class MediaBatchControllerTest {
    @get:Rule val temporary = TemporaryFolder()
    private val operation = MediaOperation.Thumbnail
    private fun source() = ByteArrayInputStream(byteArrayOf(1, 2, 3))
    private fun awaitItem(queue: MediaBatchController, id: String, state: MediaBatchState): MediaBatchItem = runBlocking {
        withTimeout(5000) { queue.snapshots.first { rows -> rows.any { it.id == id && it.state == state } }.first { it.id == id } }
    }
    private fun finish(queue: MediaBatchController) {
        queue.close()
        assertTrue(queue.awaitTermination(5, TimeUnit.SECONDS))
    }
    private open class FakeJob : MediaBatchJob {
        var closed = false
        override val progressPercent get() = 37
        override fun cancel() = Unit
        override fun close() { closed = true }
        override fun execute(input: File, output: File?, operation: MediaOperation): MediaBackend.Inspection? {
            output?.writeText("result")
            return null
        }
    }

    @Test fun sequentialPartialFailuresKeepSuccessesAndNeverUseDisplayNamesAsPaths() {
        val root = temporary.newFolder()
        val unrelated = File(root, "output.jpg").apply { writeText("keep") }
        val calls = AtomicInteger()
        val active = AtomicInteger()
        val queue = MediaBatchController(root, MediaBatchBackend {
            val index = calls.incrementAndGet()
            object : FakeJob() {
                override fun execute(input: File, output: File?, operation: MediaOperation): MediaBackend.Inspection? {
                    assertEquals(1, active.incrementAndGet())
                    try {
                        assertArrayEquals(byteArrayOf(1, 2, 3), input.readBytes())
                        output!!.writeText("result-$index")
                        if (index == 2) throw IOException("bad codec")
                        return null
                    } finally { active.decrementAndGet() }
                }
            }
        })
        try {
            val first = queue.enqueue("../../output.jpg", operation, ::source)
            val second = queue.enqueue("../../output.jpg", operation, ::source)
            val third = queue.enqueue("../../output.jpg", operation, ::source)
            val last = awaitItem(queue, third, MediaBatchState.SUCCEEDED)
            val initial = awaitItem(queue, first, MediaBatchState.SUCCEEDED)
            assertEquals("bad codec", awaitItem(queue, second, MediaBatchState.FAILED).error)
            assertNotEquals(initial.result, last.result)
            val initialResult = requireNotNull(initial.result)
            val lastResult = requireNotNull(last.result)
            assertEquals("result-1", initialResult.readText())
            assertEquals("result-3", lastResult.readText())
            assertEquals(100, last.progressPercent)
            assertEquals("keep", unrelated.readText())
            assertEquals(3, root.walkTopDown().filter { it.isFile }.count())
            queue.cancelAll()
            assertTrue(initialResult.exists())
            assertTrue(lastResult.exists())
        } finally { finish(queue) }
        assertEquals(listOf(unrelated), root.listFiles()!!.toList())
    }

    @Test fun cancellationReachesBlockingJobAndClosesOnlyAfterReturn() {
        val root = temporary.newFolder()
        val entered = CountDownLatch(1)
        val cancelled = CountDownLatch(1)
        val release = CountDownLatch(1)
        val didClose = AtomicBoolean()
        val job = object : FakeJob() {
            override fun cancel() { cancelled.countDown() }
            override fun close() { didClose.set(true) }
            override fun execute(input: File, output: File?, operation: MediaOperation): MediaBackend.Inspection? {
                output!!.writeText("partial")
                entered.countDown()
                check(release.await(5, TimeUnit.SECONDS))
                assertFalse(didClose.get())
                // A backend can return success even after receiving cancellation.
                output.writeText("late-success")
                return null
            }
        }
        val queue = MediaBatchController(root, MediaBatchBackend { job })
        try {
            val id = queue.enqueue("blocked", operation, ::source)
            assertTrue(entered.await(5, TimeUnit.SECONDS))
            queue.cancel(id)
            assertTrue(cancelled.await(1, TimeUnit.SECONDS))
            assertFalse(didClose.get())
            release.countDown()
            finish(queue)
            assertEquals(MediaBatchState.CANCELLED, queue.snapshots.value.single().state)
            assertNull(queue.snapshots.value.single().result)
            assertTrue(didClose.get())
            assertFalse(root.walkTopDown().any { it.isFile })
        } finally { release.countDown(); finish(queue) }
    }

    @Test fun queuedCancellationNeverOpensSourceAndNextItemStillRuns() {
        val root = temporary.newFolder()
        val entered = CountDownLatch(1)
        val release = CountDownLatch(1)
        val opened = AtomicInteger()
        val calls = AtomicInteger()
        val queue = MediaBatchController(root, MediaBatchBackend {
            val index = calls.incrementAndGet()
            object : FakeJob() {
                override fun execute(input: File, output: File?, operation: MediaOperation): MediaBackend.Inspection? {
                    if (index == 1) { entered.countDown(); check(release.await(5, TimeUnit.SECONDS)) }
                    return super.execute(input, output, operation)
                }
            }
        })
        try {
            queue.enqueue("first", operation, ::source)
            assertTrue(entered.await(5, TimeUnit.SECONDS))
            val skipped = queue.enqueue("skip", operation) { opened.incrementAndGet(); source() }
            val last = queue.enqueue("last", operation, ::source)
            queue.cancel(skipped)
            release.countDown()
            awaitItem(queue, last, MediaBatchState.SUCCEEDED)
            assertEquals(0, opened.get())
            assertEquals(2, calls.get())
            assertEquals(MediaBatchState.CANCELLED, queue.snapshots.value[1].state)
        } finally { release.countDown(); finish(queue) }
    }

    @Test fun sourceFailureClosesStreamAndRemovesStagingAndContinues() {
        val root = temporary.newFolder()
        val streamClosed = AtomicBoolean()
        val queue = MediaBatchController(root, MediaBatchBackend { FakeJob() })
        try {
            val broken = queue.enqueue("broken", operation) {
                object : java.io.InputStream() {
                    override fun read(): Int = throw IOException("provider failed")
                    override fun close() { streamClosed.set(true) }
                }
            }
            val good = queue.enqueue("good", operation, ::source)
            awaitItem(queue, good, MediaBatchState.SUCCEEDED)
            assertEquals("provider failed", awaitItem(queue, broken, MediaBatchState.FAILED).error)
            assertTrue(streamClosed.get())
            assertEquals(1, root.walkTopDown().count { it.isFile })
        } finally { finish(queue) }
    }

    @Test fun cancellationDuringStagingClosesSourceWithoutCreatingJob() {
        val root = temporary.newFolder()
        val reading = CountDownLatch(1)
        val release = CountDownLatch(1)
        val streamClosed = AtomicBoolean()
        val jobs = AtomicInteger()
        val queue = MediaBatchController(root, MediaBatchBackend { jobs.incrementAndGet(); FakeJob() })
        try {
            val id = queue.enqueue("slow provider", operation) {
                object : java.io.InputStream() {
                    override fun read(): Int { reading.countDown(); check(release.await(5, TimeUnit.SECONDS)); return -1 }
                    override fun close() { streamClosed.set(true) }
                }
            }
            assertTrue(reading.await(5, TimeUnit.SECONDS))
            queue.cancel(id)
            release.countDown()
            finish(queue)
            assertEquals(0, jobs.get())
            assertTrue(streamClosed.get())
            assertFalse(root.walkTopDown().any { it.isFile })
        } finally { release.countDown(); finish(queue) }
    }

    @Test fun cancellingPublishedResultRemovesOnlyItsOwnDirectory() {
        val root = temporary.newFolder()
        val queue = MediaBatchController(root, MediaBatchBackend { FakeJob() })
        try {
            val first = queue.enqueue("same", operation, ::source)
            val second = queue.enqueue("same", operation, ::source)
            val a = awaitItem(queue, first, MediaBatchState.SUCCEEDED).result!!
            val b = awaitItem(queue, second, MediaBatchState.SUCCEEDED).result!!
            queue.cancel(first)
            // A sentinel item executes after the queued deletion, without timing sleeps.
            val barrier = queue.enqueue("barrier", operation, ::source)
            awaitItem(queue, barrier, MediaBatchState.SUCCEEDED)
            assertFalse(a.exists())
            assertTrue(b.exists())
            assertNull(queue.snapshots.value.first { it.id == first }.result)
        } finally { finish(queue) }
    }

    @Test fun closeIsNonblockingRejectsNewWorkAndCancelsAll() {
        val entered = CountDownLatch(1)
        val release = CountDownLatch(1)
        val cancelCalled = CountDownLatch(1)
        val queue = MediaBatchController(temporary.newFolder(), MediaBatchBackend {
            object : FakeJob() {
                override fun cancel() { cancelCalled.countDown() }
                override fun execute(input: File, output: File?, operation: MediaOperation): MediaBackend.Inspection? {
                    entered.countDown(); check(release.await(5, TimeUnit.SECONDS))
                    return super.execute(input, output, operation)
                }
            }
        })
        try {
            queue.enqueue("first", operation, ::source)
            assertTrue(entered.await(5, TimeUnit.SECONDS))
            queue.enqueue("queued", operation, ::source)
            queue.close()
            assertTrue(cancelCalled.await(1, TimeUnit.SECONDS))
            assertFalse(queue.awaitTermination(10, TimeUnit.MILLISECONDS))
            assertThrows(IllegalStateException::class.java) { queue.enqueue("late", operation, ::source) }
            assertTrue(queue.snapshots.value.all { it.state == MediaBatchState.CANCELLED })
        } finally { release.countDown(); finish(queue) }
    }
}
