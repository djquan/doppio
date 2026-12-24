package doppio.android

import doppio.android.api.Document
import doppio.android.api.DocumentKind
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
        return Progress(::row) { stored += it }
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

    @Test fun whatWasNotStoredIsTriedAgain() = runBlocking {
        row = document()
        val storing = CompletableDeferred<Unit>()
        var hangs = true
        val progress = Progress(::row) {
            if (hangs) {
                storing.complete(Unit)
                CompletableDeferred<Unit>().await()
            }
            stored += it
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
