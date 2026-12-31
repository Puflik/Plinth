package io.github.puflik.plinth.backup

import android.content.ContentResolver
import android.database.Cursor
import android.net.Uri
import android.os.CancellationSignal
import android.os.ParcelFileDescriptor
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import java.io.Closeable
import java.io.IOException
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicReference

/** Read-only raw SAF adapter. Every invocation owns its cancellation signal and active resource. */
class SafPlnmCapture(
    private val resolver: ContentResolver,
    private val io: CoroutineDispatcher,
) : PlnmCapture {
    override suspend fun capture(
        tree: String,
        limits: CaptureLimits,
    ): CaptureResult =
        withContext(io) {
            val context = currentCoroutineContext()
            suspendCancellableCoroutine { continuation ->
                val port = SafReadPort(resolver)
                continuation.invokeOnCancellation { port.cancel() }
                continuation.resumeWith(runCatching { StrictPlnmCapture(port).captureBlocking(tree, limits, context) })
            }
        }

    override suspend fun recheck(expected: CapturedPlnmSet): RecheckResult =
        expected.compare(capture(expected.tree, expected.limits))

    private class SafReadPort(
        private val resolver: ContentResolver,
    ) : PlnmReadPort {
        private val signal = CancellationSignal()
        private val cancelled = AtomicBoolean()
        private val active = AtomicReference<Closeable?>()

        override fun rootId(tree: String): String = DocumentsContract.getTreeDocumentId(Uri.parse(tree))

        override fun list(
            tree: String,
            parentId: String,
        ): PlnmListing {
            val uri = DocumentsContract.buildChildDocumentsUriUsingTree(Uri.parse(tree), parentId)
            val cursor =
                resolver.query(uri, COLUMNS, null, null, null, signal)
                    ?: throw CaptureFault(CaptureError.IncompleteSource)
            return track(SafListing(cursor))
        }

        override fun open(
            tree: String,
            documentId: String,
        ): PlnmReadHandle {
            val uri = DocumentsContract.buildDocumentUriUsingTree(Uri.parse(tree), documentId)
            val descriptor = resolver.openFileDescriptor(uri, "r", signal) ?: throw IOException()
            val handle =
                runCatching { SafReadHandle(descriptor) }.getOrElse { failure ->
                    descriptor.close()
                    throw failure
                }
            return track(handle)
        }

        private fun <T : Closeable> track(resource: T): T {
            active.set(resource)
            if (cancelled.get()) active.getAndSet(null)?.close()
            return resource
        }

        fun cancel() {
            cancelled.set(true)
            // Cancellation must reach a provider even while query/open is still blocked.
            runCatching { signal.cancel() }
            // Closing the actual stream also interrupts an already-started raw read.
            active.getAndSet(null)?.let { resource -> runCatching { resource.close() } }
        }
    }

    private class SafListing(
        private val cursor: Cursor,
    ) : PlnmListing {
        private val closed = AtomicBoolean()
        private val columns by lazy {
            COLUMNS.map { column ->
                val index = cursor.getColumnIndex(column)
                if (index < 0) throw CaptureFault(CaptureError.IncompleteSource)
                index
            }
        }
        override val loading: Boolean get() = cursor.extras.getBoolean(DocumentsContract.EXTRA_LOADING, false)
        override val error: Boolean get() = cursor.extras.containsKey(DocumentsContract.EXTRA_ERROR)

        override fun next(): PlnmEntry? {
            val indices = columns
            if (!cursor.moveToNext()) return null
            val values = indices.take(STRING_COLUMNS).map { if (cursor.isNull(it)) null else cursor.getString(it) }
            val flags = indices[FLAGS_COLUMN].let { if (cursor.isNull(it)) null else cursor.getInt(it) }
            val size = indices[SIZE_COLUMN].let { if (cursor.isNull(it)) null else cursor.getLong(it) }
            return PlnmEntry(values[0], values[1], values[2], flags, size)
        }

        override fun close() {
            if (closed.compareAndSet(false, true)) cursor.close()
        }
    }

    private class SafReadHandle(
        private val descriptor: ParcelFileDescriptor,
    ) : PlnmReadHandle() {
        private val input = ParcelFileDescriptor.AutoCloseInputStream(descriptor)
        private val closed = AtomicBoolean()

        override fun read(): Int = input.read()

        override fun read(
            bytes: ByteArray,
            offset: Int,
            length: Int,
        ): Int = input.read(bytes, offset, length)

        override fun checkError() = descriptor.checkError()

        override fun close() {
            if (closed.compareAndSet(false, true)) input.close()
        }
    }

    private companion object {
        const val STRING_COLUMNS = 3
        const val FLAGS_COLUMN = 3
        const val SIZE_COLUMN = 4
        val COLUMNS =
            arrayOf(
                Document.COLUMN_DOCUMENT_ID,
                Document.COLUMN_DISPLAY_NAME,
                Document.COLUMN_MIME_TYPE,
                Document.COLUMN_FLAGS,
                Document.COLUMN_SIZE,
            )
    }
}
