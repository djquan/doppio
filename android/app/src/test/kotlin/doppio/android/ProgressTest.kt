package doppio.android

import doppio.android.api.Document
import doppio.android.api.DocumentKind
import doppio.android.api.ReadingPosition
import doppio.android.ui.Progress
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Test

class ProgressTest {
    private var row = document()
    private val stored = mutableListOf<Double>()

    private fun opened(document: Document): Progress {
        row = document
        return Progress(::row) { part, _ ->
            stored += part
            true
        }
    }

    private fun Progress.scrollAndSave(part: Double) = runBlocking { scrolledTo(part); save() }
    private fun Progress.moveAndSave(place: Double) = runBlocking { at(place); save() }

    @Test fun anArticleKeepsTheFurthestPoint() {
        val progress = opened(document())
        for (part in listOf(0.01, 0.3, 0.1, 0.31, 0.4, 0.99, 1.0)) progress.scrollAndSave(part)
        assertEquals(listOf(0.3, 0.4, 0.99, 1.0), stored)
    }

    @Test fun anArticleNeverGoesBehindAnotherDevice() {
        val progress = opened(document())
        progress.scrollAndSave(0.2)
        row = row.copy(progress = 0.9)
        progress.scrollAndSave(0.5)
        progress.scrollAndSave(0.99)
        assertEquals(listOf(0.2, 0.99), stored)
        row = row.copy(progress = 1.0)
        progress.scrollAndSave(0.995)
        assertEquals("a finished article stays finished", listOf(0.2, 0.99), stored)
    }

    @Test fun acceptingAnUpdatedBookmarkDoesNotWriteItBackOrOfferLocalMovement() = runBlocking {
        val progress = opened(document())
        val own = ReadingPosition(row.contentId, 500)
        progress.scrolledTo(0.4)
        progress.passage(own, 5000)
        progress.save()
        row = row.copy(progress = 0.4, readingPosition = own)
        assertEquals(null, progress.updatedBookmark(row.contentId))

        val remote = ReadingPosition(row.contentId, 2500)
        row = row.copy(progress = 0.8, readingPosition = remote)
        assertEquals(null, progress.updatedBookmark(row.contentId + 1))
        assertEquals(remote, progress.updatedBookmark(row.contentId))
        assertEquals(false, progress.follow(own))
        assertEquals(true, progress.follow(remote))
        progress.save()
        assertEquals(listOf(0.4), stored)
        assertEquals(null, progress.updatedBookmark(row.contentId))
        progress.scrolledTo(0.3)
        progress.passage(ReadingPosition(row.contentId, 1000), 5000)
        progress.save()
        assertEquals(listOf(0.4, 0.8), stored)
        row = row.copy(progress = 1.0, readingPosition = remote)
        assertEquals(null, progress.updatedBookmark(row.contentId))
    }

    @Test fun aBookKeepsThePlaceAlsoWhenThePersonWentBack() {
        val progress = opened(document(kind = DocumentKind.BOOK).copy(wordCount = 100_000, progress = 0.5))
        progress.begin(0.49999)
        progress.moveAndSave(0.49999)
        assertEquals("opening it is no move", emptyList<Double>(), stored)
        for (place in listOf(0.501, 0.5031, 0.2, 1.0)) progress.moveAndSave(place)
        assertEquals(listOf(0.5031, 0.2, 1.0), stored)
    }

    @Test fun aLinkCanTurnOutToBeAPdf() {
        val progress = opened(document())
        row = row.copy(kind = DocumentKind.PDF, wordCount = 60_000)
        progress.begin(0.0)
        progress.scrolledTo(0.9)
        progress.moveAndSave(0.005)
        assertEquals("the scrolling does not count, and a minute of reading does", listOf(0.005), stored)
    }

    @Test fun anEarlierPassageKeepsTheFurthestPercentageAndRetriesAfterStorageFailure() = runBlocking {
        val here = ReadingPosition(row.contentId, 250)
        row = row.copy(progress = 0.6, readingPosition = here.copy(offset = 600))
        val attempts = mutableListOf<Pair<Double, ReadingPosition?>>()
        val progress = Progress(::row) { part, position ->
            attempts += part to position
            attempts.size > 1
        }
        progress.scrolledTo(0.25)
        progress.passage(here, 1000)
        repeat(3) { progress.save() }
        assertEquals(listOf(0.6 to here, 0.6 to here), attempts)
        progress.scrolledTo(0.8)
        row = row.copy(contentId = row.contentId + 1)
        progress.save()
        assertEquals("reading the old copy cannot move a new one", 2, attempts.size)
    }

    @Test fun whatWasNotStoredIsTriedAgain() = runBlocking {
        row = document()
        val storing = CompletableDeferred<Unit>()
        var hangs = true
        val progress = Progress(::row) { part, _ ->
            if (hangs) {
                storing.complete(Unit)
                CompletableDeferred<Unit>().await()
            }
            stored += part
            true
        }
        progress.scrolledTo(1.0)
        val save = launch { progress.save() }
        storing.await()
        save.cancelAndJoin()
        hangs = false
        progress.save()
        assertEquals(listOf(1.0), stored)
    }
}
