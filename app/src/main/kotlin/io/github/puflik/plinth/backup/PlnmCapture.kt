package io.github.puflik.plinth.backup

import java.io.Closeable
import java.io.InputStream

interface PlnmCapture {
    suspend fun capture(
        tree: String,
        limits: CaptureLimits,
    ): CaptureResult

    suspend fun recheck(expected: CapturedPlnmSet): RecheckResult
}

data class CaptureLimits(
    val maxFiles: Int,
    val maxFileBytes: Long,
    val maxTotalBytes: Long,
    val maxTotalNameBytes: Long,
    val maxSourceIdBytes: Long,
    val maxListedEntries: Int,
    val maxMetadataBytes: Long,
) {
    init {
        require(maxFiles >= 0)
        require(maxFileBytes >= 0)
        require(maxTotalBytes >= 0)
        require(maxTotalNameBytes >= 0)
        require(maxSourceIdBytes >= 0)
        require(maxListedEntries >= 0)
        require(maxMetadataBytes >= 0)
    }
}

sealed interface CaptureResult {
    data class Success(
        val snapshot: CapturedPlnmSet,
    ) : CaptureResult

    data class Failure(
        val reason: CaptureError,
    ) : CaptureResult
}

sealed interface RecheckResult {
    data object Match : RecheckResult

    data object Changed : RecheckResult

    data class Failure(
        val reason: CaptureError,
    ) : RecheckResult
}

enum class CaptureError {
    InvalidSource,
    MissingJournal,
    Unavailable,
    IncompleteSource,
    AmbiguousInventory,
    UnsupportedEntry,
    LimitExceeded,
    ChangedDuringRead,
}

/** Owned immutable reference; every exported container and byte array is independent. */
class CapturedPlnmSet internal constructor(
    val tree: String,
    val rootId: String,
    val plinthId: String,
    val journalId: String,
    val sourceId: String,
    val limits: CaptureLimits,
    files: List<CapturedPlnmFile>,
) {
    private val ownedFiles = files.toList()

    fun files(): List<CapturedPlnmFile> = ownedFiles.toMutableList()

    internal fun compare(result: CaptureResult): RecheckResult =
        when (result) {
            is CaptureResult.Failure -> RecheckResult.Failure(result.reason)
            is CaptureResult.Success -> {
                val other = result.snapshot
                val same =
                    tree == other.tree &&
                        rootId == other.rootId &&
                        plinthId == other.plinthId &&
                        journalId == other.journalId &&
                        ownedFiles.size == other.ownedFiles.size &&
                        ownedFiles.zip(other.ownedFiles).all { (left, right) -> left.sameContent(right) }
                if (same) RecheckResult.Match else RecheckResult.Changed
            }
        }
}

class CapturedPlnmFile internal constructor(
    val name: String,
    val documentId: String,
    bytes: ByteArray,
) {
    private val ownedBytes = bytes.copyOf()
    val bytes: ByteArray get() = ownedBytes.copyOf()
    internal val byteCount: Int get() = ownedBytes.size

    internal fun sameContent(other: CapturedPlnmFile): Boolean =
        name == other.name && documentId == other.documentId && ownedBytes.contentEquals(other.ownedBytes)

    internal fun matches(
        buffer: ByteArray,
        offset: Int,
        length: Int,
    ): Boolean = offset <= ownedBytes.size - length && (0 until length).all { ownedBytes[offset + it] == buffer[it] }
}

interface PlnmReadPort {
    fun rootId(tree: String): String

    fun list(
        tree: String,
        parentId: String,
    ): PlnmListing

    fun open(
        tree: String,
        documentId: String,
    ): PlnmReadHandle
}

interface PlnmListing : Closeable {
    val loading: Boolean
    val error: Boolean

    fun next(): PlnmEntry?
}

data class PlnmEntry(
    val documentId: String?,
    val name: String?,
    val mimeType: String?,
    val flags: Int?,
    val size: Long?,
)

abstract class PlnmReadHandle : InputStream() {
    abstract fun checkError()
}

internal class CaptureFault(
    val reason: CaptureError,
) : RuntimeException()

internal fun captureRequire(
    condition: Boolean,
    reason: CaptureError,
) {
    if (!condition) throw CaptureFault(reason)
}
