package doppio.android.ui

import doppio.android.api.Document
import doppio.android.api.DocumentKind
import kotlin.math.abs
import kotlin.math.round

/**
 * How far a person got. In an article that is the furthest they scrolled. In a book or a PDF it is
 * where they are in the text, also when they went back. Small steps are not worth a request.
 *
 * `document` gives the row as it is now. A saved link can turn out to be a PDF while it is open, and
 * another device can read on.
 */
class Progress(private val document: () -> Document, private val store: suspend (Double) -> Unit) {
    private var saved = document().progress
    private var now = saved

    /** A book opened here. Another device may have read on since, so only moves from here on count. */
    fun begin(at: Double) {
        saved = at
        now = at
    }

    fun at(place: Double) {
        now = place
    }

    fun scrolledTo(part: Double) {
        if (document().kind == DocumentKind.ARTICLE) now = maxOf(now, part)
    }

    suspend fun save() {
        val doc = document()
        val book = doc.kind != DocumentKind.ARTICLE
        val before = if (book) saved else maxOf(saved, doc.progress)
        val rounded = round(now * 100_000) / 100_000
        if (rounded == before || !book && rounded < before) return
        val step = minOf(0.02, 200.0 / maxOf(1, doc.wordCount))
        if (abs(rounded - before) < step && rounded < (if (book) 1.0 else 0.98)) return
        store(rounded)
        saved = rounded
    }
}
