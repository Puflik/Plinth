package io.github.puflik.plinth.ffi

import com.google.common.truth.Truth.assertThat
import io.github.puflik.plinth.backup.CaptureError
import io.github.puflik.plinth.backup.CaptureLimits
import io.github.puflik.plinth.backup.CaptureResult
import io.github.puflik.plinth.backup.CapturedPlnmFile
import io.github.puflik.plinth.backup.CapturedPlnmSet
import io.github.puflik.plinth.backup.PlnmCapture
import io.github.puflik.plinth.backup.RecheckResult
import io.github.puflik.plinth.core.CoreProblem
import io.github.puflik.plinth.ffi.generated.CoreException
import io.github.puflik.plinth.ffi.generated.NoHandle
import io.github.puflik.plinth.ffi.generated.PlnmFileSummary
import io.github.puflik.plinth.ffi.generated.PlnmInput
import io.github.puflik.plinth.ffi.generated.PlnmPreview
import io.github.puflik.plinth.ffi.generated.PlnmPreviewLimits
import io.github.puflik.plinth.ffi.generated.PlnmRelation
import io.github.puflik.plinth.ffi.generated.PlnmSummary
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Test
import java.util.concurrent.Executors
import kotlin.coroutines.CoroutineContext

@OptIn(ExperimentalCoroutinesApi::class)
class PlnmPreviewBridgeContractTest {
    @Test
    fun `mapper preserves literal full set source wide limits and zero budgets`() =
        runTest {
            val wide =
                LIMITS.copy(
                    maxFiles = Int.MAX_VALUE,
                    maxTotalBytes = Long.MAX_VALUE,
                    maxTotalNameBytes = Long.MAX_VALUE - 1,
                    maxSourceIdBytes = Long.MAX_VALUE - 2,
                )
            for (limits in listOf(wide, CaptureLimits(0, 0, 0, 0, 0, 0, 0))) {
                val baseline = snapshot(limits = limits)
                val factory = Factory()
                val capture = Capture(CaptureResult.Success(baseline))
                ready(PlnmPreviewBridge(capture, StandardTestDispatcher(testScheduler), factory::inspect), baseline)
                val input = factory.inputs.single()
                assertThat(input.sourceId).isEqualTo(SOURCE)
                assertThat(input.files.map { it.name }).containsExactlyElementsIn(FILES.map { it.name }).inOrder()
                for ((native, original) in input.files.zip(baseline.files())) {
                    assertThat(native.content).isEqualTo(original.bytes)
                }
                assertThat(factory.limits.single()).isEqualTo(
                    PlnmPreviewLimits(
                        limits.maxFiles.toULong(),
                        limits.maxTotalBytes.toULong(),
                        limits.maxTotalNameBytes.toULong(),
                        limits.maxSourceIdBytes.toULong(),
                    ),
                )
                assertThat(capture.calls).isEqualTo(0)
                factory.assertClosed()
            }
        }

    @Test
    fun `summary preserves relations counts millis native order and independent containers`() =
        runTest {
            val baseline = snapshot()
            val files = SUMMARY.files.toMutableList()
            val superseded = SUMMARY.superseded.toMutableList()
            val factory = Factory().apply { configure = { it.onSummary = { PlnmSummary(files, superseded) } } }
            val capture = Capture(CaptureResult.Success(baseline))
            val proposal =
                ready(PlnmPreviewBridge(capture, StandardTestDispatcher(testScheduler), factory::inspect), baseline)
            files.clear()
            superseded.clear()
            val summary = proposal.summary()
            assertThat(summary.files.map { it.name }).containsExactly("third", "first", "second").inOrder()
            assertThat(summary.files.map { it.writtenAtMillis })
                .containsExactly(Long.MAX_VALUE, Long.MIN_VALUE, -1L)
                .inOrder()
            assertThat(summary.files.map { it.likes }).containsExactly(ULong.MAX_VALUE, 0uL, 1uL).inOrder()
            assertThat(summary.files.map { it.playlists }).containsExactly(1uL, ULong.MAX_VALUE, 0uL).inOrder()
            assertThat(summary.files.map { it.plays }).containsExactly(0uL, 1uL, ULong.MAX_VALUE).inOrder()
            assertThat(summary.files.map { it.relation })
                .containsExactly(
                    PlnmPreviewRelation.UNCLASSIFIED,
                    PlnmPreviewRelation.NAMED_SUPERSEDED,
                    PlnmPreviewRelation.CONTAINED_IN_NAMED_SUPERSEDED,
                ).inOrder()
            assertThat(summary.superseded).containsExactly("z", "a", "m").inOrder()
            clearIfMutable(summary.files)
            clearIfMutable(summary.superseded)
            assertThat(proposal.summary().files.map { it.name }).containsExactly("third", "first", "second").inOrder()
            assertThat(proposal.summary().superseded).containsExactly("z", "a", "m").inOrder()
            assertThat(proposal.summary().files).isNotSameInstanceAs(summary.files)
            baseline
                .files()
                .first()
                .bytes
                .fill(0)
            clearIfMutable(baseline.files())
            factory.inputs
                .first()
                .files
                .first()
                .content
                .fill(0)
            assertThat(proposal.recheck()).isEqualTo(PlnmProposalRecheck.Match)
            assertThat(
                factory.inputs
                    .last()
                    .files
                    .first()
                    .content,
            ).isEqualTo(FILES.first().bytes)
            factory.assertClosed()
        }

    @Test
    fun `recheck captures once with original arguments and checks same new bytes`() =
        runTest {
            val baseline = snapshot()
            val current = snapshot(files = listOf(CapturedPlnmFile("changed.tmp", "new", byteArrayOf(9))))
            val capture = Capture(CaptureResult.Success(current))
            val factory = Factory()
            val proposal =
                ready(PlnmPreviewBridge(capture, StandardTestDispatcher(testScheduler), factory::inspect), baseline)
            assertThat(proposal.recheck()).isEqualTo(PlnmProposalRecheck.Changed)
            assertThat(capture.arguments).containsExactly(TREE to LIMITS)
            assertThat(factory.inputs).hasSize(2)
            assertThat(
                factory.inputs
                    .last()
                    .files
                    .map { it.name },
            ).containsExactlyElementsIn(FILES.map { it.name })
                .inOrder()
            val observed =
                factory.handles
                    .last()
                    .currents
                    .single()
            assertThat(observed.sourceId).isEqualTo(current.sourceId)
            assertThat(observed.files.single().name).isEqualTo("changed.tmp")
            assertThat(observed.files.single().content).isEqualTo(byteArrayOf(9))
            assertThat(factory.limits.last()).isEqualTo(factory.limits.first())
            factory.assertClosed()
        }

    @Test
    fun `match needs SAF identity and Rust true without promoting changed baseline`() =
        runTest {
            val baseline = snapshot()
            val capture = Capture(CaptureResult.Success(baseline))
            val factory = Factory()
            val proposal =
                ready(PlnmPreviewBridge(capture, StandardTestDispatcher(testScheduler), factory::inspect), baseline)
            capture.next =
                CaptureResult.Success(
                    snapshot(files = FILES.map { CapturedPlnmFile(it.name, "new-" + it.documentId, it.bytes) }),
                )
            assertThat(proposal.recheck()).isEqualTo(PlnmProposalRecheck.Changed)
            capture.next = CaptureResult.Success(snapshot(journalId = "other", sourceId = "changed-source"))
            assertThat(proposal.recheck()).isEqualTo(PlnmProposalRecheck.Changed)
            capture.next = CaptureResult.Success(baseline)
            factory.configure = { it.onRecheck = { false } }
            assertThat(proposal.recheck()).isEqualTo(PlnmProposalRecheck.Changed)
            factory.configure = {}
            assertThat(proposal.recheck()).isEqualTo(PlnmProposalRecheck.Match)
            assertThat(capture.calls).isEqualTo(4)
            assertThat(proposal.summary().superseded).containsExactly("z", "a", "m").inOrder()
            factory.assertClosed()
        }

    @Test
    fun `capture failures preserve reason allocate no native object and allow retry`() =
        runTest {
            val baseline = snapshot()
            val capture = Capture(CaptureResult.Success(baseline))
            val factory = Factory()
            val proposal =
                ready(PlnmPreviewBridge(capture, StandardTestDispatcher(testScheduler), factory::inspect), baseline)
            for (reason in CaptureError.entries) {
                capture.next = CaptureResult.Failure(reason)
                assertThat(proposal.recheck()).isEqualTo(
                    PlnmProposalRecheck.Failure(PlnmPreviewFailure.Capture(reason)),
                )
            }
            assertThat(factory.handles).hasSize(1)
            capture.next = CaptureResult.Success(baseline)
            assertThat(proposal.recheck()).isEqualTo(PlnmProposalRecheck.Match)
            factory.assertClosed()
        }

    @Test
    fun `native errors preserve all categories during create summary and changed recheck`() =
        runTest {
            val baseline = snapshot()
            for ((failure, problem) in NATIVE_FAILURES) {
                val capture = Capture(CaptureResult.Success(snapshot(files = FILES.dropLast(1))))
                val factory = Factory()
                val bridge = PlnmPreviewBridge(capture, StandardTestDispatcher(testScheduler), factory::inspect)
                factory.beforeCreate = { throw failure }
                assertThat(bridge.inspect(baseline)).isEqualTo(
                    PlnmInspectResult.Failure(PlnmPreviewFailure.Native(problem)),
                )
                factory.beforeCreate = {}
                factory.configure = { it.onSummary = { throw failure } }
                assertThat(bridge.inspect(baseline)).isEqualTo(
                    PlnmInspectResult.Failure(PlnmPreviewFailure.Native(problem)),
                )
                factory.configure = {}
                val proposal = ready(bridge, baseline)
                factory.configure = { it.onRecheck = { throw failure } }
                assertThat(proposal.recheck()).isEqualTo(
                    PlnmProposalRecheck.Failure(PlnmPreviewFailure.Native(problem)),
                )
                factory.configure = {}
                capture.next = CaptureResult.Success(baseline)
                assertThat(proposal.recheck()).isEqualTo(PlnmProposalRecheck.Match)
                factory.assertClosed()
            }
        }

    @Test
    fun `unexpected summary failure is sanitized and created native handle closes`() =
        runTest {
            val baseline = snapshot()
            val factory = Factory().apply { configure = { it.onSummary = { error("private URI bytes paths") } } }
            val bridge =
                PlnmPreviewBridge(
                    Capture(CaptureResult.Success(baseline)),
                    StandardTestDispatcher(testScheduler),
                    factory::inspect,
                )
            assertThat(bridge.inspect(baseline)).isEqualTo(PlnmInspectResult.Failure(PlnmPreviewFailure.Bridge))
            factory.assertClosed()
            factory.configure = {}
            ready(bridge, baseline)
            factory.assertClosed()
        }

    @Test
    fun `summary cancellation is rethrown unchanged and native closes`() =
        runTest {
            val expected = CancellationException("private cancellation")
            val factory = Factory().apply { configure = { it.onSummary = { throw expected } } }
            val baseline = snapshot()
            val bridge =
                PlnmPreviewBridge(
                    Capture(CaptureResult.Success(baseline)),
                    StandardTestDispatcher(testScheduler),
                    factory::inspect,
                )
            try {
                bridge.inspect(baseline)
                error("Cancelled inspect returned")
            } catch (actual: CancellationException) {
                assertThat(actual === expected || actual.cause === expected).isTrue()
            }
            factory.assertClosed()
        }

    @Test
    fun `cancelled before inspect never calls native`() =
        runTest {
            val factory = Factory()
            val baseline = snapshot()
            val bridge =
                PlnmPreviewBridge(
                    Capture(CaptureResult.Success(baseline)),
                    StandardTestDispatcher(testScheduler),
                    factory::inspect,
                )
            val attempt = async(start = CoroutineStart.LAZY) { bridge.inspect(baseline) }
            attempt.cancel()
            runCurrent()
            assertThat(attempt.isCancelled).isTrue()
            assertThat(factory.inputs).isEmpty()
        }

    @Test
    fun `cancellation during SAF wait does not allocate or replace proposal`() =
        runTest {
            val baseline = snapshot()
            val capture = Capture(CaptureResult.Success(baseline))
            val factory = Factory()
            val proposal =
                ready(PlnmPreviewBridge(capture, StandardTestDispatcher(testScheduler), factory::inspect), baseline)
            capture.beforeCapture = { awaitCancellation() }
            val attempt = async { proposal.recheck() }
            runCurrent()
            attempt.cancel()
            runCurrent()
            expectCancelled { attempt.await() }
            assertThat(factory.handles).hasSize(1)
            capture.beforeCapture = {}
            assertThat(proposal.recheck()).isEqualTo(PlnmProposalRecheck.Match)
            factory.assertClosed()
        }

    @Test
    fun `cancellation after native create closes object before returning DTO`() =
        runTest {
            val factory = Factory()
            val baseline = snapshot()
            val bridge =
                PlnmPreviewBridge(
                    Capture(CaptureResult.Success(baseline)),
                    StandardTestDispatcher(testScheduler),
                    factory::inspect,
                )
            lateinit var attempt: Deferred<PlnmInspectResult>
            factory.afterCreate = { attempt.cancel() }
            attempt = async { bridge.inspect(baseline) }
            runCurrent()
            expectCancelled { attempt.await() }
            assertThat(factory.handles).hasSize(1)
            factory.assertClosed()
        }

    @Test
    fun `cancellation after native recheck wins over match and native failure`() =
        runTest {
            val baseline = snapshot()
            val factory = Factory()
            val bridge =
                PlnmPreviewBridge(
                    Capture(CaptureResult.Success(baseline)),
                    StandardTestDispatcher(testScheduler),
                    factory::inspect,
                )
            val proposal = ready(bridge, baseline)
            for (throwFailure in listOf(false, true)) {
                lateinit var attempt: Deferred<PlnmProposalRecheck>
                factory.configure = {
                    it.onRecheck = {
                        attempt.cancel()
                        if (throwFailure) throw CoreException.Storage("private")
                        true
                    }
                }
                attempt = async { proposal.recheck() }
                runCurrent()
                expectCancelled { attempt.await() }
                factory.assertClosed()
            }
            factory.configure = {}
            assertThat(proposal.recheck()).isEqualTo(PlnmProposalRecheck.Match)
        }

    @Test
    fun `prompt cancellation on worker return loses no live native handle`() =
        runTest {
            val worker = QueuedDispatcher()
            val factory = Factory()
            val baseline = snapshot()
            val bridge = PlnmPreviewBridge(Capture(CaptureResult.Success(baseline)), worker, factory::inspect)
            var published = false
            val attempt =
                async {
                    bridge.inspect(baseline)
                    published = true
                }
            runCurrent()
            worker.runNext()
            factory.assertClosed()
            assertThat(factory.handles).hasSize(1)
            attempt.cancel()
            runCurrent()
            expectCancelled { attempt.await() }
            assertThat(published).isFalse()
        }

    @Test
    fun `capture factory summary and recheck execute on supplied worker`() =
        runTest {
            Executors.newSingleThreadExecutor { Thread(it, WORKER) }.asCoroutineDispatcher().use { worker ->
                val baseline = snapshot()
                val capture = Capture(CaptureResult.Success(baseline))
                val factory = Factory()
                val proposal = ready(PlnmPreviewBridge(capture, worker, factory::inspect), baseline)
                assertThat(proposal.recheck()).isEqualTo(PlnmProposalRecheck.Match)
                assertThat(capture.threads).containsExactly(WORKER)
                assertThat(factory.threads).containsExactly(WORKER, WORKER)
                for (handle in factory.handles) assertThat(handle.threads).containsExactly(WORKER)
                factory.assertClosed()
            }
        }

    private suspend fun ready(
        bridge: PlnmPreviewBridge,
        baseline: CapturedPlnmSet,
    ): PlnmProposal {
        val result = bridge.inspect(baseline)
        assertThat(result).isInstanceOf(PlnmInspectResult.Ready::class.java)
        return (result as PlnmInspectResult.Ready).proposal
    }

    private suspend fun expectCancelled(block: suspend () -> Any?) {
        var cancelled = false
        try {
            block()
        } catch (_: CancellationException) {
            cancelled = true
        }
        assertThat(cancelled).isTrue()
    }

    private fun <T> clearIfMutable(values: List<T>) {
        if (values is MutableList<T>) {
            try {
                values.clear()
            } catch (_: UnsupportedOperationException) {
                // An immutable export also cannot modify the proposal.
            }
        }
    }

    private class Capture(
        var next: CaptureResult,
    ) : PlnmCapture {
        var calls = 0
        var beforeCapture: suspend () -> Unit = {}
        val arguments = mutableListOf<Pair<String, CaptureLimits>>()
        val threads = mutableListOf<String>()

        override suspend fun capture(
            tree: String,
            limits: CaptureLimits,
        ): CaptureResult {
            calls++
            arguments.add(tree to limits)
            threads.add(Thread.currentThread().name)
            beforeCapture()
            return next
        }

        override suspend fun recheck(expected: CapturedPlnmSet): RecheckResult =
            error("Bridge must capture once and share that snapshot with SAF compare and Rust")
    }

    private class Factory {
        val inputs = mutableListOf<PlnmInput>()
        val limits = mutableListOf<PlnmPreviewLimits>()
        val handles = mutableListOf<FakePreview>()
        val threads = mutableListOf<String>()
        var configure: (FakePreview) -> Unit = {}
        var beforeCreate: () -> Unit = {}
        var afterCreate: () -> Unit = {}

        fun inspect(
            input: PlnmInput,
            budget: PlnmPreviewLimits,
        ): PlnmPreview {
            threads.add(Thread.currentThread().name)
            beforeCreate()
            inputs.add(input)
            limits.add(budget)
            val handle = FakePreview().also(configure)
            handles.add(handle)
            afterCreate()
            return handle
        }

        fun assertClosed() {
            for (handle in handles) assertThat(handle.uniffiIsDestroyed).isTrue()
        }
    }

    private class FakePreview : PlnmPreview(NoHandle) {
        var onSummary: () -> PlnmSummary = { SUMMARY }
        var onRecheck: (PlnmInput) -> Boolean = { true }
        val currents = mutableListOf<PlnmInput>()
        val threads = mutableSetOf<String>()

        override fun summary(): PlnmSummary {
            check(!uniffiIsDestroyed)
            threads.add(Thread.currentThread().name)
            return onSummary()
        }

        override fun recheck(current: PlnmInput): Boolean {
            check(!uniffiIsDestroyed)
            threads.add(Thread.currentThread().name)
            currents.add(current)
            return onRecheck(current)
        }
    }

    private class QueuedDispatcher : CoroutineDispatcher() {
        private val queue = ArrayDeque<Runnable>()

        override fun dispatch(
            context: CoroutineContext,
            block: Runnable,
        ) {
            queue.addLast(block)
        }

        fun runNext() {
            assertThat(queue).hasSize(1)
            queue.removeFirst().run()
        }
    }

    private companion object {
        const val TREE = "content://preview.test/tree/root%2Fopaque"
        const val SOURCE = "literal:\u0000дерево/💿?id=%2F"
        const val WORKER = "plnm-preview-contract-worker"
        val LIMITS = CaptureLimits(16, 1048576, 4194304, 4096, 8192, 128, 65536)
        val FILES =
            listOf(
                CapturedPlnmFile("../copy/💿.tmp ", "one", byteArrayOf(1, 0, -1)),
                CapturedPlnmFile(" marker.unknown", "two", byteArrayOf(2)),
                CapturedPlnmFile("НЕвыбранная", "three", byteArrayOf(3, 4)),
            )
        val SUMMARY =
            PlnmSummary(
                listOf(
                    PlnmFileSummary("third", Long.MAX_VALUE, ULong.MAX_VALUE, 1uL, 0uL, PlnmRelation.UNCLASSIFIED),
                    PlnmFileSummary("first", Long.MIN_VALUE, 0uL, ULong.MAX_VALUE, 1uL, PlnmRelation.NAMED_SUPERSEDED),
                    PlnmFileSummary(
                        "second",
                        -1,
                        1uL,
                        0uL,
                        ULong.MAX_VALUE,
                        PlnmRelation.CONTAINED_IN_NAMED_SUPERSEDED,
                    ),
                ),
                listOf("z", "a", "m"),
            )
        val NATIVE_FAILURES =
            listOf(
                CoreException.Storage("private") to CoreProblem.STORAGE,
                CoreException.Network("private") to CoreProblem.NETWORK,
                CoreException.Parse("private") to CoreProblem.PARSE,
                CoreException.Unavailable("private") to CoreProblem.UNAVAILABLE,
                CoreException.Internal("private") to CoreProblem.INTERNAL,
            )

        fun snapshot(
            files: List<CapturedPlnmFile> = FILES,
            limits: CaptureLimits = LIMITS,
            sourceId: String = SOURCE,
            journalId: String = "journal",
        ): CapturedPlnmSet = CapturedPlnmSet(TREE, "root", "plinth", journalId, sourceId, limits, files)
    }
}
