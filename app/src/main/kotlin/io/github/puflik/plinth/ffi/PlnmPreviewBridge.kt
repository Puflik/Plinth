package io.github.puflik.plinth.ffi

import io.github.puflik.plinth.backup.CaptureLimits
import io.github.puflik.plinth.backup.CaptureResult
import io.github.puflik.plinth.backup.CapturedPlnmSet
import io.github.puflik.plinth.backup.PlnmCapture
import io.github.puflik.plinth.backup.RecheckResult
import io.github.puflik.plinth.ffi.generated.CoreException
import io.github.puflik.plinth.ffi.generated.PlnmFile
import io.github.puflik.plinth.ffi.generated.PlnmInput
import io.github.puflik.plinth.ffi.generated.PlnmPreview
import io.github.puflik.plinth.ffi.generated.PlnmPreviewLimits
import io.github.puflik.plinth.ffi.generated.PlnmRelation
import io.github.puflik.plinth.ffi.generated.PlnmSummary
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext
import kotlin.coroutines.CoroutineContext

/** Read-only strict preview; a successful result grants no recovery authority. */
class PlnmPreviewBridge internal constructor(
    private val capture: PlnmCapture,
    private val worker: CoroutineDispatcher,
    private val nativeInspect: (PlnmInput, PlnmPreviewLimits) -> PlnmPreview,
) {
    constructor(capture: PlnmCapture, worker: CoroutineDispatcher) :
        this(capture, worker, { input, limits -> PlnmPreview.inspect(input, limits) })

    suspend fun inspect(snapshot: CapturedPlnmSet): PlnmInspectResult =
        attempt<PlnmInspectResult>(failure = { PlnmInspectResult.Failure(it) }) { context ->
            val input = snapshot.nativeInput(context)
            val limits = snapshot.limits.nativeLimits()
            context.ensureActive()
            val summary =
                nativeInspect(input, limits).use { native ->
                    context.ensureActive()
                    val nativeSummary = native.summary()
                    context.ensureActive()
                    val mapped = nativeSummary.previewSummary()
                    context.ensureActive()
                    mapped
                }
            PlnmInspectResult.Ready(PlnmProposal(summary) { recheck(snapshot) })
        }

    private suspend fun recheck(expected: CapturedPlnmSet): PlnmProposalRecheck =
        attempt<PlnmProposalRecheck>(failure = { PlnmProposalRecheck.Failure(it) }) { context ->
            val captured = capture.capture(expected.tree, expected.limits)
            context.ensureActive()
            when (captured) {
                is CaptureResult.Failure ->
                    PlnmProposalRecheck.Failure(PlnmPreviewFailure.Capture(captured.reason))
                is CaptureResult.Success -> {
                    val safMatches = expected.compare(captured) == RecheckResult.Match
                    val input = expected.nativeInput(context)
                    val limits = expected.limits.nativeLimits()
                    context.ensureActive()
                    val nativeMatches =
                        nativeInspect(input, limits).use { native ->
                            context.ensureActive()
                            val current = captured.snapshot.nativeInput(context)
                            context.ensureActive()
                            val matches = native.recheck(current)
                            context.ensureActive()
                            matches
                        }
                    if (safMatches && nativeMatches) PlnmProposalRecheck.Match else PlnmProposalRecheck.Changed
                }
            }
        }

    private suspend fun <T> attempt(
        failure: (PlnmPreviewFailure) -> T,
        operation: suspend (CoroutineContext) -> T,
    ): T =
        withContext(worker) {
            val context = currentCoroutineContext()
            context.ensureActive()
            val result =
                try {
                    operation(context)
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (native: CoreException) {
                    context.ensureActive()
                    failure(PlnmPreviewFailure.Native(CoreFailure.of(native).error.problem))
                } catch (_: Exception) {
                    context.ensureActive()
                    failure(PlnmPreviewFailure.Bridge)
                }
            context.ensureActive()
            result
        }

    private fun CapturedPlnmSet.nativeInput(context: CoroutineContext): PlnmInput =
        PlnmInput(
            sourceId,
            files().map { file ->
                context.ensureActive()
                PlnmFile(file.name, file.bytes)
            },
        )

    private fun CaptureLimits.nativeLimits(): PlnmPreviewLimits =
        PlnmPreviewLimits(
            maxFiles.toULong(),
            maxTotalBytes.toULong(),
            maxTotalNameBytes.toULong(),
            maxSourceIdBytes.toULong(),
        )

    private fun PlnmSummary.previewSummary(): PlnmPreviewSummary =
        PlnmPreviewSummary(
            files.map { file ->
                PlnmPreviewFileSummary(
                    file.name,
                    file.writtenAtMillis,
                    file.likes,
                    file.playlists,
                    file.plays,
                    when (file.relation) {
                        PlnmRelation.NAMED_SUPERSEDED -> PlnmPreviewRelation.NAMED_SUPERSEDED
                        PlnmRelation.CONTAINED_IN_NAMED_SUPERSEDED -> PlnmPreviewRelation.CONTAINED_IN_NAMED_SUPERSEDED
                        PlnmRelation.UNCLASSIFIED -> PlnmPreviewRelation.UNCLASSIFIED
                    },
                )
            },
            superseded.toMutableList(),
        )
}
