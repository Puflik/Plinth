package io.github.puflik.plinth.ffi

import android.content.ContentProvider
import android.content.ContentResolver
import android.content.ContentValues
import android.content.pm.ProviderInfo
import android.database.Cursor
import android.database.MatrixCursor
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.ParcelFileDescriptor
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import androidx.test.platform.app.InstrumentationRegistry
import com.google.common.truth.Truth.assertThat
import io.github.puflik.plinth.backup.CaptureError
import io.github.puflik.plinth.backup.CaptureLimits
import io.github.puflik.plinth.backup.CaptureResult
import io.github.puflik.plinth.backup.CapturedPlnmSet
import io.github.puflik.plinth.backup.PlnmCapture
import io.github.puflik.plinth.backup.SafPlnmCapture
import io.github.puflik.plinth.core.CoreProblem
import io.github.puflik.plinth.ffi.generated.PlnmPreview
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.runBlocking
import org.junit.Test
import java.io.File
import java.util.concurrent.Executors

class SafPlnmPreviewContractTest {
    @Test
    fun full_real_SAF_set_reaches_default_Rust_factory_with_exact_summary() =
        runBlocking {
            withProvider { fixture ->
                val baseline = fixture.snapshot()
                val queries = fixture.provider.queries
                val result = PlnmPreviewBridge(fixture.capture, fixture.worker).inspect(baseline)
                assertThat(result).isInstanceOf(PlnmInspectResult.Ready::class.java)
                assertSummary((result as PlnmInspectResult.Ready).proposal.summary())
                assertThat(fixture.provider.queries).isEqualTo(queries)
                assertThat(fixture.provider.modes).hasSize(READS)
                fixture.assertClean()
            }
        }

    @Test
    fun permutation_matches_after_one_capture_and_all_real_native_handles_close() =
        runBlocking {
            withProvider { fixture ->
                val proposal = fixture.proposal()
                assertSummary(proposal.summary())
                assertThat(fixture.handles).hasSize(1)
                fixture.assertClean()
                fixture.provider.entries = fixture.provider.entries.reversed()
                val queries = fixture.provider.queries
                val reads = fixture.provider.modes.size
                assertThat(proposal.recheck()).isEqualTo(PlnmProposalRecheck.Match)
                assertThat(fixture.provider.queries - queries).isEqualTo(QUERIES)
                assertThat(fixture.provider.modes.size - reads).isEqualTo(READS)
                assertThat(fixture.handles).hasSize(2)
                fixture.assertClean()
            }
        }

    @Test
    fun ID_only_replacement_deletion_name_and_chain_change_never_promote_baseline() =
        runBlocking {
            withProvider { fixture ->
                val original = fixture.provider.entries
                val proposal = fixture.proposal()
                fixture.provider.entries = original.map { it.copy(id = "new-" + it.id) }
                assertThat(proposal.recheck()).isEqualTo(PlnmProposalRecheck.Changed)
                fixture.provider.entries = original.filterNot { it.id == "ancestor" }
                assertThat(proposal.recheck()).isEqualTo(PlnmProposalRecheck.Changed)
                fixture.provider.entries =
                    original.map { if (it.id == "marker") it.copy(name = "renamed.tmp") else it }
                assertThat(proposal.recheck()).isEqualTo(PlnmProposalRecheck.Changed)
                fixture.provider.entries = original
                fixture.provider.journalId = "other-journal"
                assertThat(proposal.recheck()).isEqualTo(PlnmProposalRecheck.Changed)
                fixture.provider.journalId = "journal"
                assertThat(proposal.recheck()).isEqualTo(PlnmProposalRecheck.Match)
                assertSummary(proposal.summary())
                fixture.assertClean()
            }
        }

    @Test
    fun corrupt_unselected_copy_is_native_failure_during_inspect_and_recheck_then_original_matches() =
        runBlocking {
            withProvider { fixture ->
                val original = fixture.provider.entries
                val proposal = fixture.proposal()
                fixture.provider.entries =
                    original.map { if (it.id == "ancestor") it.copy(bytes = it.bytes.copyOf(TRUNCATED)) else it }
                val captured = fixture.snapshot()
                assertThat(fixture.bridge.inspect(captured)).isEqualTo(
                    PlnmInspectResult.Failure(PlnmPreviewFailure.Native(CoreProblem.UNAVAILABLE)),
                )
                assertThat(proposal.recheck()).isEqualTo(
                    PlnmProposalRecheck.Failure(PlnmPreviewFailure.Native(CoreProblem.UNAVAILABLE)),
                )
                fixture.assertClean()
                fixture.provider.entries = original
                assertThat(proposal.recheck()).isEqualTo(PlnmProposalRecheck.Match)
                assertSummary(proposal.summary())
                fixture.assertClean()
            }
        }

    @Test
    fun complete_empty_capture_is_native_failure_during_inspect_and_changed_recheck() =
        runBlocking {
            withProvider { fixture ->
                val original = fixture.provider.entries
                val proposal = fixture.proposal()
                fixture.provider.entries = emptyList()
                val empty = fixture.snapshot()
                assertThat(empty.files()).isEmpty()
                assertThat(fixture.bridge.inspect(empty)).isEqualTo(
                    PlnmInspectResult.Failure(PlnmPreviewFailure.Native(CoreProblem.UNAVAILABLE)),
                )
                assertThat(proposal.recheck()).isEqualTo(
                    PlnmProposalRecheck.Failure(PlnmPreviewFailure.Native(CoreProblem.UNAVAILABLE)),
                )
                fixture.provider.entries = original
                assertThat(proposal.recheck()).isEqualTo(PlnmProposalRecheck.Match)
                fixture.assertClean()
            }
        }

    @Test
    fun query_loading_and_read_failure_preserve_capture_reason_without_native_allocation() =
        runBlocking {
            withProvider { fixture ->
                val proposal = fixture.proposal()
                for ((fault, reason) in listOf(
                    Fault.QUERY to CaptureError.IncompleteSource,
                    Fault.LOADING to CaptureError.IncompleteSource,
                    Fault.READ to CaptureError.Unavailable,
                )) {
                    fixture.provider.fault = fault
                    assertThat(proposal.recheck()).isEqualTo(
                        PlnmProposalRecheck.Failure(PlnmPreviewFailure.Capture(reason)),
                    )
                    assertThat(fixture.handles).hasSize(1)
                    fixture.assertClean()
                }
                fixture.provider.fault = Fault.NONE
                assertThat(proposal.recheck()).isEqualTo(PlnmProposalRecheck.Match)
                fixture.assertClean()
            }
        }

    @Test
    fun UTF8_and_zero_budgets_are_enforced_by_real_Rust_without_signed_narrowing() =
        runBlocking {
            withProvider { fixture ->
                val baseline = fixture.snapshot()
                val nameBytes =
                    baseline.files().sumOf {
                        it.name
                            .toByteArray(Charsets.UTF_8)
                            .size
                            .toLong()
                    }
                val sourceBytes =
                    baseline.sourceId
                        .toByteArray(Charsets.UTF_8)
                        .size
                        .toLong()
                val cases =
                    listOf(
                        LIMITS.copy(maxFiles = 0),
                        LIMITS.copy(maxTotalBytes = 0),
                        LIMITS.copy(maxTotalNameBytes = nameBytes - 1),
                        LIMITS.copy(maxSourceIdBytes = sourceBytes - 1),
                    )
                for (limits in cases) {
                    val bounded =
                        CapturedPlnmSet(
                            baseline.tree,
                            baseline.rootId,
                            baseline.plinthId,
                            baseline.journalId,
                            baseline.sourceId,
                            limits,
                            baseline.files(),
                        )
                    assertThat(fixture.bridge.inspect(bounded)).isEqualTo(
                        PlnmInspectResult.Failure(PlnmPreviewFailure.Native(CoreProblem.STORAGE)),
                    )
                }
                fixture.assertClean()
            }
        }

    private fun assertSummary(summary: PlnmPreviewSummary) {
        assertThat(summary.files.map { it.name }).containsExactly(NAMED, MARKER, ANCESTOR).inOrder()
        assertThat(summary.files.map { it.writtenAtMillis })
            .containsExactly(Long.MIN_VALUE, Long.MAX_VALUE, -1L)
            .inOrder()
        assertThat(summary.files.map { it.likes }).containsExactly(1uL, 2uL, 1uL).inOrder()
        assertThat(summary.files.map { it.playlists }).containsExactly(1uL, 0uL, 1uL).inOrder()
        assertThat(summary.files.map { it.plays }).containsExactly(1uL, 0uL, 1uL).inOrder()
        assertThat(summary.files.map { it.relation })
            .containsExactly(
                PlnmPreviewRelation.NAMED_SUPERSEDED,
                PlnmPreviewRelation.UNCLASSIFIED,
                PlnmPreviewRelation.CONTAINED_IN_NAMED_SUPERSEDED,
            ).inOrder()
        assertThat(summary.superseded)
            .containsExactly(
                "01010101-0101-0101-0101-010101010101",
                "04040404-0404-0404-0404-040404040404",
                "09090909-0909-0909-0909-090909090909",
            ).inOrder()
    }

    private suspend fun withProvider(block: suspend (Fixture) -> Unit) {
        check(Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) { "Select an API 30+ emulator" }
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val context = instrumentation.targetContext
        val assets = instrumentation.context.assets
        val entries =
            listOf(
                Entry("marker", MARKER, assets.open("plnm-preview/preview-0.plnm").use { it.readBytes() }),
                Entry("named", NAMED, assets.open("plnm-preview/preview-1.plnm").use { it.readBytes() }),
                Entry("ancestor", ANCESTOR, assets.open("plnm-preview/preview-2.plnm").use { it.readBytes() }),
            )
        val provider = PreviewProvider(context.cacheDir, entries)
        provider.attachInfo(context, ProviderInfo().apply { authority = AUTHORITY })
        Executors.newSingleThreadExecutor { Thread(it, WORKER) }.asCoroutineDispatcher().use { worker ->
            try {
                block(Fixture(provider, SafPlnmCapture(ContentResolver.wrap(provider), worker), worker))
            } finally {
                provider.descriptors.forEach { it.close() }
            }
        }
    }

    private class Fixture(
        val provider: PreviewProvider,
        val capture: PlnmCapture,
        val worker: CoroutineDispatcher,
    ) {
        val handles = mutableListOf<PlnmPreview>()
        val bridge =
            PlnmPreviewBridge(capture, worker) { input, limits ->
                PlnmPreview.inspect(input, limits).also { handles.add(it) }
            }

        suspend fun snapshot(): CapturedPlnmSet {
            val result = capture.capture(TREE, LIMITS)
            assertThat(result).isInstanceOf(CaptureResult.Success::class.java)
            return (result as CaptureResult.Success).snapshot
        }

        suspend fun proposal(): PlnmProposal {
            val result = bridge.inspect(snapshot())
            assertThat(result).isInstanceOf(PlnmInspectResult.Ready::class.java)
            return (result as PlnmInspectResult.Ready).proposal
        }

        fun assertClean() {
            assertThat(provider.closedCursors).isEqualTo(provider.cursors)
            assertThat(provider.writes).isEqualTo(0)
            assertThat(provider.modes.all { it == "r" }).isTrue()
            assertThat(provider.threads).containsExactly(WORKER)
            for (descriptor in provider.descriptors) assertThat(descriptor.fileDescriptor.valid()).isFalse()
            for (handle in handles) assertThat(handle.uniffiIsDestroyed).isTrue()
        }
    }

    private enum class Fault { NONE, QUERY, LOADING, READ }

    private data class Entry(
        val id: String,
        val name: String,
        val bytes: ByteArray,
    )

    private class PreviewProvider(
        private val cache: File,
        var entries: List<Entry>,
    ) : ContentProvider() {
        var journalId = "journal"
        var fault = Fault.NONE
        var queries = 0
        var cursors = 0
        var closedCursors = 0
        var writes = 0
        val modes = mutableListOf<String>()
        val threads = mutableSetOf<String>()
        val descriptors = mutableListOf<ParcelFileDescriptor>()

        override fun onCreate(): Boolean = true

        override fun getType(uri: Uri): String = MIME

        override fun query(
            uri: Uri,
            projection: Array<out String>?,
            selection: String?,
            selectionArgs: Array<out String>?,
            sortOrder: String?,
        ): Cursor? {
            queries++
            threads.add(Thread.currentThread().name)
            check(selection == null && selectionArgs == null && sortOrder == null)
            if (fault == Fault.QUERY) return null
            val columns = projection ?: COLUMNS.toTypedArray()
            val parent = DocumentsContract.getDocumentId(uri)
            val rows =
                when (parent) {
                    "root" -> listOf(row("plinth", ".plinth", Document.MIME_TYPE_DIR, null))
                    "plinth" -> listOf(row(journalId, "journal", Document.MIME_TYPE_DIR, null))
                    journalId -> entries.map { row(it.id, it.name, MIME, it.bytes.size.toLong()) }
                    else -> error("Unexpected document")
                }
            val cursor =
                object : MatrixCursor(columns) {
                    override fun getExtras(): Bundle =
                        Bundle().apply {
                            if (fault == Fault.LOADING) putBoolean(DocumentsContract.EXTRA_LOADING, true)
                        }

                    override fun close() {
                        closedCursors++
                        super.close()
                    }
                }
            for (row in rows) cursor.addRow(columns.map { row[it] })
            cursors++
            return cursor
        }

        override fun openFile(
            uri: Uri,
            mode: String,
        ): ParcelFileDescriptor? {
            threads.add(Thread.currentThread().name)
            modes.add(mode)
            check(mode == "r")
            if (fault == Fault.READ) return null
            val bytes = entries.single { it.id == DocumentsContract.getDocumentId(uri) }.bytes
            val file = File.createTempFile("plnm-preview-contract-", ".bin", cache)
            return try {
                file.writeBytes(bytes)
                ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY).also { descriptors.add(it) }
            } finally {
                check(file.delete())
            }
        }

        override fun insert(
            uri: Uri,
            values: ContentValues?,
        ): Uri? {
            writes++
            error("Read-only preview called insert")
        }

        override fun update(
            uri: Uri,
            values: ContentValues?,
            selection: String?,
            selectionArgs: Array<out String>?,
        ): Int {
            writes++
            error("Read-only preview called update")
        }

        override fun delete(
            uri: Uri,
            selection: String?,
            selectionArgs: Array<out String>?,
        ): Int {
            writes++
            error("Read-only preview called delete")
        }

        override fun call(
            method: String,
            arg: String?,
            extras: Bundle?,
        ): Bundle? {
            writes++
            error("Read-only preview called provider operation")
        }
    }

    private companion object {
        const val AUTHORITY = "preview.contract.test"
        const val TREE = "content://preview.contract.test/tree/root"
        const val MIME = "application/octet-stream"
        const val WORKER = "saf-plnm-preview-worker"
        const val MARKER = "z-маркер.tmp"
        const val NAMED = "01010101-0101-0101-0101-010101010101.journal (1)"
        const val ANCESTOR = "Прошлое (2).unknown"
        const val QUERIES = 9
        const val READS = 6
        const val TRUNCATED = 8
        val LIMITS = CaptureLimits(16, 1048576, 4194304, 4096, 4096, 128, 65536)
        val COLUMNS =
            listOf(
                Document.COLUMN_DOCUMENT_ID,
                Document.COLUMN_DISPLAY_NAME,
                Document.COLUMN_MIME_TYPE,
                Document.COLUMN_FLAGS,
                Document.COLUMN_SIZE,
            )

        fun row(
            id: String,
            name: String,
            mime: String,
            size: Long?,
        ): Map<String, Any?> =
            mapOf(
                Document.COLUMN_DOCUMENT_ID to id,
                Document.COLUMN_DISPLAY_NAME to name,
                Document.COLUMN_MIME_TYPE to mime,
                Document.COLUMN_FLAGS to 0,
                Document.COLUMN_SIZE to size,
            )
    }
}
