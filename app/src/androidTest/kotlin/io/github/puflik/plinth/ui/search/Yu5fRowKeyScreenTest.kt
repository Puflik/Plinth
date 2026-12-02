package io.github.puflik.plinth.ui.search

import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasScrollToIndexAction
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performTextInput
import androidx.lifecycle.viewModelScope
import com.google.common.truth.Truth.assertThat
import io.github.puflik.plinth.audio.PlaybackController
import io.github.puflik.plinth.audio.engine.FakeAudioEngine
import io.github.puflik.plinth.ffi.OnlineKind
import io.github.puflik.plinth.ffi.OnlineResult
import io.github.puflik.plinth.ffi.OnlineSection
import io.github.puflik.plinth.ffi.OnlineTrack
import io.github.puflik.plinth.ffi.TrackId
import io.github.puflik.plinth.library.FakeLibraryRepository
import io.github.puflik.plinth.library.FakePlaylistRepository
import io.github.puflik.plinth.library.FakeUserDataRepository
import io.github.puflik.plinth.online.FakeOnlineReadiness
import io.github.puflik.plinth.online.FakeOnlineSettings
import io.github.puflik.plinth.online.OnlineAlbum
import io.github.puflik.plinth.online.OnlineProviderIds
import io.github.puflik.plinth.online.OnlineRepository
import io.github.puflik.plinth.online.TestYoutubeOnline
import io.github.puflik.plinth.ui.library.TrackActions
import io.github.puflik.plinth.ui.online.OnlineAlbumHeader
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import org.junit.After
import org.junit.Assert.assertThrows
import org.junit.Rule
import org.junit.Test
import java.util.concurrent.ConcurrentLinkedQueue
import java.util.concurrent.atomic.AtomicInteger

/** R2 reconstruction (2026-12-03): exercise row identity through the real SearchScreen and ViewModel. */
class Yu5fRowKeyScreenTest {
    @get:Rule
    val compose = createComposeRule()

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined)
    private val engine = FakeAudioEngine()
    private val openedPlayers = AtomicInteger()
    private val openedAlbums = ConcurrentLinkedQueue<OnlineAlbumHeader>()
    private var viewModel: SearchViewModel? = null

    @After
    fun cancelScopes() {
        viewModel?.viewModelScope?.cancel()
        scope.cancel()
    }

    @Test
    fun track_and_album_with_the_same_external_are_both_available_in_the_preview() {
        val track = OnlineResult(SHARED_EXTERNAL, OnlineKind.TRACK, "Preview track")
        val album = OnlineResult(SHARED_EXTERNAL, OnlineKind.ALBUM, "Preview album", "Artist", 2026)
        val online = show(mapOf(OnlineProviderIds.ARCHIVE to listOf(track, album)))

        showRow(track)
        showRow(album)
        compose.onNodeWithTag(SHOW_ALL).assertDoesNotExist()
        openAlbum(OnlineProviderIds.ARCHIVE, album)
        assertNoSearchOrSongActions(online)
    }

    @Test
    fun show_all_keeps_the_fifth_track_and_sixth_album_with_the_same_external() {
        val track = OnlineResult(SHARED_EXTERNAL, OnlineKind.TRACK, "Expanded track")
        val fillers = (1..4).map { OnlineResult("filler-$it", OnlineKind.ALBUM, "Filler $it") }
        val album = OnlineResult(SHARED_EXTERNAL, OnlineKind.ALBUM, "Sixth album", "Artist", 2026)
        val online = show(mapOf(OnlineProviderIds.ARCHIVE to (fillers + track + album)))

        showRow(fillers.last())
        showRow(track)
        // A complete LazyColumn search distinguishes a collapsed row from an off-screen row.
        assertThrows(AssertionError::class.java) {
            list().performScrollToNode(hasText(album.title))
        }
        list().performScrollToNode(hasTestTag(SHOW_ALL))
        compose.onNodeWithTag(SHOW_ALL).assertIsDisplayed()
        assertNoSearchOrSongActions(online)

        compose.onNodeWithTag(SHOW_ALL).performClick()

        showRow(album)
        showRow(track)
        compose.onNodeWithTag(SHOW_ALL).assertDoesNotExist()
        assertThat(openedAlbums).isEmpty()
        assertNoSearchOrSongActions(online)
        openAlbum(OnlineProviderIds.ARCHIVE, album)
        assertNoSearchOrSongActions(online)
    }

    @Test
    fun the_same_external_and_kind_from_different_providers_keep_their_own_album_actions() {
        val archive = OnlineResult(SHARED_EXTERNAL, OnlineKind.ALBUM, "Archive album", "Archive artist", 2001)
        val youtube = OnlineResult(SHARED_EXTERNAL, OnlineKind.ALBUM, "YouTube album", "YouTube artist", 2002)
        val online =
            show(
                mapOf(
                    OnlineProviderIds.ARCHIVE to listOf(archive),
                    OnlineProviderIds.YOUTUBE to listOf(youtube),
                ),
            )

        showRow(archive)
        showRow(youtube)
        openAlbum(OnlineProviderIds.ARCHIVE, archive)
        openAlbum(OnlineProviderIds.YOUTUBE, youtube)
        assertNoSearchOrSongActions(online)
    }

    private fun show(results: Map<String, List<OnlineResult>>): RowKeyOnline {
        val online = RowKeyOnline(results)
        val actions =
            TrackActions(
                PlaybackController(engine, scope),
                FakeUserDataRepository(),
                FakePlaylistRepository(),
                scope,
            )
        val model =
            SearchViewModel(
                FakeLibraryRepository(),
                online,
                FakeOnlineSettings(),
                actions,
                readiness = FakeOnlineReadiness(),
            )
        viewModel = model
        compose.setContent {
            SearchScreen(
                onOpenPlayer = { openedPlayers.incrementAndGet() },
                onOpenAlbum = { openedAlbums.add(it) },
                viewModel = model,
            )
        }
        compose.onNode(hasSetTextAction()).performTextInput(QUERY)
        compose.waitUntil(WAIT_MS) {
            val found = model.uiState.value.online as? OnlineResults.Found
            found != null &&
                found.query == QUERY &&
                found.loading.isEmpty() &&
                found.sections.map { it.provider } == OnlineProviderIds.ALL &&
                found.sections.all { it.results == results[it.provider].orEmpty() }
        }
        compose.waitForIdle()
        return online
    }

    private fun list() = compose.onNode(hasScrollToIndexAction())

    private fun showRow(result: OnlineResult) {
        list().performScrollToNode(hasText(result.title))
        compose.onNodeWithText(result.title).assertIsDisplayed()
    }

    private fun openAlbum(
        provider: String,
        result: OnlineResult,
    ) {
        val before = openedAlbums.toList()
        showRow(result)
        compose.onNodeWithText(result.title).performClick()
        val header = OnlineAlbumHeader(provider, result.external, result.title, result.artist, result.year)
        assertThat(openedAlbums.toList()).containsExactlyElementsIn(before + header).inOrder()
    }

    private fun assertNoSearchOrSongActions(online: RowKeyOnline) {
        assertThat(online.searches.toList()).containsExactlyElementsIn(OnlineProviderIds.ALL.map { it to QUERY })
        assertThat(online.resolves.get()).isEqualTo(0)
        assertThat(online.adds.get()).isEqualTo(0)
        assertThat(openedPlayers.get()).isEqualTo(0)
        assertThat(engine.preparedSources).isEmpty()
    }

    private class RowKeyOnline(
        private val results: Map<String, List<OnlineResult>>,
        private val delegate: TestYoutubeOnline = TestYoutubeOnline(),
    ) : OnlineRepository by delegate {
        val searches = ConcurrentLinkedQueue<Pair<String, String>>()
        val resolves = AtomicInteger()
        val adds = AtomicInteger()

        override suspend fun search(query: String): List<OnlineSection> =
            error("SearchScreen must search each provider separately")

        override suspend fun searchIn(
            provider: String,
            query: String,
        ): OnlineSection {
            searches.add(provider to query)
            return OnlineSection(provider, results[provider].orEmpty())
        }

        override suspend fun album(
            provider: String,
            item: String,
        ): OnlineAlbum {
            resolves.incrementAndGet()
            return delegate.album(provider, item)
        }

        override suspend fun add(
            provider: String,
            tracks: List<OnlineTrack>,
        ): List<TrackId>? {
            adds.incrementAndGet()
            return delegate.add(provider, tracks)
        }
    }

    private companion object {
        const val QUERY = "row identity"
        const val SHARED_EXTERNAL = "shared-external"
        const val SHOW_ALL = "search-show-all-${OnlineProviderIds.ARCHIVE}"
        const val WAIT_MS = 10_000L
    }
}
