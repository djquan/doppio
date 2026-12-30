package doppio.android.ui

import doppio.android.api.Document
import doppio.android.api.DocumentKind
import doppio.android.api.ReadingPosition
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlin.math.abs
import kotlin.math.round

/**
 * How far a person got. In an article that is the furthest they scrolled. In a book or a PDF it is
 * where they are in the text, also when they went back. Small steps are not worth a request.
 *
 * `document` gives the row as it is now. A saved link can turn out to be a PDF while it is open, and
 * another device can read on.
 */
class Progress(
    private val document: () -> Document,
    private val store: suspend (Double, ReadingPosition?) -> Boolean,
) {
    private val saving = Mutex()
    private var saved = document().progress
    private var now = saved
    private var currentPart = 0.0
    private var contentId = document().contentId
    private var savedPosition = document().readingPosition
    private var position: ReadingPosition? = null
    private var length = 0

    /** A book opened here. Another device may have read on since, so only moves from here on count. */
    fun begin(at: Double) {
        contentId = document().contentId
        position = null
        saved = at
        now = at
    }

    fun at(place: Double) {
        now = place
    }

    fun scrolledTo(part: Double, body: Long = document().contentId) {
        val doc = document()
        if (doc.kind != DocumentKind.ARTICLE || doc.contentId != body) return
        if (contentId != body) {
            contentId = body
            saved = doc.progress
            savedPosition = doc.readingPosition
            now = saved
        }
        currentPart = part
        now = maxOf(now, part)
        position = null
    }

    fun passage(place: ReadingPosition, textLength: Int) {
        if (place.contentId != contentId || place.offset !in 0 until textLength) return
        position = place
        length = textLength
    }

    /** Wait for our own write to finish before deciding whether a new bookmark came from elsewhere. */
    suspend fun updatedBookmark(body: Long): ReadingPosition? = saving.withLock {
        val doc = document()
        doc.readingPosition?.takeIf {
            doc.kind == DocumentKind.ARTICLE && doc.progress < 0.97 && body == doc.contentId &&
                it.contentId == body && it != savedPosition
        }
    }

    suspend fun follow(place: ReadingPosition): Boolean = saving.withLock {
        val doc = document()
        if (doc.readingPosition != place || doc.contentId != place.contentId || doc.progress >= 0.97) return@withLock false
        contentId = place.contentId
        now = doc.progress
        saved = now
        position = null
        savedPosition = place
        true
    }

    suspend fun save() = saving.withLock {
        val doc = document()
        if (doc.contentId != contentId) return@withLock
        val book = doc.kind != DocumentKind.ARTICLE
        val before = if (book) saved else maxOf(saved, doc.progress)
        val rounded = round(now * 100_000) / 100_000
        val step = minOf(0.02, 200.0 / maxOf(1, doc.wordCount))
        val advanced = rounded != before && (book || rounded > before) &&
            (abs(rounded - before) >= step || rounded >= (if (book) 1.0 else 0.98))
        val previous = savedPosition
        val here = position
        val reread = !book && previous != null && here != null && before == saved && before < 0.97 &&
            abs(here.offset - previous.offset) >= step * length
        if (!advanced && !reread) return@withLock
        // Keep the local high point, but date only this visit's progress with the new bookmark.
        val report = if (advanced) rounded else maxOf(0.00001, round(currentPart * 100_000) / 100_000)
        if (store(report, here)) {
            saved = if (advanced) rounded else before
            savedPosition = here
        }
    }
}
