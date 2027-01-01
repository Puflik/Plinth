package io.github.puflik.plinth.backup

import android.content.ContentProvider
import android.content.ContentResolver
import android.content.ContentValues
import android.content.pm.ProviderInfo
import android.database.Cursor
import android.database.CursorWrapper
import android.database.MatrixCursor
import android.net.Uri
import android.os.Build
import android.os.CancellationSignal
import android.os.ParcelFileDescriptor
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import androidx.test.platform.app.InstrumentationRegistry
import com.google.common.truth.Truth.assertThat
import com.google.common.truth.Truth.assertWithMessage
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.runBlocking
import org.junit.Test
import java.io.File
import java.io.IOException

class SafPlnmCursorTest {
    @Test
    fun journal_false_on_first_or_second_row_never_returns_a_prefix() =
        runBlocking {
            for (fault in listOf(Fault.FALSE_FIRST, Fault.FALSE_SECOND)) {
                withProvider { provider, capture ->
                    provider.fault = fault
                    expectFailure(provider, capture, CaptureError.Unavailable)
                    assertThat(provider.opened).isEqualTo(0)
                    assertThat(provider.visits[JOURNAL]).isEqualTo(1)
                    assertThat(provider.probes.last().moves).isEqualTo(if (fault == Fault.FALSE_FIRST) 1 else 2)
                }
            }
        }

    @Test
    fun directory_false_before_or_after_target_never_accepts_a_partial_listing() =
        runBlocking {
            for (parent in listOf(ROOT, PLINTH)) {
                for (fault in listOf(Fault.FALSE_FIRST, Fault.FALSE_SECOND)) {
                    withProvider { provider, capture ->
                        provider.faultParent = parent
                        provider.fault = fault
                        expectFailure(provider, capture, CaptureError.Unavailable)
                        assertThat(provider.opened).isEqualTo(0)
                        assertThat(provider.visits[JOURNAL]).isNull()
                    }
                }
            }
        }

    @Test
    fun false_in_l1_or_l2_fails_capture_and_closes_earlier_payloads() =
        runBlocking {
            for (visit in listOf(2, 3)) {
                withProvider { provider, capture ->
                    provider.fault = Fault.FALSE_SECOND
                    provider.faultVisit = visit
                    expectFailure(provider, capture, CaptureError.Unavailable)
                    assertThat(provider.visits[JOURNAL]).isEqualTo(visit)
                    assertThat(provider.opened).isEqualTo((visit - 1) * 2)
                    assertThat(provider.probes.size).isEqualTo(visit * 3)
                }
            }
        }

    @Test
    fun recheck_failure_preserves_the_original_reference() =
        runBlocking {
            withProvider { provider, capture ->
                val expected = success(capture)
                val source = expected.sourceId
                provider.assertClosed()
                provider.fault = Fault.FALSE_SECOND
                provider.faultVisit = requireNotNull(provider.visits[JOURNAL]) + 1
                assertThat(capture.recheck(expected)).isEqualTo(RecheckResult.Failure(CaptureError.Unavailable))
                provider.assertClosed()
                provider.fault = Fault.NONE
                assertThat(capture.recheck(expected)).isEqualTo(RecheckResult.Match)
                assertThat(expected.sourceId).isEqualTo(source)
                assertThat(expected.files().map { it.documentId }).containsExactly("a", "b").inOrder()
                assertThat(expected.files().map { it.name }).containsExactly("copy.tmp", "marker.unknown").inOrder()
                assertThat(expected.files()[0].bytes).isEqualTo(byteArrayOf(1, 2))
                assertThat(expected.files()[1].bytes).isEqualTo(byteArrayOf(3))
                provider.assertClosed()
            }
        }

    @Test
    fun count_changes_after_a_row_or_at_eof_are_changed_during_read() =
        runBlocking {
            for (fault in listOf(
                Fault.COUNT_DECREASE_AFTER_ROW,
                Fault.COUNT_INCREASE_AFTER_ROW,
                Fault.COUNT_DECREASE_AT_END,
                Fault.COUNT_INCREASE_AT_END,
            )) {
                withProvider { provider, capture ->
                    provider.fault = fault
                    expectFailure(provider, capture, CaptureError.ChangedDuringRead)
                    assertThat(provider.opened).isEqualTo(0)
                }
            }
        }

    @Test
    fun invalid_counts_and_positions_are_incomplete() =
        runBlocking {
            for (fault in listOf(
                Fault.NEGATIVE_COUNT,
                Fault.INITIAL_POSITION,
                Fault.SKIP_POSITION,
                Fault.REPEAT_POSITION,
                Fault.WRONG_END_POSITION,
                Fault.TRUE_AT_END,
            )) {
                withProvider { provider, capture ->
                    provider.fault = fault
                    expectFailure(provider, capture, CaptureError.IncompleteSource)
                    assertThat(provider.opened).isEqualTo(0)
                }
            }
        }

    @Test
    fun count_and_position_exceptions_close_the_created_cursor() =
        runBlocking {
            for (fault in listOf(
                Fault.THROW_COUNT_INITIAL,
                Fault.THROW_POSITION_INITIAL,
                Fault.THROW_COUNT_END,
                Fault.THROW_POSITION_END,
            )) {
                withProvider { provider, capture ->
                    provider.fault = fault
                    expectFailure(provider, capture, CaptureError.Unavailable)
                    assertThat(provider.opened).isEqualTo(0)
                }
            }
        }

    @Test
    fun real_empty_and_complete_listings_remain_successful_and_order_independent() =
        runBlocking {
            for (count in listOf(0, 2)) {
                withProvider { provider, capture ->
                    provider.journalCount = count
                    provider.alternateOrder = true
                    val snapshot = success(capture)
                    assertThat(snapshot.files().size).isEqualTo(count)
                    assertThat(provider.visits).containsExactly(ROOT, 3, PLINTH, 3, JOURNAL, 3)
                    assertThat(provider.probes.size).isEqualTo(9)
                    for (probe in provider.probes) {
                        assertThat(probe.moves).isEqualTo(probe.rowCount + 1)
                    }
                    assertThat(provider.opened).isEqualTo(count * 2)
                    provider.assertClosed()
                }
            }
        }

    @Test
    fun limits_stop_listing_without_pre_scanning_or_opening_payloads() =
        runBlocking {
            for (limits in listOf(LIMITS.copy(maxFiles = 1), LIMITS.copy(maxListedEntries = 5))) {
                withProvider { provider, capture ->
                    provider.journalCount = 100
                    assertThat(capture.capture(TREE, limits))
                        .isEqualTo(CaptureResult.Failure(CaptureError.LimitExceeded))
                    assertThat(provider.probes.last().moves).isEqualTo(2)
                    assertThat(provider.probes.size).isEqualTo(3)
                    assertThat(provider.opened).isEqualTo(0)
                    provider.assertClosed()
                }
            }
        }

    private suspend fun expectFailure(
        provider: TestProvider,
        capture: PlnmCapture,
        error: CaptureError,
    ) {
        assertWithMessage("${provider.faultParent}/${provider.faultVisit}: ${provider.fault}")
            .that(capture.capture(TREE, LIMITS))
            .isEqualTo(CaptureResult.Failure(error))
        provider.assertClosed()
    }

    private suspend fun success(capture: PlnmCapture): CapturedPlnmSet {
        val result = capture.capture(TREE, LIMITS)
        assertThat(result).isInstanceOf(CaptureResult.Success::class.java)
        return (result as CaptureResult.Success).snapshot
    }

    private suspend fun withProvider(block: suspend (TestProvider, PlnmCapture) -> Unit) {
        check(Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) { "Requires an API 30+ AVD" }
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val provider = TestProvider(context.cacheDir)
        provider.attachInfo(context, ProviderInfo().apply { authority = AUTHORITY })
        try {
            block(provider, SafPlnmCapture(ContentResolver.wrap(provider), Dispatchers.IO))
        } finally {
            provider.descriptors.forEach { it.close() }
        }
    }

    private enum class Fault {
        NONE,
        FALSE_FIRST,
        FALSE_SECOND,
        COUNT_DECREASE_AFTER_ROW,
        COUNT_INCREASE_AFTER_ROW,
        COUNT_DECREASE_AT_END,
        COUNT_INCREASE_AT_END,
        NEGATIVE_COUNT,
        INITIAL_POSITION,
        SKIP_POSITION,
        REPEAT_POSITION,
        WRONG_END_POSITION,
        TRUE_AT_END,
        THROW_COUNT_INITIAL,
        THROW_POSITION_INITIAL,
        THROW_COUNT_END,
        THROW_POSITION_END,
    }

    private class ProbeCursor(
        private val matrix: MatrixCursor,
        private val fault: Fault,
        val rowCount: Int,
    ) : CursorWrapper(matrix) {
        var moves = 0
            private set
        var closed = false
            private set

        override fun moveToNext(): Boolean = moveToPosition(matrix.position + 1)

        override fun moveToPosition(position: Int): Boolean {
            moves++
            val moved = super.moveToPosition(position)
            return moved || (fault == Fault.TRUE_AT_END && position >= rowCount)
        }

        override fun getCount(): Int {
            if (isInitialCountFailure()) throw IOException("initial count")
            if (fault == Fault.THROW_COUNT_END && moves > rowCount) throw IOException("EOF count")
            return when {
                fault == Fault.NEGATIVE_COUNT -> -1
                fault == Fault.COUNT_DECREASE_AFTER_ROW && moves >= 1 -> rowCount - 1
                fault == Fault.COUNT_INCREASE_AFTER_ROW && moves >= 1 -> rowCount + 1
                fault == Fault.COUNT_DECREASE_AT_END && moves > rowCount -> rowCount - 1
                fault == Fault.COUNT_INCREASE_AT_END && moves > rowCount -> rowCount + 1
                else -> super.getCount()
            }
        }

        private fun isInitialCountFailure(): Boolean = fault == Fault.THROW_COUNT_INITIAL && moves == 0

        override fun getPosition(): Int {
            if (fault == Fault.THROW_POSITION_INITIAL && moves == 0) throw IOException("initial position")
            if (fault == Fault.THROW_POSITION_END && moves > rowCount) throw IOException("EOF position")
            return when {
                fault == Fault.INITIAL_POSITION && moves == 0 -> 0
                fault == Fault.SKIP_POSITION && moves == 1 -> 1
                fault == Fault.REPEAT_POSITION && moves == 2 -> 0
                fault == Fault.WRONG_END_POSITION && moves > rowCount -> rowCount - 1
                else -> super.getPosition()
            }
        }

        override fun close() {
            closed = true
            super.close()
        }
    }

    private class TestProvider(
        private val cache: File,
    ) : ContentProvider() {
        var fault = Fault.NONE
        var faultParent = JOURNAL
        var faultVisit = 0
        var journalCount = 2
        var alternateOrder = false
        var opened = 0
        val visits = mutableMapOf<String, Int>()
        val probes = mutableListOf<ProbeCursor>()
        val descriptors = mutableListOf<ParcelFileDescriptor>()

        override fun onCreate(): Boolean = true

        override fun getType(uri: Uri): String = MIME

        override fun query(
            uri: Uri,
            projection: Array<out String>?,
            selection: String?,
            selectionArgs: Array<out String>?,
            sortOrder: String?,
        ): Cursor = query(uri, projection, selection, selectionArgs, sortOrder, null)

        override fun query(
            uri: Uri,
            projection: Array<out String>?,
            selection: String?,
            selectionArgs: Array<out String>?,
            sortOrder: String?,
            cancellationSignal: CancellationSignal?,
        ): Cursor {
            val parent = DocumentsContract.getDocumentId(uri)
            val visit = (visits[parent] ?: 0) + 1
            visits[parent] = visit
            val activeFault =
                if (parent == faultParent && (faultVisit == 0 || visit == faultVisit)) fault else Fault.NONE
            val columns = projection ?: COLUMNS
            val matrix =
                object : MatrixCursor(columns) {
                    override fun onMove(
                        oldPosition: Int,
                        newPosition: Int,
                    ): Boolean =
                        !(
                            (activeFault == Fault.FALSE_FIRST && newPosition == 0) ||
                                (activeFault == Fault.FALSE_SECOND && newPosition == 1)
                        )
                }
            val rows = rows(parent, visit)
            for (row in rows) matrix.addRow(columns.map { row[it] })
            return ProbeCursor(matrix, activeFault, rows.size).also { probes.add(it) }
        }

        private fun rows(
            parent: String,
            visit: Int,
        ): List<Map<String, Any?>> =
            when (parent) {
                ROOT -> listOf(row(PLINTH, ".plinth", Document.MIME_TYPE_DIR), row("root-other", "other", MIME))
                PLINTH -> listOf(row(JOURNAL, "journal", Document.MIME_TYPE_DIR), row("plinth-other", "other", MIME))
                JOURNAL -> {
                    val rows =
                        (0 until journalCount).map { index ->
                            when (index) {
                                0 -> row("a", "copy.tmp", MIME, 2L)
                                1 -> row("b", "marker.unknown", MIME, 1L)
                                else -> row("entry-$index", "extra-$index", MIME, 1L)
                            }
                        }
                    if (alternateOrder && visit % 2 == 0) rows.reversed() else rows
                }
                else -> error("unexpected parent $parent")
            }

        override fun openFile(
            uri: Uri,
            mode: String,
        ): ParcelFileDescriptor = openFile(uri, mode, null)

        override fun openFile(
            uri: Uri,
            mode: String,
            signal: CancellationSignal?,
        ): ParcelFileDescriptor {
            check(mode == "r")
            opened++
            val file = File.createTempFile("saf-cursor-", ".bin", cache)
            try {
                val bytes = if (DocumentsContract.getDocumentId(uri) == "a") byteArrayOf(1, 2) else byteArrayOf(3)
                file.writeBytes(bytes)
                return ParcelFileDescriptor
                    .open(file, ParcelFileDescriptor.MODE_READ_ONLY)
                    .also { descriptors.add(it) }
            } finally {
                check(file.delete())
            }
        }

        override fun insert(
            uri: Uri,
            values: ContentValues?,
        ): Uri? = throw AssertionError("read-only capture called insert")

        override fun update(
            uri: Uri,
            values: ContentValues?,
            selection: String?,
            selectionArgs: Array<out String>?,
        ): Int = throw AssertionError("read-only capture called update")

        override fun delete(
            uri: Uri,
            selection: String?,
            selectionArgs: Array<out String>?,
        ): Int = throw AssertionError("read-only capture called delete")

        fun assertClosed() {
            for (probe in probes) assertThat(probe.closed).isTrue()
            for (descriptor in descriptors) assertThat(descriptor.fileDescriptor.valid()).isFalse()
        }
    }

    private companion object {
        const val AUTHORITY = "cursor.capture.test"
        const val TREE = "content://cursor.capture.test/tree/root"
        const val ROOT = "root"
        const val PLINTH = "plinth"
        const val JOURNAL = "journal"
        const val MIME = "application/octet-stream"
        val LIMITS = CaptureLimits(16, 1048576, 4194304, 4096, 4096, 128, 65536)
        val COLUMNS =
            arrayOf(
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
            size: Long? = null,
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
