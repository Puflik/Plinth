package io.github.puflik.plinth.backup

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import java.io.ByteArrayOutputStream
import java.net.URI
import kotlin.coroutines.CoroutineContext

/** Three complete inventories and two complete payload passes, without platform dependencies. */
class StrictPlnmCapture(
    private val port: PlnmReadPort,
) : PlnmCapture {
    override suspend fun capture(
        tree: String,
        limits: CaptureLimits,
    ): CaptureResult = captureBlocking(tree, limits, currentCoroutineContext())

    override suspend fun recheck(expected: CapturedPlnmSet): RecheckResult =
        expected.compare(capture(expected.tree, expected.limits))

    internal fun captureBlocking(
        tree: String,
        limits: CaptureLimits,
        context: CoroutineContext,
    ): CaptureResult =
        try {
            context.ensureActive()
            validateTree(tree)
            bounded(0, utf8Length(tree), limits.maxSourceIdBytes)
            val first = inventory(tree, limits, context)
            val files = readPass(tree, first.files, limits, context, null)
            if (first != inventory(tree, limits, context)) throw CaptureFault(CaptureError.ChangedDuringRead)
            readPass(tree, first.files, limits, context, files)
            if (first != inventory(tree, limits, context)) throw CaptureFault(CaptureError.ChangedDuringRead)
            context.ensureActive()
            CaptureResult.Success(
                CapturedPlnmSet(tree, first.root, first.plinth, first.journal, first.source, limits, files),
            )
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (failure: CaptureFault) {
            context.ensureActive()
            CaptureResult.Failure(failure.reason)
        } catch (_: Exception) {
            context.ensureActive()
            CaptureResult.Failure(CaptureError.Unavailable)
        }

    private fun inventory(
        tree: String,
        limits: CaptureLimits,
        context: CoroutineContext,
    ): Inventory {
        context.ensureActive()
        val root = port.rootId(tree)
        val budget = InventoryBudget(limits, utf8Length(root))
        val plinth = directory(list(tree, root, budget, context), ".plinth")
        captureRequire(plinth != root, CaptureError.AmbiguousInventory)
        val journal = directory(list(tree, plinth, budget, context), "journal")
        captureRequire(journal != root && journal != plinth, CaptureError.AmbiguousInventory)
        val source = sourceId(tree, root, plinth, journal, limits.maxSourceIdBytes)
        val files = list(tree, journal, budget, context, payload = true)
        return Inventory(root, plinth, journal, source, files.sortedBy { it.name })
    }

    private fun list(
        tree: String,
        parent: String,
        budget: InventoryBudget,
        context: CoroutineContext,
        payload: Boolean = false,
    ): List<PlnmEntry> =
        port.list(tree, parent).use { listing ->
            if (listing.loading || listing.error) throw CaptureFault(CaptureError.IncompleteSource)
            val entries = mutableListOf<PlnmEntry>()
            val names = mutableSetOf<String>()
            val ids = mutableSetOf<String>()
            while (true) {
                context.ensureActive()
                val entry = listing.next() ?: break
                budget.accept(entry, payload)
                if (!names.add(requireNotNull(entry.name)) || !ids.add(requireNotNull(entry.documentId))) {
                    throw CaptureFault(CaptureError.AmbiguousInventory)
                }
                entries.add(entry)
            }
            if (listing.loading || listing.error) throw CaptureFault(CaptureError.IncompleteSource)
            entries
        }

    private fun directory(
        entries: List<PlnmEntry>,
        name: String,
    ): String {
        val entry = entries.singleOrNull { it.name == name } ?: throw CaptureFault(CaptureError.MissingJournal)
        if (entry.mimeType != DIRECTORY || requireNotNull(entry.flags) and VIRTUAL != 0) {
            throw CaptureFault(CaptureError.UnsupportedEntry)
        }
        return requireNotNull(entry.documentId)
    }

    private fun readPass(
        tree: String,
        entries: List<PlnmEntry>,
        limits: CaptureLimits,
        context: CoroutineContext,
        expected: List<CapturedPlnmFile>?,
    ): List<CapturedPlnmFile> {
        val budget = PayloadBudget(limits)
        val files = mutableListOf<CapturedPlnmFile>()
        for ((index, entry) in entries.withIndex()) {
            context.ensureActive()
            val previous = expected?.get(index)
            val bytes = readFile(tree, entry, budget, context, previous)
            if (previous == null) {
                files.add(CapturedPlnmFile(requireNotNull(entry.name), requireNotNull(entry.documentId), bytes))
            }
        }
        return files
    }

    private fun readFile(
        tree: String,
        entry: PlnmEntry,
        budget: PayloadBudget,
        context: CoroutineContext,
        expected: CapturedPlnmFile?,
    ): ByteArray =
        port.open(tree, requireNotNull(entry.documentId)).use { handle ->
            val output = if (expected == null) ByteArrayOutputStream() else null
            val buffer = ByteArray(BUFFER_BYTES)
            var size = 0L
            var changed = false
            while (true) {
                context.ensureActive()
                val count = handle.read(buffer, 0, buffer.size)
                if (count < 0) break
                if (count == 0 || count > buffer.size) throw CaptureFault(CaptureError.Unavailable)
                budget.accept(size, count.toLong())
                if (expected != null && !expected.matches(buffer, size.toInt(), count)) changed = true
                size += count
                output?.write(buffer, 0, count)
            }
            context.ensureActive()
            handle.checkError()
            validateRead(entry, size, expected, changed)
            output?.toByteArray() ?: ByteArray(0)
        }

    private fun validateRead(
        entry: PlnmEntry,
        size: Long,
        expected: CapturedPlnmFile?,
        changed: Boolean,
    ) {
        captureRequire(entry.size == null || size == entry.size, CaptureError.IncompleteSource)
        if (expected != null) {
            captureRequire(!changed && size == expected.byteCount.toLong(), CaptureError.ChangedDuringRead)
        }
    }

    private data class Inventory(
        val root: String,
        val plinth: String,
        val journal: String,
        val source: String,
        val files: List<PlnmEntry>,
    )

    private class InventoryBudget(
        private val limits: CaptureLimits,
        rootBytes: Long,
    ) {
        private var entries = 0
        private var metadata = bounded(0, rootBytes, limits.maxMetadataBytes)
        private var files = 0
        private var names = 0L
        private var knownBytes = 0L

        fun accept(
            entry: PlnmEntry,
            payload: Boolean,
        ) {
            captureRequire(entries < limits.maxListedEntries, CaptureError.LimitExceeded)
            metadata = bounded(metadata, utf8Length(entry.documentId), limits.maxMetadataBytes)
            metadata = bounded(metadata, utf8Length(entry.name), limits.maxMetadataBytes)
            metadata = bounded(metadata, utf8Length(entry.mimeType), limits.maxMetadataBytes)
            val flags = entry.flags ?: throw CaptureFault(CaptureError.IncompleteSource)
            captureRequire(flags and PARTIAL == 0, CaptureError.IncompleteSource)
            captureRequire(entry.size == null || entry.size >= 0, CaptureError.IncompleteSource)
            if (payload) acceptFile(entry)
            entries++
        }

        private fun acceptFile(entry: PlnmEntry) {
            captureRequire(files < limits.maxFiles, CaptureError.LimitExceeded)
            captureRequire(
                entry.mimeType != DIRECTORY && requireNotNull(entry.flags) and VIRTUAL == 0,
                CaptureError.UnsupportedEntry,
            )
            names = bounded(names, utf8Length(entry.name), limits.maxTotalNameBytes)
            entry.size?.let { size ->
                bounded(0, size, minOf(limits.maxFileBytes, Int.MAX_VALUE.toLong()))
                knownBytes = bounded(knownBytes, size, minOf(limits.maxTotalBytes, PAYLOAD_CEILING))
            }
            files++
        }
    }

    private class PayloadBudget(
        private val limits: CaptureLimits,
    ) {
        private var total = 0L

        fun accept(
            fileBytes: Long,
            count: Long,
        ) {
            bounded(fileBytes, count, minOf(limits.maxFileBytes, Int.MAX_VALUE.toLong()))
            total = bounded(total, count, minOf(limits.maxTotalBytes, PAYLOAD_CEILING))
        }
    }

    private companion object {
        const val DIRECTORY = "vnd.android.document/directory"
        const val VIRTUAL = 512
        const val PARTIAL = 8192
        const val PAYLOAD_CEILING = 268435456L
        const val BUFFER_BYTES = 8192
        const val UTF8_ASCII = 0x7f
        const val UTF8_TWO_BYTES = 0x7ff
        const val UTF8_PAIR_BYTES = 4L
        const val UTF8_THREE_BYTES = 3L

        fun bounded(
            current: Long,
            addition: Long,
            limit: Long,
        ): Long {
            if (addition > limit - current) throw CaptureFault(CaptureError.LimitExceeded)
            return current + addition
        }

        fun utf8Length(value: String?): Long {
            if (value.isNullOrEmpty()) throw CaptureFault(CaptureError.IncompleteSource)
            var bytes = 0L
            var index = 0
            while (index < value.length) {
                val char = value[index++]
                bytes +=
                    when {
                        char.isHighSurrogate() -> {
                            captureRequire(
                                index < value.length && value[index++].isLowSurrogate(),
                                CaptureError.IncompleteSource,
                            )
                            UTF8_PAIR_BYTES
                        }
                        char.isLowSurrogate() -> throw CaptureFault(CaptureError.IncompleteSource)
                        char.code <= UTF8_ASCII -> 1L
                        char.code <= UTF8_TWO_BYTES -> 2L
                        else -> UTF8_THREE_BYTES
                    }
            }
            return bytes
        }

        fun validateTree(tree: String) {
            val uri =
                try {
                    URI(tree)
                } catch (_: Exception) {
                    throw CaptureFault(CaptureError.InvalidSource)
                }
            val origin = uri.scheme == "content" && !uri.rawAuthority.isNullOrEmpty()
            val plain = uri.rawQuery == null && uri.rawFragment == null
            captureRequire(
                origin && plain && Regex("/tree/[^/]+").matches(uri.rawPath.orEmpty()),
                CaptureError.InvalidSource,
            )
        }

        fun sourceId(
            tree: String,
            root: String,
            plinth: String,
            journal: String,
            limit: Long,
        ): String {
            val parts = listOf(tree, root, plinth, journal)
            var total = 0L
            for (part in parts) {
                val size = utf8Length(part)
                total = bounded(total, size, limit)
                total = bounded(total, size.toString().length.toLong() + 1L, limit)
            }
            return parts.joinToString("") { "${utf8Length(it)}:$it" }
        }
    }
}
