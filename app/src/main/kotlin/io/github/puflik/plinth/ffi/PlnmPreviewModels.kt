package io.github.puflik.plinth.ffi

import io.github.puflik.plinth.backup.CaptureError
import io.github.puflik.plinth.core.CoreProblem

sealed interface PlnmInspectResult {
    data class Ready(
        val proposal: PlnmProposal,
    ) : PlnmInspectResult

    data class Failure(
        val reason: PlnmPreviewFailure,
    ) : PlnmInspectResult
}

/** Owns its summary and the immutable reference used by each independent recheck. */
class PlnmProposal internal constructor(
    summary: PlnmPreviewSummary,
    private val recheckSnapshot: suspend () -> PlnmProposalRecheck,
) {
    private val ownedSummary = summary.independentCopy()

    fun summary(): PlnmPreviewSummary = ownedSummary.independentCopy()

    suspend fun recheck(): PlnmProposalRecheck = recheckSnapshot()

    private fun PlnmPreviewSummary.independentCopy(): PlnmPreviewSummary =
        copy(files = files.toMutableList(), superseded = superseded.toMutableList())
}

sealed interface PlnmProposalRecheck {
    data object Match : PlnmProposalRecheck

    data object Changed : PlnmProposalRecheck

    data class Failure(
        val reason: PlnmPreviewFailure,
    ) : PlnmProposalRecheck
}

sealed interface PlnmPreviewFailure {
    data class Capture(
        val error: CaptureError,
    ) : PlnmPreviewFailure

    data class Native(
        val problem: CoreProblem,
    ) : PlnmPreviewFailure

    data object Bridge : PlnmPreviewFailure
}

enum class PlnmPreviewRelation {
    NAMED_SUPERSEDED,
    CONTAINED_IN_NAMED_SUPERSEDED,
    UNCLASSIFIED,
}

data class PlnmPreviewFileSummary(
    val name: String,
    val writtenAtMillis: Long,
    val likes: ULong,
    val playlists: ULong,
    val plays: ULong,
    val relation: PlnmPreviewRelation,
)

data class PlnmPreviewSummary(
    val files: List<PlnmPreviewFileSummary>,
    val superseded: List<String>,
)
