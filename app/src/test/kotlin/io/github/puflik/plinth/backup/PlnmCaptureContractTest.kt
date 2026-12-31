package io.github.puflik.plinth.backup

import com.google.common.truth.Truth.assertThat
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.async
import kotlinx.coroutines.test.runTest
import org.junit.Test
import java.io.ByteArrayInputStream
import java.io.IOException

class PlnmCaptureContractTest {
    @Test
    fun `all files and literal names survive two reads and three full inventories`() =
        runTest {
            val port = FakePort()
            val name = "../odd/💿.tmp"
            port.rows.getValue(JOURNAL)[0] = file("a", name, 2)
            val snapshot = port.snapshot()

            assertThat(snapshot.files().map { it.name }).containsExactly(name, "marker.unknown")
            assertThat(snapshot.files().map { it.documentId }).containsExactly("a", "b")
            assertThat(snapshot.files().first { it.documentId == "a" }.bytes).isEqualTo(byteArrayOf(1, 2))
            assertThat(snapshot.tree).isEqualTo(TREE)
            assertThat(snapshot.rootId).isEqualTo(ROOT)
            assertThat(snapshot.plinthId).isEqualTo(PLINTH)
            assertThat(snapshot.journalId).isEqualTo(JOURNAL)
            assertThat(snapshot.limits).isEqualTo(LIMITS)
            assertThat(snapshot.sourceId).isEqualTo(sourceId(TREE, ROOT, PLINTH, JOURNAL))
            assertThat(port.listCalls).isEqualTo(LIST_CALLS)
            assertThat(port.openCalls).isEqualTo(READ_CALLS)
            assertThat(port.checked).isEqualTo(READ_CALLS)
            port.assertClosed()
        }

    @Test
    fun `empty complete journal is distinct from missing path and failed listing`() =
        runTest {
            val empty = FakePort().apply { rows.getValue(JOURNAL).clear() }
            assertThat(empty.snapshot().files()).isEmpty()
            empty.assertClosed()
            val missing = FakePort().apply { rows.getValue(PLINTH).clear() }
            assertFailure(missing, CaptureError.MissingJournal)
            val broken = FakePort().apply { beforeList = { _, _ -> throw IOException("private source") } }
            assertFailure(broken, CaptureError.Unavailable)
        }

    @Test
    fun `malformed ambiguous and unsupported inventories never yield partial success`() =
        runTest {
            val invalid =
                listOf(
                    file(null, "x", null) to CaptureError.IncompleteSource,
                    file("x", null, null) to CaptureError.IncompleteSource,
                    file("", "x", null) to CaptureError.IncompleteSource,
                    file("x", "", null) to CaptureError.IncompleteSource,
                    file("x", "\uD800", null) to CaptureError.IncompleteSource,
                    file("x", "x", -1) to CaptureError.IncompleteSource,
                    file("x", "x", null).copy(mimeType = null) to CaptureError.IncompleteSource,
                    file("x", "x", null).copy(flags = null) to CaptureError.IncompleteSource,
                    file("x", "x", null).copy(flags = PARTIAL) to CaptureError.IncompleteSource,
                    file("x", "x", null).copy(flags = VIRTUAL) to CaptureError.UnsupportedEntry,
                    file("x", "x", null).copy(mimeType = DIRECTORY) to CaptureError.UnsupportedEntry,
                    file("a", "different", null) to CaptureError.AmbiguousInventory,
                    file("different", "copy.tmp", null) to CaptureError.AmbiguousInventory,
                )
            for ((entry, reason) in invalid) {
                val port = FakePort().apply { rows.getValue(JOURNAL).add(entry) }
                assertFailure(port, reason)
            }
            val duplicatePath = FakePort().apply { rows.getValue(ROOT).add(rows.getValue(ROOT).single()) }
            assertFailure(duplicatePath, CaptureError.AmbiguousInventory)
            val alias =
                FakePort().apply {
                    rows.getValue(PLINTH)[0] = PlnmEntry(ROOT, "journal", DIRECTORY, 0, null)
                }
            assertFailure(alias, CaptureError.AmbiguousInventory)
        }

    @Test
    fun `invalid source is rejected before any port access`() =
        runTest {
            val invalidSources =
                listOf(
                    "file:///tree/root",
                    "https://host/tree/root",
                    "content:///tree/root",
                    "content://host/x",
                )
            for (tree in invalidSources) {
                val port = FakePort()
                assertThat(StrictPlnmCapture(port).capture(tree, LIMITS))
                    .isEqualTo(CaptureResult.Failure(CaptureError.InvalidSource))
                assertThat(port.listCalls).isEqualTo(0)
                assertThat(port.openCalls).isEqualTo(0)
            }
        }

    @Test
    fun `loading error late motion and close failures invalidate a whole listing`() =
        runTest {
            val incomplete =
                listOf<(FakePort) -> Unit>(
                    { it.loadingEarly = true },
                    { it.loadingLate = true },
                    { it.errorEarly = true },
                    { it.errorLate = true },
                )
            for (configure in incomplete) {
                val port = FakePort().also(configure)
                assertFailure(port, CaptureError.IncompleteSource)
            }
            for (close in listOf(false, true)) {
                val port =
                    FakePort().apply {
                        listCloseFault = close
                        listMoveFault = !close
                    }
                assertFailure(port, CaptureError.Unavailable)
            }
        }

    @Test
    fun `exact budgets succeed and each one below fails including foreign siblings`() =
        runTest {
            val fixture = FakePort()
            fixture.rows.getValue(ROOT).add(file("foreign", "foreign sibling", null))
            val exact =
                CaptureLimits(
                    maxFiles = 2,
                    maxFileBytes = 2,
                    maxTotalBytes = TOTAL_BYTES,
                    maxTotalNameBytes = fixture.rows.getValue(JOURNAL).sumOf { utf8(requireNotNull(it.name)) },
                    maxSourceIdBytes = utf8(sourceId(TREE, ROOT, PLINTH, JOURNAL)),
                    maxListedEntries = fixture.rows.values.sumOf { it.size },
                    maxMetadataBytes =
                        utf8(ROOT) +
                            fixture.rows.values
                                .flatten()
                                .sumOf(::metadataBytes),
                )
            fixture.snapshot(exact)
            fixture.assertClosed()
            val below =
                listOf(
                    exact.copy(maxFiles = 1),
                    exact.copy(maxFileBytes = 1),
                    exact.copy(maxTotalBytes = exact.maxTotalBytes - 1),
                    exact.copy(maxTotalNameBytes = exact.maxTotalNameBytes - 1),
                    exact.copy(maxSourceIdBytes = exact.maxSourceIdBytes - 1),
                    exact.copy(maxListedEntries = exact.maxListedEntries - 1),
                    exact.copy(maxMetadataBytes = exact.maxMetadataBytes - 1),
                )
            for (limits in below) {
                val port = FakePort().apply { rows.getValue(ROOT).add(file("foreign", "foreign sibling", null)) }
                assertFailure(port, CaptureError.LimitExceeded, limits)
            }
            val huge =
                FakePort().apply {
                    rows.getValue(JOURNAL)[0] = file("a", "copy.tmp", PAYLOAD_CEILING + 1)
                }
            assertFailure(
                huge,
                CaptureError.LimitExceeded,
                LIMITS.copy(maxFileBytes = Long.MAX_VALUE, maxTotalBytes = Long.MAX_VALUE),
            )
            assertThat(huge.openCalls).isEqualTo(0)
        }

    @Test
    fun `actual bytes enforce budgets and known zero is not unknown`() =
        runTest {
            val unknown = FakePort().apply { rows.getValue(JOURNAL)[0] = file("a", "copy.tmp", null) }
            unknown.snapshot()
            unknown.assertClosed()
            val oversized = FakePort().apply { rows.getValue(JOURNAL)[0] = file("a", "copy.tmp", null) }
            assertFailure(oversized, CaptureError.LimitExceeded, LIMITS.copy(maxFileBytes = 1))
            val aggregate =
                FakePort().apply {
                    rows.getValue(JOURNAL).replaceAll { it.copy(size = null) }
                }
            assertFailure(aggregate, CaptureError.LimitExceeded, LIMITS.copy(maxTotalBytes = 2))
            for (size in listOf(0L, 1L, TOTAL_BYTES)) {
                val port = FakePort().apply { rows.getValue(JOURNAL)[0] = file("a", "copy.tmp", size) }
                assertFailure(port, CaptureError.IncompleteSource)
            }
        }

    @Test(timeout = TIMEOUT_MS)
    fun `read remote close and nonprogress faults close all resources`() =
        runTest {
            val faults =
                listOf<(FakePort) -> Unit>(
                    { it.readFault = true },
                    { it.remoteFault = true },
                    { it.streamCloseFault = true },
                    { it.noProgress = true },
                )
            for (configure in faults) {
                val port = FakePort().also(configure)
                assertFailure(port, CaptureError.Unavailable)
            }
        }

    @Test
    fun `each later inventory and second read detect complete set changes`() =
        runTest {
            for (phase in listOf(AFTER_FIRST_INVENTORY, AFTER_SECOND_INVENTORY)) {
                val mutations =
                    listOf<(FakePort) -> Unit>(
                        { it.rows.getValue(JOURNAL).removeAt(1) },
                        { it.rows.getValue(JOURNAL)[0] = file("new-id", "copy.tmp", 2) },
                        { it.rows.getValue(JOURNAL)[0] = file("a", "renamed", 2) },
                        { it.rows.getValue(JOURNAL)[0] = file("a", "copy.tmp", null) },
                        {
                            it.rows.getValue(ROOT)[0] = PlnmEntry("new-plinth", ".plinth", DIRECTORY, 0, null)
                            it.rows["new-plinth"] = it.rows.getValue(PLINTH).toMutableList()
                        },
                    )
                for (mutate in mutations) {
                    val port = FakePort()
                    port.beforeList = { call, _ -> if (call == phase) mutate(port) }
                    assertFailure(port, CaptureError.ChangedDuringRead)
                }
            }
            val marker = FakePort()
            marker.beforeOpen = { call, _ ->
                if (call == FIRST_SECOND_READ) marker.bodies["b"] = byteArrayOf(2)
            }
            assertFailure(marker, CaptureError.ChangedDuringRead)
        }

    @Test
    fun `permutations match but changed marker ids names chain and bytes do not`() =
        runTest {
            val port = FakePort()
            val capture = StrictPlnmCapture(port)
            val expected = port.snapshot()
            port.reverse = true
            assertThat(capture.recheck(expected)).isEqualTo(RecheckResult.Match)
            port.bodies["b"] = byteArrayOf(2)
            assertThat(capture.recheck(expected)).isEqualTo(RecheckResult.Changed)
            port.bodies["b"] = byteArrayOf(1)
            assertThat(capture.recheck(expected)).isEqualTo(RecheckResult.Match)
            port.rows.getValue(JOURNAL)[0] = file("new-id", "copy.tmp", 2)
            port.bodies["new-id"] = byteArrayOf(1, 2)
            assertThat(capture.recheck(expected)).isEqualTo(RecheckResult.Changed)
            port.rows.getValue(JOURNAL)[0] = file("a", "renamed", 2)
            assertThat(capture.recheck(expected)).isEqualTo(RecheckResult.Changed)
            port.rows.getValue(JOURNAL)[0] = file("a", "copy.tmp", 2)
            port.root = "new-root"
            port.rows[port.root] = port.rows.getValue(ROOT).toMutableList()
            assertThat(capture.recheck(expected)).isEqualTo(RecheckResult.Changed)
            port.root = ROOT
            assertThat(capture.recheck(expected)).isEqualTo(RecheckResult.Match)
            port.assertClosed()
        }

    @Test
    fun `exported mutation failure and cancellation cannot replace the expected snapshot`() =
        runTest {
            val port = FakePort()
            val capture = StrictPlnmCapture(port)
            val expected = port.snapshot()
            expected.files().forEach { it.bytes.fill(0) }
            val exported = expected.files()
            if (exported is MutableList<*>) {
                try {
                    exported.clear()
                } catch (_: UnsupportedOperationException) {
                    // An immutable exported container is also permitted.
                }
            }
            port.beforeOpen = { _, _ -> throw IOException("private file") }
            assertThat(capture.recheck(expected)).isEqualTo(RecheckResult.Failure(CaptureError.Unavailable))
            port.beforeOpen = { _, _ -> throw CancellationException("cancel") }
            try {
                capture.recheck(expected)
                throw AssertionError("cancellation was converted into a result")
            } catch (_: CancellationException) {
                port.assertClosed()
            }
            port.beforeOpen = { _, _ -> }
            assertThat(capture.recheck(expected)).isEqualTo(RecheckResult.Match)
            assertThat(expected.files().first { it.documentId == "a" }.bytes).isEqualTo(byteArrayOf(1, 2))
            port.assertClosed()
        }

    @Test
    fun `cancellation on the final close prevents success`() =
        runTest {
            val port = FakePort()
            var returned = false
            val attempt =
                async(start = CoroutineStart.LAZY) {
                    StrictPlnmCapture(port).capture(TREE, LIMITS)
                    returned = true
                }
            port.afterListClose = { if (port.listCalls == LIST_CALLS) attempt.cancel() }
            attempt.start()
            attempt.join()
            assertThat(attempt.isCancelled).isTrue()
            assertThat(returned).isFalse()
            port.assertClosed()
        }

    private suspend fun FakePort.snapshot(limits: CaptureLimits = LIMITS): CapturedPlnmSet {
        val result = StrictPlnmCapture(this).capture(TREE, limits)
        assertThat(result).isInstanceOf(CaptureResult.Success::class.java)
        return (result as CaptureResult.Success).snapshot
    }

    private suspend fun assertFailure(
        port: FakePort,
        reason: CaptureError,
        limits: CaptureLimits = LIMITS,
    ) {
        assertThat(StrictPlnmCapture(port).capture(TREE, limits)).isEqualTo(CaptureResult.Failure(reason))
        port.assertClosed()
    }

    private class FakePort : PlnmReadPort {
        var root = ROOT
        val rows =
            mutableMapOf(
                ROOT to mutableListOf(PlnmEntry(PLINTH, ".plinth", DIRECTORY, 0, null)),
                PLINTH to mutableListOf(PlnmEntry(JOURNAL, "journal", DIRECTORY, 0, null)),
                JOURNAL to mutableListOf(file("a", "copy.tmp", 2), file("b", "marker.unknown", 1)),
            )
        val bodies = mutableMapOf("a" to byteArrayOf(1, 2), "b" to byteArrayOf(1))
        var listCalls = 0
        var openCalls = 0
        var listsCreated = 0
        var listsClosed = 0
        var streamsCreated = 0
        var streamsClosed = 0
        var checked = 0
        var reverse = false
        var loadingEarly = false
        var loadingLate = false
        var errorEarly = false
        var errorLate = false
        var listMoveFault = false
        var listCloseFault = false
        var readFault = false
        var remoteFault = false
        var streamCloseFault = false
        var noProgress = false
        var beforeList: (Int, String) -> Unit = { _, _ -> }
        var beforeOpen: (Int, String) -> Unit = { _, _ -> }
        var afterListClose: () -> Unit = {}

        override fun rootId(tree: String): String = root

        override fun list(
            tree: String,
            parentId: String,
        ): PlnmListing {
            listCalls++
            beforeList(listCalls, parentId)
            val source = rows[parentId].orEmpty().toList().let { if (reverse) it.reversed() else it }
            listsCreated++
            return object : PlnmListing {
                private var position = 0
                override val loading: Boolean get() = loadingEarly || (loadingLate && position >= source.size)
                override val error: Boolean get() = errorEarly || (errorLate && position >= source.size)

                override fun next(): PlnmEntry? {
                    if (listMoveFault && position > 0) throw IOException("late cursor fault")
                    return if (position < source.size) source[position++] else null
                }

                override fun close() {
                    listsClosed++
                    afterListClose()
                    if (listCloseFault) throw IOException("cursor close fault")
                }
            }
        }

        override fun open(
            tree: String,
            documentId: String,
        ): PlnmReadHandle {
            openCalls++
            beforeOpen(openCalls, documentId)
            val input = ByteArrayInputStream(requireNotNull(bodies[documentId]).copyOf())
            streamsCreated++
            return object : PlnmReadHandle() {
                override fun read(): Int {
                    if (noProgress || (readFault && input.available() == 0)) throw IOException("read fault")
                    return input.read()
                }

                override fun read(
                    bytes: ByteArray,
                    offset: Int,
                    length: Int,
                ): Int {
                    if (noProgress) return 0
                    if (readFault && input.available() == 0) throw IOException("read fault after bytes")
                    return input.read(bytes, offset, length)
                }

                override fun checkError() {
                    checked++
                    if (remoteFault) throw IOException("remote error after EOF")
                }

                override fun close() {
                    streamsClosed++
                    input.close()
                    if (streamCloseFault) throw IOException("stream close fault")
                }
            }
        }

        fun assertClosed() {
            assertThat(listsClosed).isEqualTo(listsCreated)
            assertThat(streamsClosed).isEqualTo(streamsCreated)
        }
    }

    private companion object {
        const val TREE = "content://capture.test/tree/root"
        const val ROOT = "root"
        const val PLINTH = "plinth"
        const val JOURNAL = "journal"
        const val DIRECTORY = "vnd.android.document/directory"
        const val VIRTUAL = 512
        const val PARTIAL = 8192
        const val LIST_CALLS = 9
        const val READ_CALLS = 4
        const val AFTER_FIRST_INVENTORY = 4
        const val AFTER_SECOND_INVENTORY = 7
        const val FIRST_SECOND_READ = 3
        const val TOTAL_BYTES = 3L
        const val PAYLOAD_CEILING = 268435456L
        const val TIMEOUT_MS = 5000L
        val LIMITS = CaptureLimits(16, 1048576, 4194304, 4096, 4096, 128, 65536)

        fun file(
            id: String?,
            name: String?,
            size: Long?,
        ): PlnmEntry = PlnmEntry(id, name, "application/octet-stream", 0, size)

        fun utf8(value: String): Long = value.toByteArray(Charsets.UTF_8).size.toLong()

        fun sourceId(vararg parts: String): String = parts.joinToString("") { "${utf8(it)}:$it" }

        fun metadataBytes(entry: PlnmEntry): Long =
            listOf(entry.documentId, entry.name, entry.mimeType).sumOf { utf8(requireNotNull(it)) }
    }
}
