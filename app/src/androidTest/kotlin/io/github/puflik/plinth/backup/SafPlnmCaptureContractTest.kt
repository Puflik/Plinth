package io.github.puflik.plinth.backup

import android.content.ContentProvider
import android.content.ContentResolver
import android.content.ContentValues
import android.content.pm.ProviderInfo
import android.database.Cursor
import android.database.MatrixCursor
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.CancellationSignal
import android.os.OperationCanceledException
import android.os.ParcelFileDescriptor
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import androidx.test.platform.app.InstrumentationRegistry
import com.google.common.truth.Truth.assertThat
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.async
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Test
import java.io.File
import java.io.IOException
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit

class SafPlnmCaptureContractTest {
    @Test
    fun complete_raw_files_are_read_twice_on_the_requested_dispatcher() =
        runBlocking {
            withProvider { provider, capture ->
                val snapshot = success(capture)
                assertThat(snapshot.files().map { it.name }).containsExactly("copy.tmp", "marker.unknown")
                assertThat(snapshot.files().first { it.documentId == "a" }.bytes).isEqualTo(byteArrayOf(1, 2))
                assertThat(provider.modes).containsExactly("r", "r", "r", "r")
                assertThat(provider.queries).isEqualTo(QUERY_COUNT)
                assertThat(provider.threads).containsExactly(IO_THREAD)
                assertThat(provider.writes).isEqualTo(0)
                provider.assertClosed()
                assertThat(capture.recheck(snapshot)).isEqualTo(RecheckResult.Match)
                provider.assertClosed()
            }
        }

    @Test
    fun complete_empty_journal_is_success_but_null_query_and_null_open_are_failures() =
        runBlocking {
            withProvider { provider, capture ->
                provider.empty = true
                assertThat(success(capture).files()).isEmpty()
                provider.assertClosed()
                provider.empty = false
                provider.fault = Fault.NULL_QUERY
                assertThat(capture.capture(TREE, LIMITS))
                    .isEqualTo(CaptureResult.Failure(CaptureError.IncompleteSource))
                provider.fault = Fault.NULL_OPEN
                assertThat(capture.capture(TREE, LIMITS))
                    .isEqualTo(CaptureResult.Failure(CaptureError.Unavailable))
                provider.assertClosed()
            }
        }

    @Test
    fun real_cursor_extras_columns_motion_and_close_are_strict() =
        runBlocking {
            val cases =
                listOf(
                    Fault.LOADING to CaptureError.IncompleteSource,
                    Fault.ERROR to CaptureError.IncompleteSource,
                    Fault.LOADING_LATE to CaptureError.IncompleteSource,
                    Fault.ERROR_LATE to CaptureError.IncompleteSource,
                    Fault.MISSING_COLUMN to CaptureError.IncompleteSource,
                    Fault.NULL_FIELD to CaptureError.IncompleteSource,
                    Fault.DUPLICATE to CaptureError.AmbiguousInventory,
                    Fault.MOVE to CaptureError.Unavailable,
                    Fault.CLOSE to CaptureError.Unavailable,
                )
            for ((fault, reason) in cases) {
                withProvider { provider, capture ->
                    provider.fault = fault
                    assertThat(capture.capture(TREE, LIMITS)).isEqualTo(CaptureResult.Failure(reason))
                    provider.assertClosed()
                    assertThat(provider.writes).isEqualTo(0)
                }
            }
        }

    @Test
    fun remote_pipe_security_and_uncancelled_operation_cancelled_errors_never_succeed() =
        runBlocking {
            for (fault in listOf(Fault.REMOTE, Fault.SECURITY, Fault.OPERATION_CANCELLED)) {
                withProvider { provider, capture ->
                    provider.fault = fault
                    assertThat(capture.capture(TREE, LIMITS))
                        .isEqualTo(CaptureResult.Failure(CaptureError.Unavailable))
                    provider.assertClosed()
                    provider.fault = Fault.NONE
                    success(capture)
                    provider.assertClosed()
                }
            }
        }

    @Test
    fun query_and_late_successful_open_are_cancelled_before_the_blocking_call_returns() =
        runBlocking {
            for (stage in listOf(Block.QUERY, Block.OPEN)) {
                withProvider { provider, capture ->
                    provider.block = stage
                    var returned = false
                    val attempt =
                        async(Dispatchers.Default) {
                            capture.capture(TREE, LIMITS)
                            returned = true
                        }
                    try {
                        assertThat(provider.entered.await(WAIT_SECONDS, TimeUnit.SECONDS)).isTrue()
                        attempt.cancel()
                        assertThat(provider.cancelled.await(WAIT_SECONDS, TimeUnit.SECONDS)).isTrue()
                    } finally {
                        provider.release.countDown()
                        withTimeout(TIMEOUT_MS) { attempt.cancelAndJoin() }
                    }
                    assertThat(returned).isFalse()
                    provider.assertClosed()
                    provider.block = Block.NONE
                    success(capture)
                    provider.assertClosed()
                }
            }
        }

    @Test
    fun blocked_raw_read_is_cancelled_and_closed_without_waiting_for_eof() =
        runBlocking {
            withProvider { provider, capture ->
                provider.block = Block.READ
                var returned = false
                val attempt =
                    async(Dispatchers.Default) {
                        capture.capture(TREE, LIMITS)
                        returned = true
                    }
                try {
                    assertThat(provider.entered.await(WAIT_SECONDS, TimeUnit.SECONDS)).isTrue()
                    attempt.cancel()
                    withTimeout(TIMEOUT_MS) { attempt.join() }
                    assertThat(returned).isFalse()
                    provider.assertClosed()
                } finally {
                    provider.writers.forEach { it.close() }
                    withTimeout(TIMEOUT_MS) { attempt.cancelAndJoin() }
                }
            }
        }

    @Test
    fun invalid_uris_do_not_query_or_open_the_provider() =
        runBlocking {
            withProvider { provider, capture ->
                for (tree in listOf(
                    "file:///tree/root",
                    "content:///tree/root",
                    "content://capture.test/document/root",
                )) {
                    assertThat(
                        capture.capture(tree, LIMITS),
                    ).isEqualTo(CaptureResult.Failure(CaptureError.InvalidSource))
                }
                assertThat(provider.queries).isEqualTo(0)
                assertThat(provider.modes).isEmpty()
            }
        }

    private suspend fun success(capture: PlnmCapture): CapturedPlnmSet {
        val result = capture.capture(TREE, LIMITS)
        assertThat(result).isInstanceOf(CaptureResult.Success::class.java)
        return (result as CaptureResult.Success).snapshot
    }

    private suspend fun withProvider(block: suspend (TestProvider, PlnmCapture) -> Unit) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) error("This component test requires an API 29+ AVD")
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val provider = TestProvider(context.cacheDir)
        provider.attachInfo(context, ProviderInfo().apply { authority = AUTHORITY })
        val executor = Executors.newSingleThreadExecutor { Thread(it, IO_THREAD) }
        executor.asCoroutineDispatcher().use { io ->
            try {
                block(provider, SafPlnmCapture(ContentResolver.wrap(provider), io))
            } finally {
                provider.release.countDown()
                provider.descriptors.forEach { it.close() }
                provider.writers.forEach { it.close() }
            }
        }
    }

    private enum class Fault {
        NONE,
        NULL_QUERY,
        NULL_OPEN,
        LOADING,
        ERROR,
        LOADING_LATE,
        ERROR_LATE,
        MISSING_COLUMN,
        NULL_FIELD,
        DUPLICATE,
        MOVE,
        CLOSE,
        REMOTE,
        SECURITY,
        OPERATION_CANCELLED,
    }

    private enum class Block { NONE, QUERY, OPEN, READ }

    private class TestProvider(
        private val cache: File,
    ) : ContentProvider() {
        var fault = Fault.NONE
        var block = Block.NONE
        var empty = false
        var queries = 0
        var cursors = 0
        var closedCursors = 0
        var writes = 0
        val modes = mutableListOf<String>()
        val threads = mutableSetOf<String>()
        val descriptors = mutableListOf<ParcelFileDescriptor>()
        val writers = mutableListOf<ParcelFileDescriptor>()
        val entered = CountDownLatch(1)
        val cancelled = CountDownLatch(1)
        val release = CountDownLatch(1)

        override fun onCreate(): Boolean = true

        override fun getType(uri: Uri): String = MIME

        override fun query(
            uri: Uri,
            projection: Array<out String>?,
            selection: String?,
            selectionArgs: Array<out String>?,
            sortOrder: String?,
        ): Cursor? = query(uri, projection, selection, selectionArgs, sortOrder, null)

        override fun query(
            uri: Uri,
            projection: Array<out String>?,
            selection: String?,
            selectionArgs: Array<out String>?,
            sortOrder: String?,
            cancellationSignal: CancellationSignal?,
        ): Cursor? {
            threads.add(Thread.currentThread().name)
            check(selection == null && selectionArgs == null && sortOrder == null)
            queries++
            gate(Block.QUERY, cancellationSignal)
            if (fault == Fault.NULL_QUERY) return null
            val parent = DocumentsContract.getDocumentId(uri)
            val columns =
                (projection?.toList() ?: COLUMNS)
                    .filterNot {
                        fault == Fault.MISSING_COLUMN && it == Document.COLUMN_FLAGS
                    }.toTypedArray()
            val cursor = TestCursor(columns, parent == "journal")
            for (row in rows(parent)) cursor.addRow(columns.map { row[it] })
            cursors++
            return cursor
        }

        private fun rows(parent: String): List<Map<String, Any?>> =
            when (parent) {
                "root" -> listOf(row("plinth", ".plinth", Document.MIME_TYPE_DIR, null))
                "plinth" -> listOf(row("journal", "journal", Document.MIME_TYPE_DIR, null))
                "journal" -> journalRows()
                else -> error("unexpected document id")
            }

        private fun journalRows(): List<Map<String, Any?>> {
            if (empty) return emptyList()
            val first = row("a", "copy.tmp", MIME, 2L).toMutableMap()
            if (fault == Fault.NULL_FIELD) first[Document.COLUMN_DISPLAY_NAME] = null
            val secondId = if (fault == Fault.DUPLICATE) "a" else "b"
            return listOf(first, row(secondId, "marker.unknown", MIME, 1L))
        }

        private inner class TestCursor(
            columns: Array<String>,
            private val journal: Boolean,
        ) : MatrixCursor(columns) {
            override fun getExtras(): Bundle =
                Bundle().apply {
                    val late = position >= count
                    if (journal) {
                        if (fault == Fault.LOADING || (fault == Fault.LOADING_LATE && late)) {
                            putBoolean(DocumentsContract.EXTRA_LOADING, true)
                        }
                        if (fault == Fault.ERROR || (fault == Fault.ERROR_LATE && late)) {
                            putString(DocumentsContract.EXTRA_ERROR, "opaque failure")
                        }
                    }
                }

            override fun onMove(
                oldPosition: Int,
                newPosition: Int,
            ): Boolean {
                if (journal && fault == Fault.MOVE && newPosition > 0) throw IOException("late cursor failure")
                return true
            }

            override fun close() {
                closedCursors++
                super.close()
                if (journal && fault == Fault.CLOSE) throw IOException("cursor close failure")
            }
        }

        override fun openFile(
            uri: Uri,
            mode: String,
        ): ParcelFileDescriptor? = openFile(uri, mode, null)

        override fun openFile(
            uri: Uri,
            mode: String,
            signal: CancellationSignal?,
        ): ParcelFileDescriptor? {
            threads.add(Thread.currentThread().name)
            modes.add(mode)
            check(mode == "r")
            gate(Block.OPEN, signal)
            when (fault) {
                Fault.NULL_OPEN -> return null
                Fault.SECURITY -> throw SecurityException("private URI")
                Fault.OPERATION_CANCELLED -> throw OperationCanceledException("not coroutine cancellation")
                else -> Unit
            }
            val descriptor =
                if (fault == Fault.REMOTE || block == Block.READ) {
                    val pipe = ParcelFileDescriptor.createReliablePipe()
                    if (fault == Fault.REMOTE) pipe[1].closeWithError("opaque remote failure") else writers.add(pipe[1])
                    pipe[0]
                } else {
                    val file = File.createTempFile("saf-capture-contract-", ".bin", cache)
                    try {
                        val bytes =
                            if (DocumentsContract.getDocumentId(uri) ==
                                "a"
                            ) {
                                byteArrayOf(1, 2)
                            } else {
                                byteArrayOf(1)
                            }
                        file.writeBytes(bytes)
                        ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY)
                    } finally {
                        check(file.delete())
                    }
                }
            descriptors.add(descriptor)
            if (block == Block.READ) entered.countDown()
            return descriptor
        }

        private fun gate(
            stage: Block,
            signal: CancellationSignal?,
        ) {
            check(signal != null)
            if (block != stage) return
            signal.setOnCancelListener {
                cancelled.countDown()
                release.countDown()
            }
            entered.countDown()
            check(release.await(WAIT_SECONDS, TimeUnit.SECONDS))
            // Deliberately return a late successful resource after cancellation.
        }

        override fun insert(
            uri: Uri,
            values: ContentValues?,
        ): Uri? {
            writes++
            throw AssertionError("read-only capture called insert")
        }

        override fun update(
            uri: Uri,
            values: ContentValues?,
            selection: String?,
            args: Array<out String>?,
        ): Int {
            writes++
            throw AssertionError("read-only capture called update")
        }

        override fun delete(
            uri: Uri,
            selection: String?,
            args: Array<out String>?,
        ): Int {
            writes++
            throw AssertionError("read-only capture called delete")
        }

        fun assertClosed() {
            assertThat(closedCursors).isEqualTo(cursors)
            for (descriptor in descriptors) {
                assertThat(descriptor.fileDescriptor.valid()).isFalse()
            }
        }
    }

    private companion object {
        const val AUTHORITY = "capture.test"
        const val TREE = "content://capture.test/tree/root"
        const val MIME = "application/octet-stream"
        const val IO_THREAD = "saf-capture-contract-io"
        const val QUERY_COUNT = 9
        const val WAIT_SECONDS = 5L
        const val TIMEOUT_MS = 10000L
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
